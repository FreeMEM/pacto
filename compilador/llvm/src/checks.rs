//! Cada `Check` de la MIR: la condición y, en una rama fría, la trampa con el mensaje exacto del intérprete.

use crate::funcion::{nombre_llvm, F};
use crate::Gen;
use pacto_mir::*;

impl F<'_, '_> {
    /// Si `ok` es falso, salta a un bloque frío que hace `trampa` y no vuelve.
    fn si_no(&mut self, ok: &str, trampa: impl FnOnce(&mut Self)) {
        let ok = match self.toca.clone() {
            // Con `select` y no con `or`, que LLVM le puede dar la vuelta: `ok` se mira primero, porque casi siempre se cumple.
            Some(toca) => {
                let no = self.c.op("xor", "i1", &toca, "true");
                self.c.escoge("i1", ok, "true", &no)
            }
            None => ok.to_string(),
        };
        let (bien, mal) = (self.c.l(), self.c.l());
        self.c.i(format!("br i1 {ok}, label %{bien}, label %{mal}"));
        self.c.etiqueta(&mal);
        trampa(self);
        self.c.i("unreachable");
        self.c.etiqueta(&bien);
    }

    fn fija(&mut self, codigo: &str, msg: &str, pos: pacto_sintaxis::Pos, en: Option<&str>) {
        let co = self.g.cad_args(codigo);
        let m = self.g.cad_args(msg);
        let f = self.nombre_fn(en);
        self.c.i(format!("call void @pacto_trampa_fija({co}, {m}, i32 {}, i32 {}, {f})", crate::linea(&pos), pos.columna));
    }

    /// Trampa con un mensaje que se escribe en ejecución: `partes` se van añadiendo a un texto nuevo.
    fn con_texto(&mut self, codigo: &str, pos: pacto_sintaxis::Pos, en: Option<&str>, partes: impl FnOnce(&mut Self, &str)) {
        let o = self.c.alloca("%vec");
        self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
        partes(self, &o);
        let co = self.g.cad_args(codigo);
        let f = self.nombre_fn(en);
        self.c.i(format!("call void @pacto_trampa({co}, ptr {o}, i32 {}, i32 {}, {f})", crate::linea(&pos), pos.columna));
    }

    /// Llama a `pacto_trampa_desborde` con un valor exacto en `i128`. `mezcla`: sale de un `U64` y uno con signo, así que lo lleva
    /// aunque `t` no; un producto de dos `U64` ocupa los 128 bits sin él.
    fn desborde(&mut self, v128: &str, t: IntT, mezcla: bool, pos: pacto_sintaxis::Pos, en: Option<&str>) {
        let lo = self.c.t();
        self.c.i(format!("{lo} = trunc i128 {v128} to i64"));
        let sh = self.c.op("lshr", "i128", v128, "64");
        let hi = self.c.t();
        self.c.i(format!("{hi} = trunc i128 {sh} to i64"));
        let f = self.nombre_fn(en);
        self.c.i(format!(
            "call void @pacto_trampa_desborde(i64 {lo}, i64 {hi}, i32 {}, i32 {}, i32 {}, i32 {}, {f})",
            t.bits, t.con_signo as i32 | (mezcla as i32) << 1, crate::linea(&pos), pos.columna
        ));
    }

    fn a_i128(&mut self, v: &str, t: IntT) -> String {
        if t.bits == 128 {
            return v.into();
        }
        let r = self.c.t();
        self.c.i(format!("{r} = {} i{} {v} to i128", if t.con_signo { "sext" } else { "zext" }, t.bits));
        r
    }

    /// Si un valor de 128 bits cabe en `t`.
    fn cabe_en(&mut self, v128: &str, t: IntT) -> String {
        let (lo, hi) = t.rango();
        let c1 = self.c.op("icmp sge", "i128", v128, &lo.to_string());
        let c2 = self.c.op("icmp sle", "i128", v128, &hi.to_string());
        self.c.op("and", "i1", &c1, &c2)
    }

    /// Una división entre un `U64` y uno con signo, o lo que sobra, sin él: se divide lo que miden. Y si es negativa, si puede serlo:
    /// el resto lleva el signo del primero. `primero`: si es ese el que lo tiene.
    pub fn dividido(&mut self, op: &str, x: &str, y: &str, primero: bool) -> (String, Option<String>) {
        let s = if primero { x } else { y };
        let menos = self.c.op("icmp slt", "i64", s, "0");
        let mide = self.con_su_signo("i64", s.into(), Some(menos.clone()));
        let (p, q) = if primero { (mide.as_str(), y) } else { (x, mide.as_str()) };
        let r = self.c.op(if op == "/" { "udiv" } else { "urem" }, "i64", p, q);
        (r, (op == "/" || primero).then_some(menos))
    }

    /// `r`, o `-r` si `menos`.
    pub fn con_su_signo(&mut self, lt: &str, r: String, menos: Option<String>) -> String {
        let Some(menos) = menos else { return r };
        let n = self.c.op("sub", lt, "0", &r);
        let da = self.c.t();
        self.c.i(format!("{da} = select i1 {menos}, {lt} {n}, {lt} {r}"));
        da
    }

    /// Lo que da una cuenta, con 128 bits. De las divisiones, solo la que se pasa: el menor entre -1.
    fn exacto(&mut self, op: &str, x: &str, y: &str) -> String {
        match op {
            "+" => self.c.op("add", "i128", x, y),
            "-" => self.c.op("sub", "i128", x, y),
            "*" => self.c.op("mul", "i128", x, y),
            "&" => self.c.op("and", "i128", x, y),
            "|" => self.c.op("or", "i128", x, y),
            "^" => self.c.op("xor", "i128", x, y),
            _ => self.c.op("sub", "i128", "0", x),
        }
    }

    pub fn check(&mut self, ch: &Check) {
        match ch {
            Check::Desborde { op, a, b, t, pos } => {
                let lt = format!("i{}", t.bits);
                let (x, y) = (self.op(a), self.op(b));
                let de = |s: &Self, o: &Op| s.g.entero(&s.tipo_op(o)).unwrap_or(*t);
                let (ta, tb) = (de(self, a), de(self, b));
                if ta.con_signo != tb.con_signo {
                    // Un U64 y uno con signo: se hace la cuenta exacta, y se mira si cabe.
                    let exacto = if matches!(*op, "/" | "%") {
                        let (r, menos) = self.dividido(op, &x, &y, ta.con_signo);
                        let r = self.a_i128(&r, IntT { con_signo: false, bits: 64 });
                        self.con_su_signo("i128", r, menos)
                    } else {
                        let (xa, ya) = (self.a_i128(&x, ta), self.a_i128(&y, tb));
                        self.exacto(op, &xa, &ya)
                    };
                    let ok = self.cabe_en(&exacto, *t);
                    let (t, pos) = (*t, *pos);
                    self.si_no(&ok, |s| s.desborde(&exacto, t, true, pos, None));
                    return;
                }
                let ok = if *op == "/" {
                    let (min, _) = t.rango();
                    let es_min = self.c.op("icmp eq", &lt, &x, &Gen::constante(min, *t));
                    let es_m1 = self.c.op("icmp eq", &lt, &y, "-1");
                    let ambos = self.c.op("and", "i1", &es_min, &es_m1);
                    self.c.op("xor", "i1", &ambos, "true")
                } else {
                    let nombre = match *op {
                        "+" => "add",
                        "-" => "sub",
                        _ => "mul",
                    };
                    let intr = format!("llvm.{}{nombre}.with.overflow.{lt}", if t.con_signo { "s" } else { "u" });
                    self.g.intrinsecos.insert(format!("declare {{ {lt}, i1 }} @{intr}({lt}, {lt})"));
                    let r = self.c.t();
                    self.c.i(format!("{r} = call {{ {lt}, i1 }} @{intr}({lt} {x}, {lt} {y})"));
                    let ov = self.c.t();
                    self.c.i(format!("{ov} = extractvalue {{ {lt}, i1 }} {r}, 1"));
                    self.c.op("xor", "i1", &ov, "true")
                };
                let (op, t, pos) = (*op, *t, *pos);
                self.si_no(&ok, |s| {
                    let (xa, ya) = (s.a_i128(&x, t), s.a_i128(&y, t));
                    let exacto = s.exacto(op, &xa, &ya);
                    s.desborde(&exacto, t, false, pos, None);
                });
            }
            // Truncado cabe en I64 si está en [-2^63, 2^63); las comparaciones ordenadas son falsas con NaN.
            Check::AEntero { v, pos } => {
                let TN::Float(b) = self.g.norm(&self.tipo_op(v)) else { panic!("aentero de algo que no es decimal") };
                let x = self.op(v);
                let d = if b == 64 {
                    x
                } else {
                    let r = self.c.t();
                    self.c.i(format!("{r} = fpext float {x} to double"));
                    r
                };
                let c1 = self.c.op("fcmp oge", "double", &d, "-9.223372036854775808e18");
                let c2 = self.c.op("fcmp olt", "double", &d, "9.223372036854775808e18");
                let ok = self.c.op("and", "i1", &c1, &c2);
                let pos = *pos;
                self.si_no(&ok, |s| {
                    s.con_texto("R0003", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, "el número ");
                        s.c.i(format!("call void @pacto_texto_empuja_flotante(ptr {o}, double {d}, i32 {b})"));
                        s.g.empuja(&mut s.c, o, " no cabe en I64");
                    })
                });
            }
            Check::DivCero { b, pos } => {
                let t = self.g.entero(&self.tipo_op(b)).expect("entero");
                let y = self.op(b);
                let ok = self.c.op("icmp ne", &format!("i{}", t.bits), &y, "0");
                let pos = *pos;
                self.si_no(&ok, |s| s.fija("R0005", "división por cero", pos, None));
            }
            Check::Paso { b, pos } => {
                let t = self.tipo_op(b);
                let y = self.op(b);
                let suyo = self.g.entero(&t).expect("entero");
                let ok = self.c.op(if suyo.con_signo { "icmp sgt" } else { "icmp ugt" }, &format!("i{}", suyo.bits), &y, "0");
                let p = self.ptr_op(b);
                let pos = *pos;
                self.si_no(&ok, |s| {
                    s.con_texto("R0014", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, "el paso de un for tiene que ser 1 o más, y es ");
                        s.g.mostrar_dentro(&mut s.c, o, &p, &t);
                    });
                });
            }
            Check::Desplaza { b, t: que, pos } => {
                let t = self.g.entero(&self.tipo_op(b)).expect("entero");
                let y = self.op(b);
                // Sin signo, uno negativo es enorme: basta una comparación.
                let ok = self.c.op("icmp ult", &format!("i{}", t.bits), &y, &que.bits.to_string());
                let (pos, que) = (*pos, *que);
                self.si_no(&ok, |s| {
                    let v = Gen::a_i64(&mut s.c, &y, t);
                    s.con_texto("R0013", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, "no se puede desplazar ");
                        s.c.i(format!("call void @pacto_texto_empuja_entero(ptr {o}, i64 {v}, i32 {})", (!t.con_signo) as i32));
                        s.g.empuja(&mut s.c, o, &format!(" bits un {}: tiene que ser de 0 a {}", que.nombre(), que.bits - 1));
                    });
                });
            }
            Check::Indice { lista, i, del_final, pos } if matches!(self.g.norm(&self.tipo(lista)), TN::Array(..)) => {
                let TN::Array(_, n) = self.g.norm(&self.tipo(lista)) else { unreachable!() };
                let it = self.g.entero(&self.tipo_op(i)).expect("índice entero");
                let iv = self.op(i);
                let i64v = Gen::a_i64(&mut self.c, &iv, it);
                let menor = self.c.op("icmp ult", "i64", &i64v, &n.to_string());
                let ok = if it.con_signo {
                    let neg = self.c.op("icmp slt", &format!("i{}", it.bits), &iv, "0");
                    let noneg = self.c.op("xor", "i1", &neg, "true");
                    self.c.op("and", "i1", &noneg, &menor)
                } else {
                    menor
                };
                let (del_final, pos) = (*del_final, *pos);
                self.si_no(&ok, |s| {
                    let i64v = if del_final { s.c.op("xor", "i64", &i64v, "-1") } else { i64v };
                    s.con_texto("R0004", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, "índice ");
                        s.c.i(format!("call void @pacto_texto_empuja_entero(ptr {o}, i64 {i64v}, i32 {})", (!it.con_signo && !del_final) as i32));
                        s.g.empuja(&mut s.c, o, &format!(" fuera de la lista de {n} elementos"));
                    });
                });
            }
            // Lo que está a `i + 1` del final se dice con su menos: `-(i + 1)` es `~i`.
            Check::Indice { lista, i, del_final, pos } => {
                let it = self.g.entero(&self.tipo_op(i)).expect("índice entero");
                let p = self.dir(lista);
                let iv = self.op(i);
                let hay = self.largo_lista(lista, &p);
                let ok = self.en_rango(&hay, &iv, it);
                let (del_final, pos) = (*del_final, *pos);
                self.si_no(&ok, |s| {
                    let lp = s.c.gep("%vec", &p, "i32 0, i32 1");
                    let len = s.c.load("i64", &lp);
                    let i64v = Gen::a_i64(&mut s.c, &iv, it);
                    let i64v = if del_final { s.c.op("xor", "i64", &i64v, "-1") } else { i64v };
                    s.con_texto("R0004", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, "índice ");
                        s.c.i(format!("call void @pacto_texto_empuja_entero(ptr {o}, i64 {i64v}, i32 {})", (!it.con_signo && !del_final) as i32));
                        s.g.empuja(&mut s.c, o, " fuera de la lista de ");
                        s.c.i(format!("call void @pacto_texto_empuja_entero(ptr {o}, i64 {len}, i32 1)"));
                        s.g.empuja(&mut s.c, o, " elementos");
                    });
                });
            }
            // Uno negativo, sin signo, es enorme: bastan dos comparaciones.
            Check::Trozo { lista, a, b, mete, pos } => {
                let lt = self.g.norm(&self.tipo(lista));
                let p = self.dir(lista);
                let (x, y) = (self.op_i64(a), self.op_i64(b));
                let hay = if let TN::Array(_, n) = lt { n.to_string() } else { self.largo_lista(lista, &p) };
                let en_orden = self.c.op("icmp ule", "i64", &x.0, &y.0);
                let dentro = self.c.op("icmp ule", "i64", &y.0, &hay);
                let ok = self.c.op("and", "i1", &en_orden, &dentro);
                let (hay, pos) = ((hay, true), *pos);
                let dice: &[_] = if *mete {
                    &[("no se puede meter en el índice ", &y), (" de una lista de ", &hay)]
                } else {
                    &[("trozo ", &x), ("..", &y), (" fuera de la lista de ", &hay)]
                };
                self.si_no(&ok, |s| {
                    s.con_texto("R0004", pos, None, |s, o| {
                        for (antes, (v, sin_signo)) in dice {
                            s.g.empuja(&mut s.c, o, antes);
                            s.c.i(format!("call void @pacto_texto_empuja_entero(ptr {o}, i64 {v}, i32 {})", *sin_signo as i32));
                        }
                        s.g.empuja(&mut s.c, o, " elementos");
                    });
                });
            }
            Check::Rango { v, de, a, pos, en } => {
                let x = self.op(v);
                let x128 = self.a_i128(&x, *de);
                let ok = self.cabe_en(&x128, *a);
                let (a, pos, en) = (*a, *pos, en.clone());
                self.si_no(&ok, |s| s.desborde(&x128, a, false, pos, en.as_deref()));
            }
            Check::Refinado { nombre, v, pos, en } => {
                let t = self.tipo_op(v);
                let lt = self.g.ty(&t);
                let x = self.op(v);
                let p = self.c.alloca(&lt);
                self.g.guarda(&mut self.c, &t, &x, &p);
                let ok = self.c.t();
                self.c.i(format!("{ok} = call i1 {}(ptr {p})", nombre_llvm(&fn_refinado(nombre))));
                let (pos, en, nombre) = (*pos, en.clone(), nombre.clone());
                self.si_no(&ok, |s| {
                    s.con_texto("R0006", pos, en.as_deref(), |s, o| {
                        s.g.empuja(&mut s.c, o, "el valor ");
                        s.g.mostrar_dentro(&mut s.c, o, &p, &t);
                        s.g.empuja(&mut s.c, o, &format!(" no cumple la condición de {nombre}"));
                    });
                });
            }
            Check::Requires { f, cond, frase, pos } => {
                let ok = self.op(cond);
                let why = frase.as_ref().filter(|s| !s.is_empty()).map(|s| format!(": {s}")).unwrap_or_default();
                let msg = format!("no se cumple 'requires' de '{f}' al llamarla{why}");
                let pos = *pos;
                self.si_no(&ok, |s| s.fija("R0001", &msg, pos, None));
            }
            Check::Ensures { f, cond, frase, resultado, pos } => {
                let ok = self.op(cond);
                let why = frase.as_ref().filter(|s| !s.is_empty()).map(|s| format!(": {s}")).unwrap_or_default();
                let (f, pos) = (f.clone(), *pos);
                let t = self.tipo_op(resultado);
                let p = self.ptr_op(resultado);
                self.si_no(&ok, |s| {
                    s.con_texto("R0002", pos, None, |s, o| {
                        s.g.empuja(&mut s.c, o, &format!("'{f}' devolvió "));
                        s.g.mostrar_dentro(&mut s.c, o, &p, &t);
                        s.g.empuja(&mut s.c, o, &format!(" y no cumple su 'ensures'{why}"));
                    });
                });
            }
            Check::Recursion { f, pos } => {
                let d = self.c.load("i64", "@pacto.prof");
                let ok = self.c.op("icmp ult", "i64", &d, &self.g.llamadas.to_string());
                let pos = *pos;
                let callee = self.g.cad_args(f);
                self.si_no(&ok, |s| {
                    let fname = s.nombre_fn(None);
                    s.c.i(format!("call void @pacto_trampa_recursion({callee}, i64 {d}, i32 {}, i32 {}, {fname})", crate::linea(&pos), pos.columna));
                });
            }
        }
    }
}
