//! Las llamadas a C (F7): cómo cruza cada tipo.
//!
//! Los números van como tales (los de menos de 32 bits, extendidos según su signo, como pide la ABI de C), `Bool` como
//! `_Bool`, un recurso y un `CPtr` como su puntero, y `Option[Recurso]` como un puntero que puede ser nulo. `ref` y
//! `mut` de un texto o una lista pasan el puntero a sus datos: los de un texto o una lista vacíos apuntan a un byte
//! cero, nunca a nulo, que para muchas bibliotecas significa otra cosa.

use crate::funcion::F;
use crate::Gen;
use pacto_mir::*;
use pacto_sintaxis::ast::Modo;
use pacto_sintaxis::Pos;

/// Un puntero que puede ser nulo y su valor en Pacto.
fn es_opt_recurso(t: &TN) -> bool {
    matches!(t, TN::Opt(a) if matches!(**a, TN::Recurso(_)))
}

impl Gen<'_> {
    /// Cómo se declara un tipo en la frontera: (atributo, tipo).
    fn ty_c(&mut self, t: &TN) -> (&'static str, String) {
        let t = self.norm(t);
        match &t {
            TN::Int(i) if i.bits < 32 => (if i.con_signo { "signext " } else { "zeroext " }, format!("i{}", i.bits)),
            TN::Bool => ("zeroext ", "i1".into()),
            TN::Unit | TN::Never => ("", "void".into()),
            t if es_opt_recurso(t) => ("", "ptr".into()),
            t => ("", self.ty(t)),
        }
    }

    /// Declara la función de C (una vez, aunque la usen dos módulos o ya la use pacto-rt).
    fn declara_c(&mut self, simbolo: &str) {
        if self.externas.contains_key(simbolo) || crate::DECLARACIONES.contains(&format!("@{simbolo}(")) {
            return;
        }
        let x = self.prog.externas.iter().find(|x| x.simbolo == simbolo).cloned();
        let d = match x {
            // Solo se conoce como cierre de un recurso.
            None => format!("declare void @\"{simbolo}\"(ptr)"),
            Some(x) => {
                let (at, rt) = self.ty_c(&x.ret);
                let ps: Vec<String> = x.params.iter().map(|(m, t)| {
                    if *m != Modo::Own && !(*m == Modo::Ref && matches!(self.norm(t), TN::Recurso(_))) {
                        return "ptr".to_string();
                    }
                    let (a, t) = self.ty_c(t);
                    format!("{t} {}", a.trim_end()).trim_end().to_string()
                }).collect();
                format!("declare {at}{rt} @\"{simbolo}\"({})", ps.join(", "))
            }
        };
        self.externas.insert(simbolo.into(), d);
    }

    /// Cierra el recurso cuyo puntero está en `%v`.
    pub fn cierra_recurso(&mut self, c: &mut crate::Cuerpo, n: &str) {
        let cierre = self.prog.recursos.iter().find(|r| r.nombre == n).expect("recurso declarado").cierre.clone();
        self.declara_c(&cierre);
        let ret = self.prog.externas.iter().find(|x| x.simbolo == cierre).map(|x| x.ret.clone());
        let rt = ret.map_or(("", "void".to_string()), |t| self.ty_c(&t));
        let p = c.load("ptr", "%v");
        c.i(format!("call {}{} @\"{cierre}\"(ptr {p})", rt.0, rt.1));
    }
}

impl F<'_, '_> {
    /// El puntero a los datos de lo prestado; el de lo vacío, a un cero.
    fn datos(&mut self, l: &Lugar) -> String {
        let t = self.tipo(l);
        let p = self.dir(l);
        if matches!(self.g.norm(&t), TN::Array(..)) {
            return p;
        }
        let d = self.c.load("ptr", &p);
        let nulo = self.c.op("icmp eq", "ptr", &d, "null");
        let r = self.c.t();
        self.c.i(format!("{r} = select i1 {nulo}, ptr @pacto.cero, ptr {d}"));
        r
    }

    /// `Option[Recurso]` en `p` como puntero que puede ser nulo.
    fn opt_a_puntero(&mut self, t: &TN, p: &str) -> String {
        let tag = self.c.load("i32", p);
        let hay = self.c.op("icmp eq", "i32", &tag, "1");
        let d = self.g.carga(&mut self.c, t, p, 1, 0);
        let v = self.c.load("ptr", &d);
        let r = self.c.t();
        self.c.i(format!("{r} = select i1 {hay}, ptr {v}, ptr null"));
        r
    }

    /// Y al revés: escribe en `p` el `Option` de un puntero de C.
    fn puntero_a_opt(&mut self, t: &TN, v: &str, p: &str) {
        let hay = self.c.op("icmp ne", "ptr", v, "null");
        let tag = self.c.t();
        self.c.i(format!("{tag} = zext i1 {hay} to i32"));
        let et = self.g.ty(t);
        self.c.i(format!("store {et} zeroinitializer, ptr {p}"));
        self.c.i(format!("store i32 {tag}, ptr {p}"));
        let d = self.g.carga(&mut self.c, t, p, 1, 0);
        self.c.i(format!("store ptr {v}, ptr {d}"));
    }

    /// R0011 si `v` es nulo: el recurso no es `Option`, así que C no podía darlo.
    fn no_nulo(&mut self, v: &str, n: &str, pos: Pos) {
        let nulo = self.c.op("icmp eq", "ptr", v, "null");
        let (mal, bien) = (self.c.l(), self.c.l());
        self.c.i(format!("br i1 {nulo}, label %{mal}, label %{bien}"));
        self.c.etiqueta(&mal);
        let co = self.g.cad_args("R0011");
        let m = self.g.cad_args(&format!("'{n}' dio un puntero nulo donde se declaró que no podía; si puede, decláralo Option"));
        let f = self.nombre_fn(None);
        self.c.i(format!("call void @pacto_trampa_fija({co}, {m}, i32 {}, i32 {}, {f})", crate::linea(&pos), pos.columna));
        self.c.i("unreachable");
        self.c.etiqueta(&bien);
    }

    pub fn externa(&mut self, n: &str, args: &[ArgM], pos: Pos) -> String {
        let x = self.g.prog.externa(n).expect("función externa").clone();
        self.g.declara_c(&x.simbolo);
        let mut a = Vec::new();
        // Lo que C puede haber cambiado, para leerlo después: (temporal, lugar, tipo).
        let mut vuelta: Vec<(String, Lugar, TN)> = Vec::new();
        for arg in args {
            a.push(match arg {
                ArgM::Valor(o) => {
                    let t = self.tipo_op(o);
                    let t = self.g.norm(&t);
                    let (at, lt) = self.g.ty_c(&t);
                    let v = if es_opt_recurso(&t) {
                        let p = self.ptr_op(o);
                        self.opt_a_puntero(&t, &p)
                    } else {
                        self.op(o)
                    };
                    format!("{lt} {at}{v}")
                }
                ArgM::Ref(l) | ArgM::Mut(l) => {
                    let t = self.tipo(l);
                    let t = self.g.norm(&t);
                    match &t {
                        TN::Text | TN::List(_) | TN::Array(..) => format!("ptr {}", self.datos(l)),
                        TN::Recurso(_) if matches!(arg, ArgM::Ref(_)) => {
                            let p = self.dir(l);
                            format!("ptr {}", self.c.load("ptr", &p))
                        }
                        TN::Recurso(_) => {
                            vuelta.push((String::new(), l.clone(), t.clone()));
                            format!("ptr {}", self.dir(l))
                        }
                        t if es_opt_recurso(t) => {
                            let p = self.dir(l);
                            let v = self.opt_a_puntero(t, &p);
                            let tmp = self.c.alloca("ptr");
                            self.c.i(format!("store ptr {v}, ptr {tmp}"));
                            vuelta.push((tmp.clone(), l.clone(), t.clone()));
                            format!("ptr {tmp}")
                        }
                        _ => format!("ptr {}", self.dir(l)),
                    }
                }
            });
        }
        let ret = self.g.norm(&x.ret);
        let (at, rt) = self.g.ty_c(&ret);
        let llamada = format!("call {at}{rt} @\"{}\"({})", x.simbolo, a.join(", "));
        let v = if rt == "void" {
            self.c.i(llamada);
            "0".to_string()
        } else {
            let r = self.c.t();
            self.c.i(format!("{r} = {llamada}"));
            r
        };
        let corto = x.simbolo.clone();
        for (tmp, l, t) in vuelta {
            let p = self.dir(&l);
            if tmp.is_empty() {
                let v = self.c.load("ptr", &p);
                self.no_nulo(&v, &corto, pos);
            } else {
                let v = self.c.load("ptr", &tmp);
                self.puntero_a_opt(&t, &v, &p);
            }
        }
        match &ret {
            TN::Recurso(_) => {
                self.no_nulo(&v, &corto, pos);
                v
            }
            t if es_opt_recurso(t) => {
                let et = self.g.ty(t);
                let p = self.c.alloca(&et);
                self.puntero_a_opt(t, &v, &p);
                self.c.load(&et, &p)
            }
            _ => v,
        }
    }

    /// `Text.de_c`, `Text.de_c_n` y `con_cero`: un `Option[Text]` que rellena pacto-rt.
    pub fn texto_opt(&mut self, llamada: &str, dest: &TN) -> String {
        let t = self.c.alloca("%vec");
        self.c.i(format!("store %vec zeroinitializer, ptr {t}"));
        let r = self.c.t();
        self.c.i(format!("{r} = call i32 @{llamada}, ptr {t})"));
        let ot = self.g.ty(dest);
        let o = self.c.alloca(&ot);
        self.c.i(format!("store {ot} zeroinitializer, ptr {o}"));
        self.c.i(format!("store i32 {r}, ptr {o}"));
        let d = self.g.carga(&mut self.c, dest, &o, 1, 0);
        let x = self.c.load("%vec", &t);
        self.c.i(format!("store %vec {x}, ptr {d}"));
        self.c.load(&ot, &o)
    }
}
