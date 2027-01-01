//! Los tipos de Pacto en LLVM, su tamaño (para la carga de las enumeraciones) y las funciones de ayuda que se
//! escriben una vez por tipo: `drop.T` (libera), `vacia.T` (libera lo que lleva una lista), `copy.T` (copia a fondo), `eq.T`, `cmp.T` (orden), `show.T`
//! (añade el texto del valor) y `contiene.T`.
//!
//! - `Text` y `List[T]`: `%vec = { ptr, i64 len, i64 cap }`.
//! - Registros: `%"r.Nombre" = { campos }`.
//! - `Option`, `Result` y enumeraciones: `%"e.Tipo" = { i32 etiqueta, [K x i64] carga }`; cada variante lee su carga
//!   como la estructura literal de sus campos.
//! - `()` es `i8 0`; `Bool`, `i1`; las llaves, `i32` (el descriptor de la carpeta en las de disco).

use crate::{Cuerpo, Gen};
use pacto_mir::{necesita_liberar, IntT, TN};

/// Un valor que ocupa más bytes que estos se maneja por su dirección. Como un solo valor de LLVM, un Array de miles de
/// números se parte en todos ellos, y compilarlo tarda minutos.
const GRANDE: u64 = 128;

fn redondea(n: u64, a: u64) -> u64 {
    n.div_ceil(a) * a
}

impl Gen<'_> {
    /// El tipo de LLVM de un decimal de estos bits.
    pub fn flot(bits: u8) -> &'static str {
        if bits == 32 { "float" } else { "double" }
    }

    /// El tipo sin refinados, a cualquier profundidad.
    pub fn norm(&self, t: &TN) -> TN {
        match t {
            TN::Refin(_) => self.norm(&self.prog.base(t)),
            TN::List(a) => TN::List(Box::new(self.norm(a))),
            TN::Array(a, n) => TN::Array(Box::new(self.norm(a)), *n),
            TN::Opt(a) => TN::Opt(Box::new(self.norm(a))),
            TN::Res(a, b) => TN::Res(Box::new(self.norm(a)), Box::new(self.norm(b))),
            TN::Never => TN::Unit,
            t => t.clone(),
        }
    }

    pub fn entero(&self, t: &TN) -> Option<IntT> {
        match self.norm(t) {
            TN::Int(i) => Some(i),
            _ => None,
        }
    }

    pub fn libera(&self, t: &TN) -> bool {
        necesita_liberar(self.prog, t)
    }

    /// Las variantes de una enumeración (también `Option` y `Result`): nombre y campos.
    pub fn variantes(&self, t: &TN) -> Vec<(String, Vec<TN>)> {
        match self.norm(t) {
            TN::Opt(a) => vec![("None".into(), vec![]), ("Some".into(), vec![*a])],
            TN::Res(a, b) => vec![("Ok".into(), vec![*a]), ("Err".into(), vec![*b])],
            TN::Enum(n) => self.prog.enumeracion(&n).to_vec(),
            t => panic!("{t:?} no es una enumeración"),
        }
    }

    pub(crate) fn tam_estructura(&self, ts: &[TN]) -> (u64, u64) {
        let (mut off, mut al) = (0, 1);
        for t in ts {
            let (s, a) = self.tam(t);
            off = redondea(off, a) + s;
            al = al.max(a);
        }
        (redondea(off, al), al)
    }

    pub(crate) fn palabras_carga(&self, t: &TN) -> u64 {
        let m = self.variantes(t).iter().map(|(_, f)| self.tam_estructura(f).0).max().unwrap_or(0);
        m.div_ceil(8)
    }

    /// (tamaño, alineación) como los calcula LLVM en x86-64, en ARM64 y en WASM (iguales para estos tipos: en WASM el
    /// puntero de `%vec` ocupa 4 bytes, pero las longitudes de 64 bits lo rellenan hasta 8).
    pub fn tam(&self, t: &TN) -> (u64, u64) {
        match self.norm(t) {
            TN::Int(i) => {
                let b = (i.bits / 8) as u64;
                (b, b)
            }
            TN::Float(b) => ((b / 8) as u64, (b / 8) as u64),
            TN::Bool | TN::Unit | TN::Never => (1, 1),
            TN::Text | TN::List(_) => (24, 8),
            TN::Array(a, n) => {
                let (s, al) = self.tam(&a);
                (s * n, al)
            }
            TN::Key(_) => (4, 4),
            // F7 no compila para WASM: el puntero ocupa 8.
            TN::Recurso(_) | TN::CPtr(_) => (8, 8),
            TN::Rec(n) => {
                let ts: Vec<TN> = self.prog.registro(&n).iter().map(|(_, t)| t.clone()).collect();
                self.tam_estructura(&ts)
            }
            t @ (TN::Opt(_) | TN::Res(..) | TN::Enum(_)) => {
                let k = self.palabras_carga(&t);
                if k == 0 { (4, 4) } else { (8 + 8 * k, 8) }
            }
            t => panic!("tamaño de {t:?}"),
        }
    }

    /// Si un valor de este tipo se maneja por su dirección (`lee`, `guarda`): se pasa y se devuelve por puntero.
    pub fn grande(&self, t: &TN) -> bool {
        self.tam(t).0 > GRANDE
    }

    /// El valor que hay en `p`. De uno grande, su dirección: hay que guardarlo antes de que cambie lo que hay ahí.
    pub fn lee(&mut self, c: &mut Cuerpo, t: &TN, p: &str) -> String {
        if self.grande(t) {
            return p.to_string();
        }
        let lt = self.ty(t);
        c.load(&lt, p)
    }

    /// Guarda en `p` un valor que dio `lee` u otra operación.
    pub fn guarda(&mut self, c: &mut Cuerpo, t: &TN, v: &str, p: &str) {
        if self.grande(t) {
            let (n, a) = self.tam(t);
            c.i(format!("call void @llvm.memcpy.p0.p0.i64(ptr align {a} {p}, ptr align {a} {v}, i64 {n}, i1 false)"));
            return;
        }
        let lt = self.ty(t);
        c.i(format!("store {lt} {v}, ptr {p}"));
    }

    /// Deja a cero lo que hay en `p`.
    pub fn a_cero(&mut self, c: &mut Cuerpo, t: &TN, p: &str) {
        if self.grande(t) {
            let (n, a) = self.tam(t);
            c.i(format!("call void @llvm.memset.p0.i64(ptr align {a} {p}, i8 0, i64 {n}, i1 false)"));
            return;
        }
        let lt = self.ty(t);
        c.i(format!("store {lt} zeroinitializer, ptr {p}"));
    }

    /// Una cabecera de lista (sin capacidad: nadie la libera) que apunta a los `n` elementos de un Array en `p`, para
    /// recorrerlo con `bucle_lista`.
    pub fn cabecera(c: &mut Cuerpo, p: &str, n: impl std::fmt::Display) -> String {
        let h = c.alloca("%vec");
        let dp = c.gep("%vec", &h, "i32 0, i32 0");
        c.i(format!("store ptr {p}, ptr {dp}"));
        let lp = c.gep("%vec", &h, "i32 0, i32 1");
        c.i(format!("store i64 {n}, ptr {lp}"));
        let cp = c.gep("%vec", &h, "i32 0, i32 2");
        c.i(format!("store i64 0, ptr {cp}"));
        h
    }

    /// El tipo de LLVM (y su definición, la primera vez).
    pub fn ty(&mut self, t: &TN) -> String {
        match self.norm(t) {
            TN::Int(i) => format!("i{}", i.bits),
            TN::Float(b) => Gen::flot(b).into(),
            TN::Bool => "i1".into(),
            TN::Unit | TN::Never => "i8".into(),
            TN::Text | TN::List(_) => "%vec".into(),
            TN::Array(a, n) => format!("[{n} x {}]", self.ty(&a)),
            TN::Key(_) => "i32".into(),
            TN::Recurso(_) | TN::CPtr(_) => "ptr".into(),
            TN::Rec(n) => {
                let nombre = format!("%\"r.{n}\"");
                if !self.tipos_def.contains_key(&nombre) {
                    self.tipos_def.insert(nombre.clone(), String::new());
                    let ts: Vec<TN> = self.prog.registro(&n).iter().map(|(_, t)| t.clone()).collect();
                    let cs: Vec<String> = ts.iter().map(|t| self.ty(t)).collect();
                    self.tipos_def.insert(nombre.clone(), format!("{nombre} = type {{ {} }}", cs.join(", ")));
                }
                nombre
            }
            t @ (TN::Opt(_) | TN::Res(..) | TN::Enum(_)) => {
                let nombre = format!("%\"e.{}\"", t.nombre());
                if !self.tipos_def.contains_key(&nombre) {
                    let k = self.palabras_carga(&t);
                    let def = if k == 0 { format!("{nombre} = type {{ i32 }}") } else { format!("{nombre} = type {{ i32, [{k} x i64] }}") };
                    self.tipos_def.insert(nombre.clone(), def);
                }
                nombre
            }
            t => panic!("tipo de LLVM de {t:?}"),
        }
    }

    /// La estructura literal de los campos de una variante.
    pub fn ty_variante(&mut self, t: &TN, v: usize) -> String {
        let fs = self.variantes(t)[v].1.clone();
        let cs: Vec<String> = fs.iter().map(|t| self.ty(t)).collect();
        format!("{{ {} }}", cs.join(", "))
    }

    /// El puntero al campo `f` de la variante `v` de la enumeración en `p`.
    pub fn carga(&mut self, c: &mut Cuerpo, t: &TN, p: &str, v: usize, f: usize) -> String {
        let et = self.ty(t);
        let cp = c.gep(&et, p, "i32 0, i32 1");
        let vt = self.ty_variante(t, v);
        c.gep(&vt, &cp, &format!("i32 0, i32 {f}"))
    }

    /// El puntero al campo `i` del registro en `p`.
    pub fn campo(&mut self, c: &mut Cuerpo, t: &TN, p: &str, i: usize) -> String {
        let rt = self.ty(t);
        c.gep(&rt, p, &format!("i32 0, i32 {i}"))
    }

    /// Una constante entera en LLVM (los bits del valor en esa anchura, con signo).
    pub fn constante(v: i128, i: IntT) -> String {
        if i.bits == 128 {
            return v.to_string();
        }
        let m = (1i128 << i.bits) - 1;
        let b = v & m;
        let s = if b >> (i.bits - 1) & 1 == 1 { b - (1i128 << i.bits) } else { b };
        s.to_string()
    }

    /// Extiende un entero a `i64` (o lo deja) según su signo.
    pub fn a_i64(c: &mut Cuerpo, v: &str, i: IntT) -> String {
        match i.bits {
            64 => v.into(),
            b if b > 64 => {
                let r = c.t();
                c.i(format!("{r} = trunc i{b} {v} to i64"));
                r
            }
            b => {
                let r = c.t();
                c.i(format!("{r} = {} i{b} {v} to i64", if i.con_signo { "sext" } else { "zext" }));
                r
            }
        }
    }

    pub fn empuja(&mut self, c: &mut Cuerpo, out: &str, s: &str) {
        if s.is_empty() {
            return;
        }
        let a = self.cad_args(s);
        c.i(format!("call void @pacto_texto_empuja(ptr {out}, {a})"));
    }

    fn ayudante(&mut self, nombre: &str, cabeza: String, escribe: impl FnOnce(&mut Self, &mut Cuerpo)) {
        if !self.hechos.insert(nombre.to_string()) {
            return;
        }
        let mut c = Cuerpo::default();
        escribe(self, &mut c);
        self.ayudantes += &format!("define internal {cabeza} #2 {{\nentrada:\n{}  br label %cuerpo\ncuerpo:\n{}}}\n\n", c.entrada, c.s);
    }

    // --- show ---

    /// Añade a `out` el texto de lo que hay en `p` (como `show` del intérprete).
    pub fn mostrar(&mut self, c: &mut Cuerpo, out: &str, p: &str, t: &TN) {
        let t = self.norm(t);
        let nombre = format!("show.{}", t.nombre());
        let tt = t.clone();
        self.ayudante(&nombre, format!("void @\"{nombre}\"(ptr %o, ptr %v)"), |g, c| {
            g.cuerpo_mostrar(c, &tt);
            c.i("ret void");
        });
        c.i(format!("call void @\"{nombre}\"(ptr {out}, ptr {p})"));
    }

    /// Añade el texto de lo que hay en `p` al de `out`.
    pub fn anade(&mut self, c: &mut Cuerpo, out: &str, p: &str, t: &TN) {
        if self.norm(t) == TN::Text {
            c.i(format!("call void @pacto_texto_empuja_t(ptr {out}, ptr {p})"));
        } else {
            self.mostrar(c, out, p, t);
        }
    }

    /// Los bytes que puede ocupar el texto de un número. De lo demás, unos cuantos: si no caben, crece.
    pub fn ancho(&self, t: &TN) -> u64 {
        match self.norm(t) {
            TN::Text => 0,
            TN::Int(i) => match i.bits { 8 => 4, 16 => 6, 32 => 11, _ => 20 },
            TN::Float(_) => 24,
            TN::Bool => 5,
            _ => 16,
        }
    }

    /// Como `show_inner`: los textos van entre comillas.
    pub fn mostrar_dentro(&mut self, c: &mut Cuerpo, out: &str, p: &str, t: &TN) {
        if self.norm(t) == TN::Text {
            self.empuja(c, out, "\"");
            c.i(format!("call void @pacto_texto_empuja_t(ptr {out}, ptr {p})"));
            self.empuja(c, out, "\"");
        } else {
            self.mostrar(c, out, p, t);
        }
    }

    fn cuerpo_mostrar(&mut self, c: &mut Cuerpo, t: &TN) {
        match t {
            TN::Int(i) => {
                let lt = format!("i{}", i.bits);
                let v = c.load(&lt, "%v");
                let v = Self::a_i64(c, &v, *i);
                c.i(format!("call void @pacto_texto_empuja_entero(ptr %o, i64 {v}, i32 {})", (!i.con_signo && i.bits == 64) as i32));
            }
            TN::Float(b) => {
                let v = c.load(Gen::flot(*b), "%v");
                let d = if *b == 64 {
                    v
                } else {
                    let r = c.t();
                    c.i(format!("{r} = fpext float {v} to double"));
                    r
                };
                c.i(format!("call void @pacto_texto_empuja_flotante(ptr %o, double {d}, i32 {b})"));
            }
            TN::Bool => {
                let v = c.load("i1", "%v");
                let (si, no, fin) = (c.l(), c.l(), c.l());
                c.i(format!("br i1 {v}, label %{si}, label %{no}"));
                c.etiqueta(&si);
                self.empuja(c, "%o", "true");
                c.i(format!("br label %{fin}"));
                c.etiqueta(&no);
                self.empuja(c, "%o", "false");
                c.i(format!("br label %{fin}"));
                c.etiqueta(&fin);
            }
            TN::Text => c.i("call void @pacto_texto_empuja_t(ptr %o, ptr %v)"),
            TN::Unit | TN::Never => self.empuja(c, "%o", "()"),
            TN::Key(k) => self.empuja(c, "%o", &format!("<llave {k}>")),
            TN::Recurso(_) | TN::CPtr(_) => self.empuja(c, "%o", &format!("<{}>", t.nombre())),
            TN::List(_) | TN::Array(..) => {
                // Un Array se recorre como una lista: una cabecera (sin capacidad) que apunta a sus elementos.
                let (v, a) = match t {
                    TN::Array(a, n) => (Self::cabecera(c, "%v", *n), a),
                    TN::List(a) => ("%v".to_string(), a),
                    _ => unreachable!(),
                };
                self.empuja(c, "%o", "[");
                let et = self.ty(a);
                let a = (**a).clone();
                c.bucle_lista(&v, &et, |c, ep, iv| {
                    let primero = c.op("icmp eq", "i64", iv, "0");
                    let (coma, sigue) = (c.l(), c.l());
                    c.i(format!("br i1 {primero}, label %{sigue}, label %{coma}"));
                    c.etiqueta(&coma);
                    self.empuja(c, "%o", ", ");
                    c.i(format!("br label %{sigue}"));
                    c.etiqueta(&sigue);
                    self.mostrar_dentro(c, "%o", ep, &a);
                });
                self.empuja(c, "%o", "]");
            }
            TN::Rec(n) => {
                let campos = self.prog.registro(n).to_vec();
                self.empuja(c, "%o", &format!("{} {{ ", pacto_comprobar::tipado::sin_tipos(n)));
                for (i, (nombre, ft)) in campos.iter().enumerate() {
                    self.empuja(c, "%o", &format!("{}{nombre}: ", if i > 0 { ", " } else { "" }));
                    let p = self.campo(c, t, "%v", i);
                    self.mostrar_dentro(c, "%o", &p, ft);
                }
                self.empuja(c, "%o", " }");
            }
            TN::Opt(_) | TN::Res(..) | TN::Enum(_) => {
                let prefijo = match t {
                    TN::Enum(n) => format!("{}.", pacto_comprobar::tipado::sin_tipos(n)),
                    _ => String::new(),
                };
                self.por_variante(c, t, "%v", |g, c, v, nombre, campos| {
                    g.empuja(c, "%o", &format!("{prefijo}{nombre}"));
                    if !campos.is_empty() {
                        g.empuja(c, "%o", "(");
                        for (k, ft) in campos.iter().enumerate() {
                            if k > 0 {
                                g.empuja(c, "%o", ", ");
                            }
                            let p = g.carga(c, t, "%v", v, k);
                            g.mostrar_dentro(c, "%o", &p, ft);
                        }
                        g.empuja(c, "%o", ")");
                    }
                });
            }
            t => panic!("show de {t:?}"),
        }
    }

    /// Un `switch` por la etiqueta de la enumeración en `p`, con un bloque por variante.
    pub fn por_variante(&mut self, c: &mut Cuerpo, t: &TN, p: &str, mut f: impl FnMut(&mut Self, &mut Cuerpo, usize, &str, &[TN])) {
        let vs = self.variantes(t);
        let tag = c.load("i32", p);
        let fin = c.l();
        let ls: Vec<String> = vs.iter().map(|_| c.l()).collect();
        let otro = c.l();
        let casos: Vec<String> = ls.iter().enumerate().map(|(i, l)| format!("i32 {i}, label %{l}")).collect();
        c.i(format!("switch i32 {tag}, label %{otro} [ {} ]", casos.join(" ")));
        for (i, (nombre, campos)) in vs.iter().enumerate() {
            c.etiqueta(&ls[i]);
            f(self, c, i, nombre, campos);
            c.i(format!("br label %{fin}"));
        }
        c.etiqueta(&otro);
        c.i("unreachable");
        c.etiqueta(&fin);
    }

    // --- drop ---

    /// Libera lo que hay en `p` (nada si el tipo no reserva memoria).
    pub fn soltar(&mut self, c: &mut Cuerpo, p: &str, t: &TN) {
        if !self.libera(t) {
            return;
        }
        let t = self.norm(t);
        let nombre = format!("drop.{}", t.nombre());
        let tt = t.clone();
        self.ayudante(&nombre, format!("void @\"{nombre}\"(ptr %v)"), |g, c| {
            g.cuerpo_soltar(c, &tt);
            c.i("ret void");
        });
        c.i(format!("call void @\"{nombre}\"(ptr {p})"));
    }

    /// Libera lo que llevan los elementos de la lista que hay en `p`, y no la memoria donde están.
    pub fn vaciar(&mut self, c: &mut Cuerpo, p: &str, t: &TN) {
        let t = self.norm(t);
        let TN::List(a) = &t else { unreachable!("solo se vacía una lista") };
        let (nombre, a) = (format!("vacia.{}", t.nombre()), (**a).clone());
        self.ayudante(&nombre, format!("void @\"{nombre}\"(ptr %v)"), |g, c| {
            let et = g.ty(&a);
            c.bucle_lista("%v", &et, |c, ep, _| g.soltar(c, ep, &a));
            c.i("ret void");
        });
        c.i(format!("call void @\"{nombre}\"(ptr {p})"));
    }

    fn cuerpo_soltar(&mut self, c: &mut Cuerpo, t: &TN) {
        match t {
            TN::Recurso(n) => self.cierra_recurso(c, n),
            TN::Text => {
                // `cap` 0: vacío o un literal estático (no se libera).
                let pc = c.t();
                c.i(format!("{pc} = getelementptr %vec, ptr %v, i32 0, i32 2"));
                let cap = c.load("i64", &pc);
                let suya = c.t();
                c.i(format!("{suya} = icmp ne i64 {cap}, 0"));
                let (si, fin) = (c.l(), c.l());
                c.i(format!("br i1 {suya}, label %{si}, label %{fin}"));
                c.etiqueta(&si);
                let d = c.load("ptr", "%v");
                libera_en_linea(c, &d);
                c.i(format!("br label %{fin}"));
                c.etiqueta(&fin);
            }
            TN::List(a) => {
                if self.libera(a) {
                    let et = self.ty(a);
                    let a = (**a).clone();
                    c.bucle_lista("%v", &et, |c, ep, _| self.soltar(c, ep, &a));
                }
                // Una lista sin reserva tiene el puntero nulo.
                let d = c.load("ptr", "%v");
                let nulo = c.t();
                c.i(format!("{nulo} = icmp eq ptr {d}, null"));
                let (si, fin) = (c.l(), c.l());
                c.i(format!("br i1 {nulo}, label %{fin}, label %{si}"));
                c.etiqueta(&si);
                libera_en_linea(c, &d);
                c.i(format!("br label %{fin}"));
                c.etiqueta(&fin);
            }
            TN::Rec(n) => {
                for (i, (_, ft)) in self.prog.registro(n).to_vec().iter().enumerate() {
                    if self.libera(ft) {
                        let p = self.campo(c, t, "%v", i);
                        self.soltar(c, &p, ft);
                    }
                }
            }
            TN::Opt(_) | TN::Res(..) | TN::Enum(_) => {
                self.por_variante(c, t, "%v", |g, c, v, _, campos| {
                    for (k, ft) in campos.iter().enumerate() {
                        if g.libera(ft) {
                            let p = g.carga(c, t, "%v", v, k);
                            g.soltar(c, &p, ft);
                        }
                    }
                });
            }
            _ => {}
        }
    }

    // --- copy ---

    /// Una copia a fondo de lo que hay en `p`.
    pub fn copiar(&mut self, c: &mut Cuerpo, p: &str, t: &TN) -> String {
        if !self.libera(t) {
            return self.lee(c, t, p);
        }
        let lt = self.ty(t);
        let t = self.norm(t);
        let nombre = format!("copy.{}", t.nombre());
        let tt = t.clone();
        if self.grande(&t) {
            self.ayudante(&nombre, format!("void @\"{nombre}\"(ptr noalias %sale, ptr %v)"), |g, c| {
                let r = g.cuerpo_copiar(c, &tt);
                g.guarda(c, &tt, &r, "%sale");
                c.i("ret void");
            });
            let r = c.alloca(&lt);
            c.i(format!("call void @\"{nombre}\"(ptr {r}, ptr {p})"));
            return r;
        }
        let lt2 = lt.clone();
        self.ayudante(&nombre, format!("{lt} @\"{nombre}\"(ptr %v)"), |g, c| {
            let r = g.cuerpo_copiar(c, &tt);
            c.i(format!("ret {lt2} {r}"));
        });
        let r = c.t();
        c.i(format!("{r} = call {lt} @\"{nombre}\"(ptr {p})"));
        r
    }

    fn cuerpo_copiar(&mut self, c: &mut Cuerpo, t: &TN) -> String {
        match t {
            TN::Text => {
                let o = c.alloca("%vec");
                c.i(format!("call void @pacto_texto_copia(ptr {o}, ptr %v)"));
                c.load("%vec", &o)
            }
            TN::List(a) => {
                let et = self.ty(a);
                let (s, _) = self.tam(a);
                let lp = c.gep("%vec", "%v", "i32 0, i32 1");
                let len = c.load("i64", &lp);
                let n = c.op("mul", "i64", &len, &s.to_string());
                let nuevo = c.t();
                c.i(format!("{nuevo} = call ptr @pacto_reserva(i64 {n})"));
                let a = (**a).clone();
                let et2 = et.clone();
                c.bucle_lista("%v", &et, |c, ep, iv| {
                    let v = self.copiar(c, ep, &a);
                    let dp = c.gep(&et2, &nuevo, &format!("i64 {iv}"));
                    self.guarda(c, &a, &v, &dp);
                });
                let r1 = c.t();
                c.i(format!("{r1} = insertvalue %vec undef, ptr {nuevo}, 0"));
                let r2 = c.t();
                c.i(format!("{r2} = insertvalue %vec {r1}, i64 {len}, 1"));
                let r3 = c.t();
                c.i(format!("{r3} = insertvalue %vec {r2}, i64 {len}, 2"));
                r3
            }
            TN::Rec(n) => {
                let rt = self.ty(t);
                let o = c.alloca(&rt);
                for (i, (_, ft)) in self.prog.registro(n).to_vec().iter().enumerate() {
                    let p = self.campo(c, t, "%v", i);
                    let v = self.copiar(c, &p, ft);
                    let d = self.campo(c, t, &o, i);
                    self.guarda(c, ft, &v, &d);
                }
                self.lee(c, t, &o)
            }
            TN::Opt(_) | TN::Res(..) | TN::Enum(_) => {
                let et = self.ty(t);
                let o = c.alloca(&et);
                let todo = self.lee(c, t, "%v");
                self.guarda(c, t, &todo, &o);
                self.por_variante(c, t, "%v", |g, c, v, _, campos| {
                    for (k, ft) in campos.iter().enumerate() {
                        if g.libera(ft) {
                            let p = g.carga(c, t, "%v", v, k);
                            let x = g.copiar(c, &p, ft);
                            let d = g.carga(c, t, &o, v, k);
                            g.guarda(c, ft, &x, &d);
                        }
                    }
                });
                self.lee(c, t, &o)
            }
            t => panic!("copia de {t:?}"),
        }
    }

    // --- eq y cmp ---

    /// `i1`: ¿son iguales los valores en `a` y `b`?
    pub fn igual(&mut self, c: &mut Cuerpo, a: &str, b: &str, t: &TN) -> String {
        let t = self.norm(t);
        match &t {
            TN::Int(_) | TN::Bool | TN::Key(_) | TN::Recurso(_) | TN::CPtr(_) => {
                let lt = self.ty(&t);
                let x = c.load(&lt, a);
                let y = c.load(&lt, b);
                return c.op("icmp eq", &lt, &x, &y);
            }
            TN::Float(_) => {
                let lt = self.ty(&t);
                let x = c.load(&lt, a);
                let y = c.load(&lt, b);
                return c.op("fcmp oeq", &lt, &x, &y);
            }
            TN::Unit => return "true".into(),
            TN::Text => {
                let r = c.t();
                c.i(format!("{r} = call i1 @pacto.iguales(ptr {a}, ptr {b})"));
                return r;
            }
            _ => {}
        }
        let nombre = format!("eq.{}", t.nombre());
        let tt = t.clone();
        self.ayudante(&nombre, format!("i1 @\"{nombre}\"(ptr %a, ptr %b)"), |g, c| g.cuerpo_igual(c, &tt));
        let r = c.t();
        c.i(format!("{r} = call i1 @\"{nombre}\"(ptr {a}, ptr {b})"));
        r
    }

    /// Dónde están las cabeceras de `%a` y `%b`, dos listas o dos Array, que se comparan igual.
    fn cabeceras(c: &mut Cuerpo, t: &TN) -> (String, String) {
        match t {
            TN::Array(_, n) => (Self::cabecera(c, "%a", *n), Self::cabecera(c, "%b", *n)),
            _ => ("%a".into(), "%b".into()),
        }
    }

    fn cuerpo_igual(&mut self, c: &mut Cuerpo, t: &TN) {
        match t {
            TN::List(a) | TN::Array(a, _) => {
                let et = self.ty(a);
                let (pa, pb) = Self::cabeceras(c, t);
                let la = c.gep("%vec", &pa, "i32 0, i32 1");
                let la = c.load("i64", &la);
                let lb = c.gep("%vec", &pb, "i32 0, i32 1");
                let lb = c.load("i64", &lb);
                let mismo = c.op("icmp eq", "i64", &la, &lb);
                let (sigue, no) = (c.l(), c.l());
                c.i(format!("br i1 {mismo}, label %{sigue}, label %{no}"));
                c.etiqueta(&no);
                c.i("ret i1 false");
                c.etiqueta(&sigue);
                let db = c.gep("%vec", &pb, "i32 0, i32 0");
                let db = c.load("ptr", &db);
                let a = (**a).clone();
                let et2 = et.clone();
                c.bucle_lista(&pa, &et, |c, ep, iv| {
                    let eb = c.gep(&et2, &db, &format!("i64 {iv}"));
                    let r = self.igual(c, ep, &eb, &a);
                    let (bien, mal) = (c.l(), c.l());
                    c.i(format!("br i1 {r}, label %{bien}, label %{mal}"));
                    c.etiqueta(&mal);
                    c.i("ret i1 false");
                    c.etiqueta(&bien);
                });
                c.i("ret i1 true");
            }
            TN::Rec(n) => {
                for (i, (_, ft)) in self.prog.registro(n).to_vec().iter().enumerate() {
                    let pa = self.campo(c, t, "%a", i);
                    let pb = self.campo(c, t, "%b", i);
                    let r = self.igual(c, &pa, &pb, ft);
                    let (bien, mal) = (c.l(), c.l());
                    c.i(format!("br i1 {r}, label %{bien}, label %{mal}"));
                    c.etiqueta(&mal);
                    c.i("ret i1 false");
                    c.etiqueta(&bien);
                }
                c.i("ret i1 true");
            }
            TN::Opt(_) | TN::Res(..) | TN::Enum(_) => {
                let ta = c.load("i32", "%a");
                let tb = c.load("i32", "%b");
                let mismo = c.op("icmp eq", "i32", &ta, &tb);
                let (sigue, no) = (c.l(), c.l());
                c.i(format!("br i1 {mismo}, label %{sigue}, label %{no}"));
                c.etiqueta(&no);
                c.i("ret i1 false");
                c.etiqueta(&sigue);
                self.por_variante(c, t, "%a", |g, c, v, _, campos| {
                    for (k, ft) in campos.iter().enumerate() {
                        let pa = g.carga(c, t, "%a", v, k);
                        let pb = g.carga(c, t, "%b", v, k);
                        let r = g.igual(c, &pa, &pb, ft);
                        let (bien, mal) = (c.l(), c.l());
                        c.i(format!("br i1 {r}, label %{bien}, label %{mal}"));
                        c.etiqueta(&mal);
                        c.i("ret i1 false");
                        c.etiqueta(&bien);
                    }
                });
                c.i("ret i1 true");
            }
            t => panic!("igualdad de {t:?}"),
        }
    }

    /// `i32` -1, 0 o 1: el orden de los valores en `a` y `b` (enteros, Bool, Text y listas, como el intérprete).
    pub fn orden(&mut self, c: &mut Cuerpo, a: &str, b: &str, t: &TN) -> String {
        let t = self.norm(t);
        match &t {
            TN::Int(_) | TN::Bool => {
                let lt = self.ty(&t);
                let x = c.load(&lt, a);
                let y = c.load(&lt, b);
                let s = matches!(t, TN::Int(i) if i.con_signo);
                let lo = c.op(if s { "icmp slt" } else { "icmp ult" }, &lt, &x, &y);
                let hi = c.op(if s { "icmp sgt" } else { "icmp ugt" }, &lt, &x, &y);
                let r1 = c.t();
                c.i(format!("{r1} = select i1 {hi}, i32 1, i32 0"));
                let r = c.t();
                c.i(format!("{r} = select i1 {lo}, i32 -1, i32 {r1}"));
                return r;
            }
            // Con NaN ni menor ni mayor: 0.
            TN::Float(_) => {
                let lt = self.ty(&t);
                let x = c.load(&lt, a);
                let y = c.load(&lt, b);
                let lo = c.op("fcmp olt", &lt, &x, &y);
                let hi = c.op("fcmp ogt", &lt, &x, &y);
                let r1 = c.t();
                c.i(format!("{r1} = select i1 {hi}, i32 1, i32 0"));
                let r = c.t();
                c.i(format!("{r} = select i1 {lo}, i32 -1, i32 {r1}"));
                return r;
            }
            TN::Text => {
                let r = c.t();
                c.i(format!("{r} = call i32 @pacto_texto_cmp(ptr {a}, ptr {b})"));
                return r;
            }
            TN::List(_) | TN::Array(..) => {}
            t => panic!("no sé ordenar {}", t.nombre()),
        }
        let nombre = format!("cmp.{}", t.nombre());
        let tt = t.clone();
        self.ayudante(&nombre, format!("i32 @\"{nombre}\"(ptr %a, ptr %b)"), |g, c| {
            let (TN::List(el) | TN::Array(el, _)) = &tt else { unreachable!() };
            let et = g.ty(el);
            let (pa, pb) = Self::cabeceras(c, &tt);
            let la = c.gep("%vec", &pa, "i32 0, i32 1");
            let la = c.load("i64", &la);
            let lb = c.gep("%vec", &pb, "i32 0, i32 1");
            let lb = c.load("i64", &lb);
            let da = c.gep("%vec", &pa, "i32 0, i32 0");
            let da = c.load("ptr", &da);
            let db = c.gep("%vec", &pb, "i32 0, i32 0");
            let db = c.load("ptr", &db);
            let menor = c.op("icmp ult", "i64", &la, &lb);
            let n = c.t();
            c.i(format!("{n} = select i1 {menor}, i64 {la}, i64 {lb}"));
            let i = c.alloca("i64");
            c.i(format!("store i64 0, ptr {i}"));
            let (cab, dentro, fin) = (c.l(), c.l(), c.l());
            c.i(format!("br label %{cab}"));
            c.etiqueta(&cab);
            let iv = c.load("i64", &i);
            let sigue = c.op("icmp ult", "i64", &iv, &n);
            c.i(format!("br i1 {sigue}, label %{dentro}, label %{fin}"));
            c.etiqueta(&dentro);
            let ea = c.gep(&et, &da, &format!("i64 {iv}"));
            let eb = c.gep(&et, &db, &format!("i64 {iv}"));
            let ig = g.igual(c, &ea, &eb, el);
            let (otro, distinto) = (c.l(), c.l());
            c.i(format!("br i1 {ig}, label %{otro}, label %{distinto}"));
            c.etiqueta(&distinto);
            let r = g.orden(c, &ea, &eb, el);
            c.i(format!("ret i32 {r}"));
            c.etiqueta(&otro);
            let s = c.op("add", "i64", &iv, "1");
            c.i(format!("store i64 {s}, ptr {i}"));
            c.i(format!("br label %{cab}"));
            c.etiqueta(&fin);
            let lo = c.op("icmp ult", "i64", &la, &lb);
            let hi = c.op("icmp ugt", "i64", &la, &lb);
            let r1 = c.t();
            c.i(format!("{r1} = select i1 {hi}, i32 1, i32 0"));
            let r = c.t();
            c.i(format!("{r} = select i1 {lo}, i32 -1, i32 {r1}"));
            c.i(format!("ret i32 {r}"));
        });
        let r = c.t();
        c.i(format!("{r} = call i32 @\"{nombre}\"(ptr {a}, ptr {b})"));
        r
    }

    /// `i1`: ¿está el valor en `x` en la lista en `l`?
    pub fn contiene(&mut self, c: &mut Cuerpo, l: &str, x: &str, el: &TN) -> String {
        let el = self.norm(el);
        let nombre = format!("contiene.{}", el.nombre());
        let e2 = el.clone();
        self.ayudante(&nombre, format!("i1 @\"{nombre}\"(ptr %l, ptr %x)"), |g, c| {
            let et = g.ty(&e2);
            c.bucle_lista("%l", &et, |c, ep, _| {
                let r = g.igual(c, ep, "%x", &e2);
                let (si, no) = (c.l(), c.l());
                c.i(format!("br i1 {r}, label %{si}, label %{no}"));
                c.etiqueta(&si);
                c.i("ret i1 true");
                c.etiqueta(&no);
            });
            c.i("ret i1 false");
        });
        let r = c.t();
        c.i(format!("{r} = call i1 @\"{nombre}\"(ptr {l}, ptr {x})"));
        r
    }
}

/// `pacto_libera` sin llamarla, si el programa no tiene hilos (ver `SUELTA`). `d` no es nulo.
fn libera_en_linea(c: &mut Cuerpo, d: &str) {
    c.i(format!("call void @pacto.suelta(ptr {d})"));
}
