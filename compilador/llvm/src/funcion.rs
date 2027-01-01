//! Una función de la MIR en LLVM IR. Cada local es una `alloca` (las de valor, su valor; las de puntero, la
//! dirección) y cada bandera otra (`i1`); `mem2reg` de LLVM las pasa a registros. Lo que ocupa mucho (`Gen::grande`) no
//! es nunca un valor de LLVM: se maneja por su dirección, se copia al recibirlo y se devuelve escribiéndolo en `%sale`.

use crate::cortos::{cortos, de_antes};
use crate::{Cuerpo, Gen};
use pacto_comprobar::tipos::lee_entero;
use pacto_mir::*;
use std::collections::{HashMap, HashSet};

pub(crate) struct F<'a, 'm> {
    pub g: &'a mut Gen<'m>,
    pub f: &'a FuncionMir,
    pub c: Cuerpo,
    banderas: HashMap<LocalId, String>,
    /// Las listas prestadas con `ref`: su cabecera no cambia mientras dura la llamada (nadie más la puede cambiar,
    /// E0505), así que su puntero y su largo se leen una vez al entrar: (puntero a los datos, largo).
    cabeceras: HashMap<LocalId, (String, String)>,
    /// Mientras se escribe un lado de un `if` sin saltar (`cortos`), si es el que toca.
    pub toca: Option<String>,
    /// Lo que puede valer algo de antes de ese lado.
    de_antes: HashSet<LocalId>,
}

pub(crate) fn nombre_llvm(f: &str) -> String {
    format!("@\"p.{f}\"")
}


/// El sitio en el programa de un `Array` de números escritos, si lo es.
fn tabla(g: &mut Gen, el: &TN, ops: &[Op]) -> Option<String> {
    let son: Vec<String> = ops.iter().map(|o| if let Op::Const(c) = o { Some(constante(c)) } else { None }).collect::<Option<_>>()?;
    if son.is_empty() { return None; }
    let et = g.ty(el);
    Some(g.tabla(format!("[{} x {et}] [{et} {}]", son.len(), son.join(&format!(", {et} ")))))
}

/// Las variables que son siempre la misma tabla de números escritos, y dónde está en el programa: no hace falta copiarla a
/// la pila. Tienen un solo valor, y nada las cambia, tampoco con `swap`, ni se presta con `mut`.
fn tablas(g: &mut Gen, f: &FuncionMir) -> HashMap<LocalId, String> {
    let mut valores: Vec<Vec<&Valor>> = vec![vec![]; f.locales.len()];
    let mut tocadas: HashSet<LocalId> = (0..f.n_params).collect();
    for ins in f.bloques.iter().flat_map(|b| &b.instr) {
        let Instr::Asigna(l, v) = ins else { continue };
        if l.proy.is_empty() { valores[l.local].push(v); } else { tocadas.insert(l.local); }
        if let Valor::Llama(_, args) | Valor::Externa(_, args, _) | Valor::Par(_, args) = v {
            tocadas.extend(args.iter().filter_map(|a| if let ArgM::Mut(l) = a { Some(l.local) } else { None }));
        }
        if let Valor::Intr(n, args, _) = v && n == "m.swap" && let Op::Lugar(l) = &args[0] {
            tocadas.insert(l.local);
        }
    }
    let mut da: HashMap<LocalId, String> = HashMap::new();
    loop {
        let antes = da.len();
        for (k, l) in f.locales.iter().enumerate() {
            let [v] = valores[k][..] else { continue };
            if da.contains_key(&k) || tocadas.contains(&k) || l.clase == ClaseMir::Puntero { continue; }
            let TN::Array(..) = g.norm(&l.ty) else { continue };
            match v {
                Valor::Usa(Op::Lugar(de)) if de.proy.is_empty() => {
                    if let Some(t) = da.get(&de.local).cloned() { da.insert(k, t); }
                }
                Valor::Lista(el, ops) => {
                    if let Some(t) = tabla(g, el, ops) { da.insert(k, t); }
                }
                _ => {}
            }
        }
        if da.len() == antes { return da; }
    }
}

pub(crate) fn generar(g: &mut Gen, f: &FuncionMir) -> String {
    let tablas = tablas(g, f);
    let mut x = F { g, f, c: Cuerpo::default(), banderas: HashMap::new(), cabeceras: HashMap::new(), toca: None, de_antes: HashSet::new() };
    let mut params = Vec::new();
    let por_fuera = !x.g.prog.devuelve_puntero(&f.nombre) && x.g.grande(&f.ret);
    if por_fuera {
        params.push("ptr noalias %sale".to_string());
    }
    for (i, l) in f.locales.iter().enumerate() {
        let lt = if l.clase == ClaseMir::Puntero { "ptr".to_string() } else { x.g.ty(&l.ty) };
        if let Some(t) = tablas.get(&i) {
            x.c.entrada += &format!("  %x{i} = getelementptr i8, ptr {t}, i64 0\n");
            continue;
        }
        x.c.entrada += &format!("  %x{i} = alloca {lt}\n");
        if i < f.n_params {
            // E0505 prohíbe prestar lo mismo con `mut` y en otro argumento: los punteros que recibe no se solapan.
            // Lo prestado con `ref` no se escribe.
            let solo_lee = x.g.prog.funciones.iter().find(|t| t.nombre == f.nombre)
                .is_some_and(|t| t.params.get(i) == Some(&pacto_sintaxis::ast::Modo::Ref));
            let atributo = match (l.clase == ClaseMir::Puntero, solo_lee) {
                (true, true) => " noalias readonly",
                (true, false) => " noalias",
                _ => "",
            };
            if l.clase != ClaseMir::Puntero && x.g.grande(&l.ty) {
                params.push(format!("ptr %a{i}"));
                let mut c = Cuerpo::default();
                x.g.guarda(&mut c, &l.ty, &format!("%a{i}"), &format!("%x{i}"));
                x.c.entrada += &c.s;
                continue;
            }
            params.push(format!("{lt}{atributo} %a{i}"));
            x.c.entrada += &format!("  store {lt} %a{i}, ptr %x{i}\n");
            if solo_lee && l.clase == ClaseMir::Puntero && matches!(x.g.norm(&l.ty), TN::List(_)) {
                x.c.entrada += &format!("  %h{i}.d = load ptr, ptr %a{i}\n  %h{i}.lp = getelementptr %vec, ptr %a{i}, i32 0, i32 1\n  %h{i}.l = load i64, ptr %h{i}.lp\n");
                x.cabeceras.insert(i, (format!("%h{i}.d"), format!("%h{i}.l")));
            }
        }
    }
    for b in &f.bloques {
        for ins in &b.instr {
            if let Instr::Bandera(l, _) | Instr::LiberaSi(l) | Instr::VaciaSi(l) = ins
                && !x.banderas.contains_key(l)
            {
                let n = format!("%f{l}");
                x.c.entrada += &format!("  {n} = alloca i1\n  store i1 false, ptr {n}\n");
                x.banderas.insert(*l, n);
            }
        }
    }
    if f.cuenta_llamadas {
        x.c.entrada += "  %prof = load i64, ptr @pacto.prof\n  %prof1 = add i64 %prof, 1\n  store i64 %prof1, ptr @pacto.prof\n";
    }
    let cortos = cortos(x.g.prog, f);
    if !cortos.is_empty() {
        x.de_antes = de_antes(f);
    }
    let lados: HashSet<BloqueId> = cortos.values().flat_map(|c| [c.0, c.1]).collect();
    for (i, b) in f.bloques.iter().enumerate().filter(|(i, _)| !lados.contains(i)) {
        x.c.etiqueta(&format!("b{i}"));
        for ins in &b.instr {
            if !matches!(ins, Instr::Asigna(l, _) if tablas.contains_key(&l.local)) {
                x.instr(ins);
            }
        }
        let (Some((si, no, sigue)), Fin::Si(o, ..)) = (cortos.get(&i), &b.fin) else {
            x.fin(&b.fin);
            continue;
        };
        let toca = x.op(o);
        x.toca = Some(toca.clone());
        f.bloques[*si].instr.iter().for_each(|ins| x.instr(ins));
        x.toca = Some(x.c.op("xor", "i1", &toca, "true"));
        f.bloques[*no].instr.iter().for_each(|ins| x.instr(ins));
        x.toca = None;
        x.fin(&Fin::Salta(*sigue));
    }
    let rt = match () {
        _ if por_fuera => "void".to_string(),
        _ if x.g.prog.devuelve_puntero(&f.nombre) => "ptr".to_string(),
        _ => x.g.ty(&f.ret),
    };
    format!("define internal {rt} {}({}) #2 {{\nentry:\n{}  br label %b0\n{}}}\n\n", nombre_llvm(&f.nombre), params.join(", "), x.c.entrada, x.c.s)
}

fn constante(c: &Const) -> String {
    match c {
        Const::Int(v, t) => Gen::constante(*v, *t),
        // LLVM escribe los decimales, también los `float`, como el `double` exacto en hexadecimal.
        Const::Float(x, _) => format!("0x{:016X}", x.to_bits()),
        Const::Bool(b) => b.to_string(),
        Const::Unit => "0".into(),
        Const::Nulo(_) => "null".into(),
    }
}

impl F<'_, '_> {
    /// Un `par for`: deja en la pila las direcciones de lo que usa el cuerpo y llama a `pacto_par` con un trampolín,
    /// que las lee y llama al cuerpo con su trozo del rango. El trampolín pone también cuántas llamadas anidadas van
    /// (R0009), que cada hilo cuenta aparte.
    fn par(&mut self, n: &str, args: &[ArgM]) {
        let (ArgM::Valor(desde), ArgM::Valor(hasta)) = (&args[0], &args[1]) else { unreachable!("un par lleva su rango") };
        let t = self.tipo_op(desde);
        let it = self.g.entero(&t).expect("rango entero");
        let lt = self.g.ty(&t);
        let (a, b) = (self.op(desde), self.op(hasta));
        let hay = self.c.op(if it.con_signo { "icmp slt" } else { "icmp ult" }, &lt, &a, &b);
        let (a, b) = (Gen::a_i64(&mut self.c, &a, it), Gen::a_i64(&mut self.c, &b, it));
        let dif = self.c.op("sub", "i64", &b, &a);
        let vueltas = self.c.t();
        self.c.i(format!("{vueltas} = select i1 {hay}, i64 {dif}, i64 0"));
        let ent = self.c.alloca(&format!("[{} x i64]", args.len()));
        let prof = self.c.load("i64", "@pacto.prof");
        self.c.i(format!("store i64 {prof}, ptr {ent}"));
        let mut tr = format!("  %p = load i64, ptr %e\n  store i64 %p, ptr @pacto.prof\n");
        let mut pasa = String::new();
        for (k, x) in args.iter().enumerate().skip(2) {
            let (ArgM::Ref(l) | ArgM::Mut(l)) = x else { unreachable!("lo de fuera va por puntero") };
            let p = self.dir(l);
            let d = self.c.gep("i64", &ent, &format!("i64 {k}"));
            self.c.i(format!("store ptr {p}, ptr {d}"));
            tr += &format!("  %d{k} = getelementptr i64, ptr %e, i64 {k}\n  %a{k} = load ptr, ptr %d{k}\n");
            pasa += &format!(", ptr %a{k}");
        }
        let (d, h) = if it.bits < 64 {
            tr += &format!("  %dt = trunc i64 %d to {lt}\n  %ht = trunc i64 %h to {lt}\n");
            ("%dt", "%ht")
        } else {
            ("%d", "%h")
        };
        let rt = self.g.ty(&TN::Unit);
        tr += &format!("  %r = call {rt} {}({lt} {d}, {lt} {h}{pasa})\n  ret void\n", nombre_llvm(n));
        self.g.ayudantes += &format!("define internal void @\"par.{n}\"(ptr %e, i64 %d, i64 %h) #2 {{\n{tr}}}\n\n");
        self.c.i(format!("call void @pacto_par(ptr @\"par.{n}\", ptr {ent}, i64 {a}, i64 {vueltas})"));
    }

    pub fn tipo(&self, l: &Lugar) -> TN {
        self.f.tipo(self.g.prog, l)
    }

    pub fn tipo_op(&self, o: &Op) -> TN {
        self.f.tipo_op(self.g.prog, o)
    }

    /// La función que dice un diagnóstico de aquí (`en`, si lo hay).
    pub fn nombre_fn(&mut self, en: Option<&str>) -> String {
        let n = en.unwrap_or(if self.f.nombre.starts_with("refinado.") { "" } else { pacto_mir::nombre_visible(&self.f.nombre) }).to_string();
        if n.is_empty() { "ptr null, i64 0".into() } else { self.g.cad_args(&n) }
    }

    /// La dirección de un lugar.
    pub fn dir(&mut self, l: &Lugar) -> String {
        let loc = &self.f.locales[l.local];
        let mut p = if loc.clase == ClaseMir::Puntero { self.c.load("ptr", &format!("%x{}", l.local)) } else { format!("%x{}", l.local) };
        for (k, pr) in l.proy.iter().enumerate() {
            let t = self.tipo(&Lugar { local: l.local, proy: l.proy[..k].to_vec() });
            p = match pr {
                Proy::Campo(i) => self.g.campo(&mut self.c, &t, &p, *i),
                Proy::Indice(o) if matches!(self.g.norm(&t), TN::Array(..)) => {
                    let at = self.g.ty(&t);
                    let i = self.op(o);
                    let it = self.g.entero(&self.tipo_op(o)).expect("índice entero");
                    let i = Gen::a_i64(&mut self.c, &i, it);
                    self.c.gep(&at, &p, &format!("i64 0, i64 {i}"))
                }
                Proy::Indice(o) => {
                    let TN::List(el) = self.g.norm(&t) else { panic!("índice sobre {t:?}") };
                    let et = self.g.ty(&el);
                    let data = match self.cabeceras.get(&l.local) {
                        Some((d, _)) if k == 0 => d.clone(),
                        _ => {
                            let dp = self.c.gep("%vec", &p, "i32 0, i32 0");
                            self.c.load("ptr", &dp)
                        }
                    };
                    let i = self.op(o);
                    let it = self.g.entero(&self.tipo_op(o)).expect("índice entero");
                    let i = Gen::a_i64(&mut self.c, &i, it);
                    self.c.gep(&et, &data, &format!("i64 {i}"))
                }
                Proy::Carga(v, f) => self.g.carga(&mut self.c, &t, &p, *v, *f),
            };
        }
        p
    }

    /// El valor de un operando.
    pub fn op(&mut self, o: &Op) -> String {
        match o {
            Op::Const(c) => constante(c),
            Op::Lugar(l) => {
                let t = self.tipo(l);
                let p = self.dir(l);
                self.g.lee(&mut self.c, &t, &p)
            }
        }
    }

    /// Un puntero a un operando (su lugar, o una copia en la pila de una constante).
    pub fn ptr_op(&mut self, o: &Op) -> String {
        match o {
            Op::Lugar(l) => self.dir(l),
            _ => {
                let t = self.tipo_op(o);
                let lt = self.g.ty(&t);
                let v = self.op(o);
                let p = self.c.alloca(&lt);
                self.c.i(format!("store {lt} {v}, ptr {p}"));
                p
            }
        }
    }

    fn instr(&mut self, ins: &Instr) {
        match ins {
            Instr::Asigna(l, Valor::Fija(k)) => {
                if let Some((t, n)) = self.g.fija(*k) {
                    self.cabeceras.insert(l.local, (t, n.to_string()));
                }
                self.c.i(format!("store ptr @l.{k}, ptr %x{}", l.local));
            }
            Instr::Asigna(l, Valor::Direccion(src)) if l.proy.is_empty() && self.f.locales[l.local].clase == ClaseMir::Puntero => {
                let p = self.dir(src);
                self.c.i(format!("store ptr {p}, ptr %x{}", l.local));
            }
            // Lo que devuelve, prestado, una función con región: un puntero.
            Instr::Asigna(l, v @ Valor::Llama(..)) if l.proy.is_empty() && self.f.locales[l.local].clase == ClaseMir::Puntero => {
                let t = self.f.locales[l.local].ty.clone();
                let p = self.valor(v, &t);
                self.c.i(format!("store ptr {p}, ptr %x{}", l.local));
            }
            // `Array.fill(x)`: x en cada elemento, recorriendo el Array como una lista.
            Instr::Asigna(l, Valor::Relleno(o)) => {
                let t = self.tipo(l);
                let TN::Array(el, n) = self.g.norm(&t) else { panic!("relleno sobre {t:?}") };
                let et = self.g.ty(&el);
                let x = self.op(o);
                let p = self.dir(l);
                let h = Gen::cabecera(&mut self.c, &p, n);
                self.c.bucle_lista(&h, &et, |c, ep, _| c.i(format!("store {et} {x}, ptr {ep}")));
            }
            Instr::Asigna(l, v) => {
                let t = self.tipo(l);
                let mut val = self.valor(v, &t);
                let p = self.dir(l);
                if let Some(toca) = self.toca.clone() && self.de_antes.contains(&l.local) {
                    let antes = self.g.lee(&mut self.c, &t, &p);
                    val = self.c.escoge(&self.g.ty(&t), &toca, &val, &antes);
                }
                self.g.guarda(&mut self.c, &t, &val, &p);
            }
            Instr::Bandera(l, b) => {
                let f = self.banderas[l].clone();
                self.c.i(format!("store i1 {b}, ptr {f}"));
            }
            Instr::LiberaSi(l) | Instr::VaciaSi(l) => {
                let Some(fl) = self.banderas.get(l).cloned() else { return };
                let v = self.c.load("i1", &fl);
                let (si, fin) = (self.c.l(), self.c.l());
                self.c.i(format!("br i1 {v}, label %{si}, label %{fin}"));
                self.c.etiqueta(&si);
                let t = self.f.locales[*l].ty.clone();
                let p = self.dir(&Lugar::de(*l));
                if matches!(ins, Instr::VaciaSi(_)) { self.g.vaciar(&mut self.c, &p, &t) } else { self.g.soltar(&mut self.c, &p, &t) }
                self.c.i(format!("store i1 false, ptr {fl}"));
                self.c.i(format!("br label %{fin}"));
                self.c.etiqueta(&fin);
            }
            Instr::Libera(l) => {
                let t = self.tipo(l);
                let p = self.dir(l);
                self.g.soltar(&mut self.c, &p, &t);
            }
            Instr::Check(ch) => self.check(ch),
        }
    }

    fn fin(&mut self, fin: &Fin) {
        match fin {
            Fin::Salta(b) => self.c.i(format!("br label %b{b}")),
            Fin::Si(o, a, b) => {
                let v = self.op(o);
                self.c.i(format!("br i1 {v}, label %b{a}, label %b{b}"));
            }
            Fin::Segun(o, casos, otro) => {
                let v = self.op(o);
                let cs: Vec<String> = casos.iter().map(|(k, d)| format!("i32 {k}, label %b{d}")).collect();
                self.c.i(format!("switch i32 {v}, label %b{otro} [ {} ]", cs.join(" ")));
            }
            Fin::Devuelve(o) => {
                let puntero = self.g.prog.devuelve_puntero(&self.f.nombre);
                let rt = if puntero { "ptr".to_string() } else { self.g.ty(&self.f.ret) };
                let v = match o {
                    Op::Lugar(l) if puntero => self.c.load("ptr", &format!("%x{}", l.local)),
                    _ => self.op(o),
                };
                if self.f.cuenta_llamadas {
                    let p = self.c.load("i64", "@pacto.prof");
                    let p1 = self.c.op("sub", "i64", &p, "1");
                    self.c.i(format!("store i64 {p1}, ptr @pacto.prof"));
                }
                if !puntero && self.g.grande(&self.f.ret) {
                    let t = self.f.ret.clone();
                    self.g.guarda(&mut self.c, &t, &v, "%sale");
                    self.c.i("ret void");
                } else {
                    self.c.i(format!("ret {rt} {v}"));
                }
            }
            Fin::Inalcanzable => self.c.i("unreachable"),
        }
    }

    /// Un valor nuevo de un `%vec` que se llena por puntero (pacto-rt).
    fn por_salida(&mut self, ty: &str, llamada: impl FnOnce(&mut Self, &str)) -> String {
        let o = self.c.alloca(ty);
        self.c.i(format!("store {ty} zeroinitializer, ptr {o}"));
        llamada(self, &o);
        self.c.load(ty, &o)
    }

    /// `y` si se cumple `y cual x`; si no, `x`.
    fn elige(&mut self, cual: &str, lt: &str, x: &str, y: &str) -> String {
        let si = self.c.op(cual, lt, y, x);
        self.c.escoge(lt, &si, y, x)
    }

    fn valor(&mut self, v: &Valor, dest: &TN) -> String {
        match v {
            Valor::Usa(o) => self.op(o),
            Valor::Arit(o, a, b, t) => {
                let lt = format!("i{}", t.bits);
                let (x, y) = (self.op(a), self.op(b));
                let signo = |s: &Self, o: &Op| s.g.entero(&s.tipo_op(o)).is_some_and(|t| t.con_signo);
                match *o {
                    "/" | "%" if signo(self, a) != signo(self, b) => {
                        let (r, menos) = self.dividido(o, &x, &y, signo(self, a));
                        self.con_su_signo("i64", r, menos)
                    }
                    "min" | "max" => {
                        let cual = match (*o, t.con_signo) { ("min", true) => "slt", ("min", _) => "ult", (_, true) => "sgt", _ => "ugt" };
                        self.elige(&format!("icmp {cual}"), &lt, &x, &y)
                    }
                    "&" => self.c.op("and", &lt, &x, &y),
                    "|" => self.c.op("or", &lt, &x, &y),
                    "^" => self.c.op("xor", &lt, &x, &y),
                    "<<" | ">>" => {
                        // Cuántos bits ya está comprobado: cabe en cualquier tipo.
                        let bt = self.g.entero(&self.tipo_op(b)).expect("entero").bits;
                        let y = if bt == t.bits {
                            y
                        } else {
                            let r = self.c.t();
                            self.c.i(format!("{r} = {} i{bt} {y} to {lt}", if bt > t.bits { "trunc" } else { "zext" }));
                            r
                        };
                        self.c.op(match (*o, t.con_signo) { ("<<", _) => "shl", (_, true) => "ashr", _ => "lshr" }, &lt, &x, &y)
                    }
                    "+" | "+%" => self.c.op("add", &lt, &x, &y),
                    "-" | "-%" => self.c.op("sub", &lt, &x, &y),
                    "*" | "*%" => self.c.op("mul", &lt, &x, &y),
                    "/" => self.c.op(if t.con_signo { "sdiv" } else { "udiv" }, &lt, &x, &y),
                    _ if t.con_signo => {
                        // `srem MIN, -1` es indefinido en LLVM; en Pacto da 0.
                        let m1 = self.c.op("icmp eq", &lt, &y, "-1");
                        let y1 = self.c.t();
                        self.c.i(format!("{y1} = select i1 {m1}, {lt} 1, {lt} {y}"));
                        let r = self.c.op("srem", &lt, &x, &y1);
                        let r2 = self.c.t();
                        self.c.i(format!("{r2} = select i1 {m1}, {lt} 0, {lt} {r}"));
                        r2
                    }
                    _ => self.c.op("urem", &lt, &x, &y),
                }
            }
            Valor::Cmp(o, a, b, t) => self.comparar(o, a, b, t),
            Valor::No(a) => {
                let x = self.op(a);
                self.c.op("xor", "i1", &x, "true")
            }
            Valor::Conv(a, de, h) | Valor::Recorta(a, de, h) => {
                let x = self.op(a);
                if de.bits == h.bits {
                    return x;
                }
                let r = self.c.t();
                let op = if h.bits < de.bits { "trunc" } else if de.con_signo { "sext" } else { "zext" };
                self.c.i(format!("{r} = {op} i{} {x} to i{}", de.bits, h.bits));
                r
            }
            Valor::Fija(_) => unreachable!("una constante va en una variable Puntero"),
            Valor::Texto(s) => {
                // Un literal no reserva: apunta a su constante con `cap` 0 (ver `Texto` en pacto-rt).
                let (n, l) = self.g.cad(s.as_bytes());
                let r = self.c.t();
                if l == 0 {
                    self.c.i(format!("{r} = select i1 true, %vec zeroinitializer, %vec zeroinitializer"));
                } else {
                    self.c.i(format!("{r} = insertvalue %vec {{ ptr null, i64 {l}, i64 0 }}, ptr {n}, 0"));
                }
                r
            }
            Valor::Concat(a, b) => {
                let (pa, pb) = (self.ptr_op(a), self.ptr_op(b));
                if let TN::List(el) = self.g.norm(dest) {
                    let (s, _) = self.g.tam(&el);
                    return self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_lista_junta(ptr {o}, ptr {pa}, ptr {pb}, i64 {s})")));
                }
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_texto_concat(ptr {o}, ptr {pa}, ptr {pb})")))
            }
            // Un Array escrito como lista: un valor de LLVM con sus N elementos o, si es grande, en la pila.
            Valor::Lista(el, ops) if matches!(self.g.norm(dest), TN::Array(..)) => {
                let at = self.g.ty(dest);
                if self.g.grande(dest) {
                    if let Some(t) = tabla(self.g, el, ops) { return t; }
                    let et = self.g.ty(el);
                    let p = self.c.alloca(&at);
                    for (i, o) in ops.iter().enumerate() {
                        let v = self.op(o);
                        let d = self.c.gep(&et, &p, &format!("i64 {i}"));
                        self.g.guarda(&mut self.c, el, &v, &d);
                    }
                    return p;
                }
                let mut r = "undef".to_string();
                for (i, o) in ops.iter().enumerate() {
                    let t = self.tipo_op(o);
                    let et = self.g.ty(&t);
                    let v = self.op(o);
                    let n = self.c.t();
                    self.c.i(format!("{n} = insertvalue {at} {r}, {et} {v}, {i}"));
                    r = n;
                }
                r
            }
            Valor::Relleno(_) => unreachable!("el relleno se escribe en su sitio"),
            Valor::ListaFija(el, v) => format!("{{ ptr {}, i64 {}, i64 0 }}", self.g.tabla_de(el, v), v.len()),
            Valor::Lista(el, ops) | Valor::ListaPila(el, ops) => {
                if ops.is_empty() {
                    return "zeroinitializer".into();
                }
                let et = self.g.ty(el);
                let n = ops.len();
                let en_la_pila = matches!(v, Valor::ListaPila(..));
                let p = if en_la_pila {
                    self.c.alloca(&format!("[{n} x {et}]"))
                } else {
                    let (s, _) = self.g.tam(el);
                    let p = self.c.t();
                    self.c.i(format!("{p} = call ptr @pacto_reserva(i64 {})", s * n as u64));
                    p
                };
                for (i, o) in ops.iter().enumerate() {
                    let v = self.op(o);
                    let d = self.c.gep(&et, &p, &format!("i64 {i}"));
                    self.g.guarda(&mut self.c, el, &v, &d);
                }
                let r1 = self.c.t();
                self.c.i(format!("{r1} = insertvalue %vec undef, ptr {p}, 0"));
                let r2 = self.c.t();
                self.c.i(format!("{r2} = insertvalue %vec {r1}, i64 {n}, 1"));
                let r3 = self.c.t();
                self.c.i(format!("{r3} = insertvalue %vec {r2}, i64 {}, 2", if en_la_pila { 0 } else { n }));
                r3
            }
            Valor::Registro(n, ops) => {
                let t = TN::Rec(n.clone());
                let rt = self.g.ty(&t);
                let campos = self.g.prog.registro(n).to_vec();
                if self.g.grande(&t) {
                    let p = self.c.alloca(&rt);
                    for (i, (o, (_, ft))) in ops.iter().zip(&campos).enumerate() {
                        let v = self.op(o);
                        let d = self.g.campo(&mut self.c, &t, &p, i);
                        self.g.guarda(&mut self.c, ft, &v, &d);
                    }
                    return p;
                }
                let mut acc = "undef".to_string();
                for (i, (o, (_, ft))) in ops.iter().zip(&campos).enumerate() {
                    let v = self.op(o);
                    let ftl = self.g.ty(ft);
                    let r = self.c.t();
                    self.c.i(format!("{r} = insertvalue {rt} {acc}, {ftl} {v}, {i}"));
                    acc = r;
                }
                if campos.is_empty() { "zeroinitializer".into() } else { acc }
            }
            Valor::Variante(t, i, ops) => {
                let et = self.g.ty(t);
                let p = self.c.alloca(&et);
                self.g.a_cero(&mut self.c, t, &p);
                self.c.i(format!("store i32 {i}, ptr {p}"));
                let campos = self.g.variantes(t)[*i].1.clone();
                for (k, (o, ft)) in ops.iter().zip(&campos).enumerate() {
                    let v = self.op(o);
                    let d = self.g.carga(&mut self.c, t, &p, *i, k);
                    self.g.guarda(&mut self.c, ft, &v, &d);
                }
                self.g.lee(&mut self.c, t, &p)
            }
            Valor::Llama(n, args) => {
                let mut a = Vec::new();
                for x in args {
                    a.push(match x {
                        ArgM::Valor(o) => {
                            let t = self.tipo_op(o);
                            let lt = if self.g.grande(&t) { "ptr".to_string() } else { self.g.ty(&t) };
                            let v = self.op(o);
                            format!("{lt} {v}")
                        }
                        ArgM::Ref(l) | ArgM::Mut(l) => {
                            let p = self.dir(l);
                            format!("ptr {p}")
                        }
                    });
                }
                let puntero = self.g.prog.devuelve_puntero(n);
                let rt = if puntero { "ptr".to_string() } else { self.g.ty(dest) };
                if !puntero && self.g.grande(dest) {
                    let r = self.c.alloca(&rt);
                    a.insert(0, format!("ptr {r}"));
                    self.c.i(format!("call void {}({})", nombre_llvm(n), a.join(", ")));
                    return r;
                }
                let r = self.c.t();
                self.c.i(format!("{r} = call {rt} {}({})", nombre_llvm(n), a.join(", ")));
                r
            }
            Valor::Externa(n, args, pos) => self.externa(n, args, *pos),
            Valor::Par(n, args) => {
                self.par(n, args);
                "0".into()
            }
            Valor::Intr(n, ops, pos) => self.intrinseco(n, ops, *pos, dest),
            Valor::Copia(l) => {
                let t = self.tipo(l);
                let p = self.dir(l);
                self.g.copiar(&mut self.c, &p, &t)
            }
            Valor::Direccion(l) => self.dir(l),
            Valor::Vista(l) => {
                let p = self.dir(l);
                let h = self.c.load("%vec", &p);
                let r = self.c.t();
                self.c.i(format!("{r} = insertvalue %vec {h}, i64 0, 2"));
                r
            }
            Valor::Etiqueta(l) => {
                let p = self.dir(l);
                self.c.load("i32", &p)
            }
            Valor::Mostrar(o) => {
                let t = self.tipo_op(o);
                let p = self.ptr_op(o);
                self.por_salida("%vec", |x, out| x.g.mostrar(&mut x.c, out, &p, &t))
            }
            // IEEE 754 sin banderas: ni `fast` ni `contract`, para que todo destino dé lo mismo.
            Valor::AritF(o, a, b, bits) => {
                let lt = Gen::flot(*bits);
                let (x, y) = (self.op(a), self.op(b));
                if let "min" | "max" = *o {
                    return self.elige(if *o == "min" { "fcmp olt" } else { "fcmp ogt" }, lt, &x, &y);
                }
                let i = match *o {
                    "+" => "fadd",
                    "-" => "fsub",
                    "*" => "fmul",
                    _ => "fdiv",
                };
                self.c.op(i, lt, &x, &y)
            }
            Valor::NegF(a, bits) => {
                let x = self.op(a);
                let r = self.c.t();
                self.c.i(format!("{r} = fneg {} {x}", Gen::flot(*bits)));
                r
            }
            Valor::AFlot(a, bits) => {
                let de = self.g.norm(&self.tipo_op(a));
                let x = self.op(a);
                let h = Gen::flot(*bits);
                let (i, dt) = match de {
                    TN::Int(t) => (if t.con_signo { "sitofp" } else { "uitofp" }, format!("i{}", t.bits)),
                    TN::Float(b) if b == *bits => return x,
                    TN::Float(b) => (if b < *bits { "fpext" } else { "fptrunc" }, Gen::flot(b).to_string()),
                    t => panic!("a decimal desde {t:?}"),
                };
                let r = self.c.t();
                self.c.i(format!("{r} = {i} {dt} {x} to {h}"));
                r
            }
            Valor::AEntero(a) => {
                let TN::Float(b) = self.g.norm(&self.tipo_op(a)) else { panic!("a_i64 de algo que no es decimal") };
                let x = self.op(a);
                let r = self.c.t();
                self.c.i(format!("{r} = fptosi {} {x} to i64", Gen::flot(b)));
                r
            }
        }
    }

    fn comparar(&mut self, o: &str, a: &Op, b: &Op, t: &TN) -> String {
        let t = self.g.norm(t);
        let pred = |s: bool| match (o, s) {
            ("==", _) => "eq",
            ("!=", _) => "ne",
            ("<", true) => "slt",
            ("<=", true) => "sle",
            (">", true) => "sgt",
            (">=", true) => "sge",
            ("<", false) => "ult",
            ("<=", false) => "ule",
            (">", false) => "ugt",
            _ => "uge",
        };
        match &t {
            TN::Int(i) => {
                let (x, y) = (self.op(a), self.op(b));
                self.c.op(&format!("icmp {}", pred(i.con_signo)), &format!("i{}", i.bits), &x, &y)
            }
            // Ordenadas (falsas con NaN) salvo `!=`, que con NaN es verdad: como IEEE 754 y el intérprete.
            TN::Float(bits) => {
                let (x, y) = (self.op(a), self.op(b));
                let p = match o {
                    "==" => "oeq",
                    "!=" => "une",
                    "<" => "olt",
                    "<=" => "ole",
                    ">" => "ogt",
                    _ => "oge",
                };
                self.c.op(&format!("fcmp {p}"), Gen::flot(*bits), &x, &y)
            }
            TN::Bool => {
                let (x, y) = (self.op(a), self.op(b));
                self.c.op(&format!("icmp {}", pred(false)), "i1", &x, &y)
            }
            TN::Unit => (o == "==" || o == "<=" || o == ">=").to_string(),
            _ if o == "==" || o == "!=" => {
                let (pa, pb) = (self.ptr_op(a), self.ptr_op(b));
                let r = self.g.igual(&mut self.c, &pa, &pb, &t);
                if o == "==" { r } else { self.c.op("xor", "i1", &r, "true") }
            }
            _ => {
                let (pa, pb) = (self.ptr_op(a), self.ptr_op(b));
                let r = self.g.orden(&mut self.c, &pa, &pb, &t);
                self.c.op(&format!("icmp {}", pred(true)), "i32", &r, "0")
            }
        }
    }

    /// Construye en memoria un `Result[T, IoError]` a partir del código de pacto-rt (0 Ok, 1 NotFound, 2 Denied,
    /// 3 Invalid con su mensaje en `err`) y lo carga. Con `acaba`, un `Result[Text, RunError]`: 4 es Failed, con el código
    /// ahí, lo que escribió en `ok` y lo que dijo en `err`. En un `Result[(), NetError]`, 1 es InUse y 4, Closed.
    fn resultado_io(&mut self, dest: &TN, codigo: &str, ok: Option<(&str, &str)>, err: &str, acaba: Option<&str>) -> String {
        let et = self.g.ty(dest);
        let p = self.c.alloca(&et);
        self.c.i(format!("store {et} zeroinitializer, ptr {p}"));
        let (bien, mal, fin) = (self.c.l(), self.c.l(), self.c.l());
        let es_ok = self.c.op("icmp eq", "i32", codigo, "0");
        self.c.i(format!("br i1 {es_ok}, label %{bien}, label %{mal}"));
        self.c.etiqueta(&bien);
        self.c.i(format!("store i32 0, ptr {p}"));
        if let Some((ty, v)) = ok {
            let d = self.g.carga(&mut self.c, dest, &p, 0, 0);
            let x = self.c.load(ty, v);
            self.c.i(format!("store {ty} {x}, ptr {d}"));
        }
        self.c.i(format!("br label %{fin}"));
        self.c.etiqueta(&mal);
        self.c.i(format!("store i32 1, ptr {p}"));
        let TN::Res(_, io) = self.g.norm(dest) else { panic!("{dest:?} no es un Result") };
        let de_red = *io == TN::Enum("NetError".into());
        let ep = self.g.carga(&mut self.c, dest, &p, 1, 0);
        let vs = self.g.variantes(&io);
        let idx = |n: &str| vs.iter().position(|(v, _)| v == n).expect("variante del preludio");
        let (nf, de, inv) = (idx(if de_red { "InUse" } else { "NotFound" }), idx("Denied"), idx("Invalid"));
        let tag = self.c.t();
        self.c.i(format!("{tag} = sub i32 {codigo}, 1"));
        let t1 = self.c.t();
        self.c.i(format!("{t1} = icmp eq i32 {codigo}, 1"));
        let t2 = self.c.t();
        self.c.i(format!("{t2} = icmp eq i32 {codigo}, 2"));
        let s1 = self.c.t();
        self.c.i(format!("{s1} = select i1 {t2}, i32 {de}, i32 {inv}"));
        let s2 = self.c.t();
        self.c.i(format!("{s2} = select i1 {t1}, i32 {nf}, i32 {s1}"));
        let _ = tag;
        self.c.i(format!("store i32 {s2}, ptr {ep}"));
        if de_red {
            let t4 = self.c.op("icmp eq", "i32", codigo, "4");
            let s4 = self.c.t();
            self.c.i(format!("{s4} = select i1 {t4}, i32 {}, i32 {s2}", idx("Closed")));
            self.c.i(format!("store i32 {s4}, ptr {ep}"));
        }
        let es_inv = self.c.op("icmp eq", "i32", codigo, "3");
        let (si, no) = (self.c.l(), self.c.l());
        self.c.i(format!("br i1 {es_inv}, label %{si}, label %{no}"));
        self.c.etiqueta(&si);
        let mp = self.g.carga(&mut self.c, &io, &ep, inv, 0);
        let m = self.c.load("%vec", err);
        self.c.i(format!("store %vec {m}, ptr {mp}"));
        self.c.i(format!("br label %{no}"));
        self.c.etiqueta(&no);
        if let (Some(n), Some((_, o))) = (acaba, ok) {
            let mal = idx("Failed");
            let es_mal = self.c.op("icmp eq", "i32", codigo, "4");
            let (si, no) = (self.c.l(), self.c.l());
            self.c.i(format!("br i1 {es_mal}, label %{si}, label %{no}"));
            self.c.etiqueta(&si);
            self.c.i(format!("store i32 {mal}, ptr {ep}"));
            for (k, (ty, v)) in [("i8", n), ("%vec", o), ("%vec", err)].into_iter().enumerate() {
                let d = self.g.carga(&mut self.c, &io, &ep, mal, k);
                let x = self.c.load(ty, v);
                self.c.i(format!("store {ty} {x}, ptr {d}"));
            }
            self.c.i(format!("br label %{no}"));
            self.c.etiqueta(&no);
        }
        self.c.i(format!("br label %{fin}"));
        self.c.etiqueta(&fin);
        self.c.load(&et, &p)
    }

    /// `x` con más bits: `como` dice la instrucción y de qué tipo viene.
    fn convierte(&mut self, como: &str, x: &str, a: &str) -> String {
        let r = self.c.t();
        self.c.i(format!("{r} = {como} {x} to {a}"));
        r
    }

    fn pos_args(&mut self, pos: pacto_sintaxis::Pos) -> String {
        let f = self.nombre_fn(None);
        format!("i32 {}, i32 {}, {f}", crate::linea(&pos), pos.columna)
    }

    fn intrinseco(&mut self, n: &str, ops: &[Op], pos: pacto_sintaxis::Pos, dest: &TN) -> String {
        let recv_t = self.g.norm(&self.tipo_op(&ops[0]));
        match n {
            "f.sqrt" | "f.abs" => {
                let TN::Float(b) = recv_t else { panic!("{n} de algo que no es decimal") };
                let x = self.op(&ops[0]);
                let r = self.c.t();
                let lt = Gen::flot(b);
                self.c.i(format!("{r} = call {lt} @llvm.{}.f{b}({lt} {x})", if n == "f.sqrt" { "sqrt" } else { "fabs" }));
                r
            }
            "m.len" | "m.is_empty" => {
                let p = self.ptr_op(&ops[0]);
                let guardado = match &ops[0] {
                    Op::Lugar(l) if l.proy.is_empty() => self.cabeceras.get(&l.local).map(|(_, n)| n.clone()),
                    _ => None,
                };
                let len = if let Some(n) = guardado {
                    n
                } else if recv_t == TN::Text {
                    let r = self.c.t();
                    self.c.i(format!("{r} = call i64 @pacto_texto_len_chars(ptr {p})"));
                    r
                } else {
                    let lp = self.c.gep("%vec", &p, "i32 0, i32 1");
                    self.c.load("i64", &lp)
                };
                if n == "m.len" { len } else { self.c.op("icmp eq", "i64", &len, "0") }
            }
            "m.byte_len" => {
                let p = self.ptr_op(&ops[0]);
                let lp = self.c.gep("%vec", &p, "i32 0, i32 1");
                self.c.load("i64", &lp)
            }
            "m.hash" => {
                let con = match &recv_t {
                    TN::Text => format!("resume(ptr {}", self.ptr_op(&ops[0])),
                    TN::Float(b) => {
                        let x = self.op(&ops[0]);
                        let x = if *b == 32 { self.convierte("fpext float", &x, "double") } else { x };
                        format!("mezcla_decimal(double {x}")
                    }
                    TN::Int(t) => {
                        let x = self.op(&ops[0]);
                        let como = format!("{} i{}", if t.con_signo { "sext" } else { "zext" }, t.bits);
                        format!("mezcla(i64 {}", if t.bits == 64 { x } else { self.convierte(&como, &x, "i64") })
                    }
                    t => panic!("hash de {t:?}"),
                };
                let r = self.c.t();
                self.c.i(format!("{r} = call i64 @pacto.{con})"));
                r
            }
            "m.es_nulo" => {
                let v = self.op(&ops[0]);
                self.c.op("icmp eq", "ptr", &v, "null")
            }
            "m.con_cero" => {
                let p = self.ptr_op(&ops[0]);
                self.texto_opt(&format!("pacto_texto_con_cero(ptr {p}"), dest)
            }
            // Una lista de bytes y un texto son lo mismo en memoria: basta con copiar (y mirar que sea UTF-8).
            "m.bytes" | "m.bytes_suyos" => {
                let p = self.ptr_op(&ops[0]);
                let o = self.c.alloca("%vec");
                self.c.i(format!("call void @pacto_texto_{}(ptr {p}, ptr {o})", &n[2..]));
                self.c.load("%vec", &o)
            }
            // `l[a..b]`: dónde empieza y cuántos son. Si solo se mira, basta con eso.
            "m.trozo" | "m.trozo_visto" => {
                let mut p = self.ptr_op(&ops[0]);
                let (TN::List(el) | TN::Array(el, _)) = &recv_t else { panic!("un trozo de {recv_t:?}") };
                if matches!(recv_t, TN::List(_)) {
                    p = self.c.load("ptr", &p);
                }
                let (et, (tam, _)) = (self.g.ty(el), self.g.tam(el));
                let (a, b) = (self.op_i64(&ops[1]).0, self.op_i64(&ops[2]).0);
                let q = self.c.gep(&et, &p, &format!("i64 {a}"));
                let hay = self.c.op("sub", "i64", &b, &a);
                if n == "m.trozo_visto" {
                    let x = self.c.t();
                    self.c.i(format!("{x} = insertvalue %vec zeroinitializer, ptr {q}, 0"));
                    let y = self.c.t();
                    self.c.i(format!("{y} = insertvalue %vec {x}, i64 {hay}, 1"));
                    return y;
                }
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_lista_trozo(ptr {o}, ptr {q}, i64 {hay}, i64 {tam})")))
            }
            // `[v; n]`: su memoria de una vez, y `v` en cada sitio. Si los bytes no caben en 64 bits, no hay memoria para ellos.
            "m.llena" => {
                let (x, n) = (self.op(&ops[0]), self.op(&ops[1]));
                let (et, (tam, _)) = (self.g.ty(&recv_t), self.g.tam(&recv_t));
                let intr = "llvm.umul.with.overflow.i64";
                self.g.intrinsecos.insert(format!("declare {{ i64, i1 }} @{intr}(i64, i64)"));
                let r = self.c.t();
                self.c.i(format!("{r} = call {{ i64, i1 }} @{intr}(i64 {n}, i64 {tam})"));
                let (bytes, pasa) = (self.c.t(), self.c.t());
                self.c.i(format!("{bytes} = extractvalue {{ i64, i1 }} {r}, 0"));
                self.c.i(format!("{pasa} = extractvalue {{ i64, i1 }} {r}, 1"));
                let pide = self.c.t();
                self.c.i(format!("{pide} = select i1 {pasa}, i64 -1, i64 {bytes}"));
                let p = self.c.t();
                self.c.i(format!("{p} = call ptr @pacto_reserva(i64 {pide})"));
                let h = Gen::cabecera(&mut self.c, &p, &n);
                let g = &mut self.g;
                self.c.bucle_lista(&h, &et, |c, ep, _| g.guarda(c, &recv_t, &x, ep));
                let r1 = self.c.t();
                self.c.i(format!("{r1} = insertvalue %vec undef, ptr {p}, 0"));
                let r2 = self.c.t();
                self.c.i(format!("{r2} = insertvalue %vec {r1}, i64 {n}, 1"));
                let r3 = self.c.t();
                self.c.i(format!("{r3} = insertvalue %vec {r2}, i64 {n}, 2"));
                r3
            }
            "m.utf8" | "m.utf8_suyos" => {
                let p = self.ptr_op(&ops[0]);
                self.texto_opt(&format!("pacto_bytes_{}(ptr {p}", &n[2..]), dest)
            }
            "m.de_c" => {
                let v = self.op(&ops[0]);
                self.texto_opt(&format!("pacto_texto_de_c(ptr {v}"), dest)
            }
            "m.de_c_n" => {
                let (v, n) = (self.op(&ops[0]), self.op(&ops[1]));
                self.texto_opt(&format!("pacto_texto_de_c_n(ptr {v}, i64 {n}"), dest)
            }
            "m.empuja" => {
                let (p, x) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                if let TN::List(el) = recv_t {
                    let (s, _) = self.g.tam(&el);
                    self.c.i(format!("call void @pacto_lista_anade(ptr {p}, ptr {x}, i64 {s})"));
                } else {
                    let t = self.tipo_op(&ops[1]);
                    self.g.anade(&mut self.c, &p, &x, &t);
                }
                "0".into()
            }
            // Los elementos de una lista pasan a otra, sin copiar lo que llevan.
            "m.vierte" => {
                let TN::List(el) = recv_t else { panic!("vierte sobre {recv_t:?}") };
                let (s, _) = self.g.tam(&el);
                let (p, x) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                self.c.i(format!("call void @pacto_lista_anade(ptr {p}, ptr {x}, i64 {s})"));
                let l = self.c.gep("%vec", &x, "i32 0, i32 1");
                self.c.i(format!("store i64 0, ptr {l}"));
                "0".into()
            }
            // `a + b + c`: cuenta antes lo que ocupa todo y reserva una vez.
            "m.une" => {
                let partes: Vec<(String, TN)> = ops.iter().map(|o| (self.ptr_op(o), self.tipo_op(o))).collect();
                let mut hay = partes.iter().map(|(_, t)| self.g.ancho(t)).sum::<u64>().to_string();
                for (p, _) in partes.iter().filter(|(_, t)| self.g.norm(t) == TN::Text) {
                    let lp = self.c.gep("%vec", p, "i32 0, i32 1");
                    let l = self.c.load("i64", &lp);
                    hay = self.c.op("add", "i64", &hay, &l);
                }
                self.por_salida("%vec", |x, o| {
                    x.c.i(format!("call void @pacto_texto_con_sitio(ptr {o}, i64 {hay})"));
                    partes.iter().for_each(|(p, t)| x.g.anade(&mut x.c, o, p, t));
                })
            }
            "m.push" | "m.insert" => {
                let TN::List(el) = recv_t else { panic!("push sobre {recv_t:?}") };
                let et = self.g.ty(&el);
                let (s, _) = self.g.tam(&el);
                let i = (n == "m.insert").then(|| self.op_i64(&ops[1]).0);
                let v = self.op(&ops[ops.len() - 1]);
                let p = self.ptr_op(&ops[0]);
                let lp = self.c.gep("%vec", &p, "i32 0, i32 1");
                let len = self.c.load("i64", &lp);
                let cp = self.c.gep("%vec", &p, "i32 0, i32 2");
                let cap = self.c.load("i64", &cp);
                let lleno = self.c.op("icmp eq", "i64", &len, &cap);
                let (crece, sigue) = (self.c.l(), self.c.l());
                self.c.i(format!("br i1 {lleno}, label %{crece}, label %{sigue}"));
                self.c.etiqueta(&crece);
                self.c.i(format!("call void @pacto_lista_crece(ptr {p}, i64 {s})"));
                self.c.i(format!("br label %{sigue}"));
                self.c.etiqueta(&sigue);
                let dp = self.c.gep("%vec", &p, "i32 0, i32 0");
                let data = self.c.load("ptr", &dp);
                let d = self.c.gep(&et, &data, &format!("i64 {}", i.as_ref().unwrap_or(&len)));
                if let Some(i) = i {
                    let sigue = self.c.gep(&et, &d, "i64 1");
                    self.corre(&sigue, &d, &len, &i, s);
                }
                self.g.guarda(&mut self.c, &el, &v, &d);
                let l1 = self.c.op("add", "i64", &len, "1");
                self.c.i(format!("store i64 {l1}, ptr {lp}"));
                "0".into()
            }
            "m.remove" => {
                let TN::List(el) = recv_t else { panic!("remove sobre {recv_t:?}") };
                let et = self.g.ty(&el);
                let (s, _) = self.g.tam(&el);
                let i = self.op_i64(&ops[1]).0;
                let p = self.ptr_op(&ops[0]);
                let lp = self.c.gep("%vec", &p, "i32 0, i32 1");
                let len = self.c.load("i64", &lp);
                let l1 = self.c.op("sub", "i64", &len, "1");
                let dp = self.c.gep("%vec", &p, "i32 0, i32 0");
                let data = self.c.load("ptr", &dp);
                let d = self.c.gep(&et, &data, &format!("i64 {i}"));
                let mut v = self.g.lee(&mut self.c, &el, &d);
                if self.g.grande(&el) {
                    v = self.c.alloca(&et);
                    self.g.guarda(&mut self.c, &el, &d, &v);
                }
                let sigue = self.c.gep(&et, &d, "i64 1");
                self.corre(&d, &sigue, &l1, &i, s);
                self.c.i(format!("store i64 {l1}, ptr {lp}"));
                v
            }
            // Los dos sitios pueden ser el mismo.
            "m.swap" => {
                let t = self.tipo_op(&ops[0]);
                let (p, q) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                let mut v = self.g.lee(&mut self.c, &t, &p);
                let w = self.g.lee(&mut self.c, &t, &q);
                if self.g.grande(&t) {
                    let et = self.g.ty(&t);
                    v = self.c.alloca(&et);
                    self.g.guarda(&mut self.c, &t, &p, &v);
                }
                self.g.guarda(&mut self.c, &t, &w, &p);
                self.g.guarda(&mut self.c, &t, &v, &q);
                "0".into()
            }
            "m.take" => {
                let ot = self.g.ty(dest);
                let p = self.ptr_op(&ops[0]);
                let mut v = self.g.lee(&mut self.c, dest, &p);
                if self.g.grande(dest) {
                    v = self.c.alloca(&ot);
                    self.g.guarda(&mut self.c, dest, &p, &v);
                }
                self.g.a_cero(&mut self.c, dest, &p);
                v
            }
            "m.pop" => {
                let TN::List(el) = recv_t else { panic!("pop sobre {recv_t:?}") };
                let et = self.g.ty(&el);
                let ot = self.g.ty(dest);
                let r = self.c.alloca(&ot);
                self.g.a_cero(&mut self.c, dest, &r);
                let p = self.ptr_op(&ops[0]);
                let lp = self.c.gep("%vec", &p, "i32 0, i32 1");
                let len = self.c.load("i64", &lp);
                let vacia = self.c.op("icmp eq", "i64", &len, "0");
                let (hay, fin) = (self.c.l(), self.c.l());
                self.c.i(format!("br i1 {vacia}, label %{fin}, label %{hay}"));
                self.c.etiqueta(&hay);
                let l1 = self.c.op("sub", "i64", &len, "1");
                self.c.i(format!("store i64 {l1}, ptr {lp}"));
                let dp = self.c.gep("%vec", &p, "i32 0, i32 0");
                let data = self.c.load("ptr", &dp);
                let e = self.c.gep(&et, &data, &format!("i64 {l1}"));
                let v = self.g.lee(&mut self.c, &el, &e);
                self.c.i(format!("store i32 1, ptr {r}"));
                let d = self.g.carga(&mut self.c, dest, &r, 1, 0);
                self.g.guarda(&mut self.c, &el, &v, &d);
                self.c.i(format!("br label %{fin}"));
                self.c.etiqueta(&fin);
                self.g.lee(&mut self.c, dest, &r)
            }
            "m.contains" => {
                let (pr, px) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                match recv_t {
                    TN::Text => {
                        let r = self.c.t();
                        self.c.i(format!("{r} = call i32 @pacto_texto_contains(ptr {pr}, ptr {px})"));
                        self.c.op("icmp ne", "i32", &r, "0")
                    }
                    TN::List(el) => self.g.contiene(&mut self.c, &pr, &px, &el),
                    TN::Array(el, n) => {
                        let h = Gen::cabecera(&mut self.c, &pr, n);
                        self.g.contiene(&mut self.c, &h, &px, &el)
                    }
                    t => panic!("contains sobre {t:?}"),
                }
            }
            "m.starts_with" | "m.ends_with" => {
                let (pr, px) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_texto_{}(ptr {pr}, ptr {px})", &n[2..]));
                self.c.op("icmp ne", "i32", &r, "0")
            }
            "m.join" => {
                let (pr, ps) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_texto_join(ptr {o}, ptr {pr}, ptr {ps})")))
            }
            "m.con_decimales" => {
                let x = self.op(&ops[0]);
                let x = if self.g.norm(&self.tipo_op(&ops[0])) == TN::Float(64) {
                    x
                } else {
                    let r = self.c.t();
                    self.c.i(format!("{r} = fpext float {x} to double"));
                    r
                };
                let n = self.op(&ops[1]);
                self.por_salida("%vec", |s, o| s.c.i(format!("call void @pacto_texto_con_decimales(ptr {o}, double {x}, i64 {n})")))
            }
            "m.en_base" => {
                let (v, sin_signo) = self.op_i64(&ops[0]);
                let cual = self.op(&ops[1]);
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_texto_en_base(ptr {o}, i64 {v}, i32 {}, i32 {cual})", sin_signo as i32)))
            }
            "m.ajusta" => {
                let p = self.ptr_op(&ops[0]);
                let (n, lado) = (self.op(&ops[1]), self.op(&ops[2]));
                self.c.i(format!("call void @pacto_texto_ajusta(ptr {p}, i64 {n}, i32 {lado})"));
                "0".into()
            }
            "m.trim" | "m.to_upper" | "m.to_lower" | "m.lines" => {
                let pr = self.ptr_op(&ops[0]);
                let f = match n {
                    "m.trim" => "pacto_texto_trim",
                    "m.to_upper" => "pacto_texto_upper",
                    "m.to_lower" => "pacto_texto_lower",
                    _ => "pacto_texto_lines",
                };
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @{f}(ptr {o}, ptr {pr})")))
            }
            "m.split" => {
                let (pr, ps) = (self.ptr_op(&ops[0]), self.ptr_op(&ops[1]));
                let pa = self.pos_args(pos);
                self.por_salida("%vec", |x, o| x.c.i(format!("call void @pacto_texto_split(ptr {o}, ptr {pr}, ptr {ps}, {pa})")))
            }
            "m.parse_float" => {
                let pr = self.ptr_op(&ops[0]);
                self.lee_numero(&pr, dest, None)
            }
            _ if let Some(e) = n.strip_prefix("m.").and_then(lee_entero).and_then(IntT::de_nombre) => {
                let pr = self.ptr_op(&ops[0]);
                self.lee_numero(&pr, dest, Some(e))
            }
            "m.en_rango" => {
                let p = self.ptr_op(&ops[0]);
                let i = self.op(&ops[1]);
                let it = self.g.entero(&self.tipo_op(&ops[1])).expect("índice entero");
                let l = match &ops[0] {
                    Op::Lugar(l) => l.clone(),
                    _ => Lugar { local: usize::MAX, proy: vec![] },
                };
                let hay = if let TN::Array(_, n) = recv_t { n.to_string() } else { self.largo_lista(&l, &p) };
                self.en_rango(&hay, &i, it)
            }
            "llave.print_error" => {
                self.c.i("call void @pacto_a_errores(i32 1)");
                self.intrinseco("llave.print", ops, pos, dest);
                self.c.i("call void @pacto_a_errores(i32 0)");
                "0".into()
            }
            "llave.print" => {
                let t = self.tipo_op(&ops[1]);
                // Un número o un Bool se escriben sin reservar memoria (F3.4).
                match self.g.norm(&t) {
                    TN::Int(i) => {
                        let v = self.op(&ops[1]);
                        let v = crate::Gen::a_i64(&mut self.c, &v, i);
                        self.c.i(format!("call void @pacto_print_entero(i64 {v}, i32 {})", (!i.con_signo && i.bits == 64) as i32));
                        return "0".into();
                    }
                    TN::Float(b) => {
                        let v = self.op(&ops[1]);
                        let d = if b == 64 {
                            v
                        } else {
                            let r = self.c.t();
                            self.c.i(format!("{r} = fpext float {v} to double"));
                            r
                        };
                        self.c.i(format!("call void @pacto_print_flotante(double {d}, i32 {b})"));
                        return "0".into();
                    }
                    TN::Bool => {
                        let v = self.op(&ops[1]);
                        let r = self.c.t();
                        self.c.i(format!("{r} = zext i1 {v} to i32"));
                        self.c.i(format!("call void @pacto_print_bool(i32 {r})"));
                        return "0".into();
                    }
                    _ => {}
                }
                if self.g.norm(&t) == TN::Text {
                    let p = self.ptr_op(&ops[1]);
                    self.c.i(format!("call void @pacto_print(ptr {p})"));
                } else {
                    let p = self.ptr_op(&ops[1]);
                    let o = self.c.alloca("%vec");
                    self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
                    self.g.mostrar(&mut self.c, &o, &p, &t);
                    self.c.i(format!("call void @pacto_print(ptr {o})"));
                    self.g.soltar(&mut self.c, &o, &TN::Text);
                }
                "0".into()
            }
            "llave.read_line" => {
                let o = self.c.alloca("%vec");
                self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_read_line(ptr {o})"));
                let ot = self.g.ty(dest);
                let res = self.c.alloca(&ot);
                self.c.i(format!("store {ot} zeroinitializer, ptr {res}"));
                self.c.i(format!("store i32 {r}, ptr {res}"));
                let d = self.g.carga(&mut self.c, dest, &res, 1, 0);
                let x = self.c.load("%vec", &o);
                self.c.i(format!("store %vec {x}, ptr {d}"));
                self.c.load(&ot, &res)
            }
            "llave.now_ms" => {
                let r = self.c.t();
                self.c.i(format!("{r} = call i64 @pacto_now_ms()"));
                r
            }
            "llave.restrict" if matches!(&recv_t, TN::Key(k) if k == "Listen") => {
                let (k, p) = (self.op(&ops[0]), self.op(&ops[1]));
                let pa = self.pos_args(pos);
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_restrict_listen(i32 {k}, i64 {p}, {pa})"));
                r
            }
            "llave.listen" | "llave.send" => {
                let (k, x) = (self.op(&ops[0]), self.op(&ops[1]));
                let e = self.c.alloca("%vec");
                self.c.i(format!("store %vec zeroinitializer, ptr {e}"));
                let llama = if n == "llave.send" {
                    let b = self.ptr_op(&ops[2]);
                    format!("@pacto_send(i64 {x}, ptr {b}, ptr {e})")
                } else {
                    format!("@pacto_listen(i32 {k}, i64 {x}, ptr {e})")
                };
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 {llama}"));
                self.resultado_io(dest, &r, None, &e, None)
            }
            "llave.wait" => {
                let ms = self.op(&ops[1]);
                let o = self.c.alloca("%vec");
                self.c.i(format!("call void @pacto_wait(i64 {ms}, ptr {o})"));
                self.c.load("%vec", &o)
            }
            "llave.close" => {
                let con = self.op(&ops[1]);
                self.c.i(format!("call void @pacto_close(i64 {con})"));
                "0".into()
            }
            "llave.restrict" => {
                let fd = self.op(&ops[0]);
                let pr = self.ptr_op(&ops[1]);
                let pa = self.pos_args(pos);
                let r = self.c.t();
                let f = if matches!(&recv_t, TN::Key(k) if k == "Run") { "pacto_restrict_run" } else { "pacto_restrict" };
                self.c.i(format!("{r} = call i32 @{f}(i32 {fd}, ptr {pr}, {pa})"));
                r
            }
            "llave.read_text" | "llave.read_bytes" | "llave.list" => {
                let fd = self.op(&ops[0]);
                let pr = self.ptr_op(&ops[1]);
                let (o, e) = (self.c.alloca("%vec"), self.c.alloca("%vec"));
                self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
                self.c.i(format!("store %vec zeroinitializer, ptr {e}"));
                let f = match n {
                    "llave.list" => "pacto_list",
                    "llave.read_bytes" => "pacto_read_bytes",
                    _ => "pacto_read_text",
                };
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @{f}(i32 {fd}, ptr {pr}, ptr {o}, ptr {e})"));
                self.resultado_io(dest, &r, Some(("%vec", &o)), &e, None)
            }
            "llave.run" | "llave.run_with" => {
                let k = self.op(&ops[0]);
                let (pr, pa) = (self.ptr_op(&ops[1]), self.ptr_op(&ops[2]));
                let pe = if n == "llave.run_with" { self.ptr_op(&ops[3]) } else { "null".into() };
                let (o, e, cod) = (self.c.alloca("%vec"), self.c.alloca("%vec"), self.c.alloca("i8"));
                self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
                self.c.i(format!("store %vec zeroinitializer, ptr {e}"));
                self.c.i(format!("store i8 0, ptr {cod}"));
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_run(i32 {k}, ptr {pr}, ptr {pa}, ptr {pe}, ptr {o}, ptr {e}, ptr {cod})"));
                self.resultado_io(dest, &r, Some(("%vec", &o)), &e, Some(&cod))
            }
            "llave.ruta_c" => {
                let fd = self.op(&ops[0]);
                let pr = self.ptr_op(&ops[1]);
                let (o, e) = (self.c.alloca("%vec"), self.c.alloca("%vec"));
                self.c.i(format!("store %vec zeroinitializer, ptr {o}"));
                self.c.i(format!("store %vec zeroinitializer, ptr {e}"));
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_ruta_c(i32 {fd}, ptr {pr}, ptr {o}, ptr {e})"));
                self.resultado_io(dest, &r, Some(("%vec", &o)), &e, None)
            }
            // Un texto y una lista de bytes son lo mismo en memoria: puntero, largo y capacidad.
            "llave.write_text" | "llave.write_bytes" => {
                let fd = self.op(&ops[0]);
                let (pr, pc) = (self.ptr_op(&ops[1]), self.ptr_op(&ops[2]));
                let e = self.c.alloca("%vec");
                self.c.i(format!("store %vec zeroinitializer, ptr {e}"));
                let r = self.c.t();
                self.c.i(format!("{r} = call i32 @pacto_write_text(i32 {fd}, ptr {pr}, ptr {pc}, ptr {e})"));
                self.resultado_io(dest, &r, None, &e, None)
            }
            _ => panic!("operación desconocida {n}"),
        }
    }

    /// `i1`: ¿es `i` (entero del tipo `it`) un índice de la lista en `p`?
    /// El largo de la lista en `l` (cuya dirección es `p`): el leído al entrar si es una lista prestada con `ref`.
    pub fn largo_lista(&mut self, l: &Lugar, p: &str) -> String {
        match self.cabeceras.get(&l.local) {
            Some((_, n)) if l.proy.is_empty() => n.clone(),
            _ => {
                let lp = self.c.gep("%vec", p, "i32 0, i32 1");
                self.c.load("i64", &lp)
            }
        }
    }

    /// Un entero como `i64`, y si no tiene signo.
    pub fn op_i64(&mut self, o: &Op) -> (String, bool) {
        let it = self.g.entero(&self.tipo_op(o)).expect("entero");
        let v = self.op(o);
        (Gen::a_i64(&mut self.c, &v, it), !it.con_signo)
    }

    /// Corre a `a` los elementos de `i` a `hasta`, que empiezan en `de`. `s`: lo que ocupa cada uno.
    fn corre(&mut self, a: &str, de: &str, hasta: &str, i: &str, s: u64) {
        let n = self.c.op("sub", "i64", hasta, i);
        let n = self.c.op("mul", "i64", &n, &s.to_string());
        self.c.i(format!("call void @llvm.memmove.p0.p0.i64(ptr {a}, ptr {de}, i64 {n}, i1 false)"));
    }

    /// El número escrito en el texto `pr`, en una opción de tipo `dest`: un `F64`, o el entero que se diga.
    fn lee_numero(&mut self, pr: &str, dest: &TN, entero: Option<IntT>) -> String {
        let (t, cero) = if entero.is_some() { ("i64", "0") } else { ("double", "0.0") };
        let v = self.c.alloca(t);
        self.c.i(format!("store {t} {cero}, ptr {v}"));
        let r = self.c.t();
        self.c.i(match entero {
            Some(e) => format!("{r} = call i32 @pacto_texto_entero(ptr {pr}, ptr {v}, i32 {}, i32 {})", e.bits, e.con_signo as u8),
            None => format!("{r} = call i32 @pacto_texto_parse_float(ptr {pr}, ptr {v})"),
        });
        let ot = self.g.ty(dest);
        let o = self.c.alloca(&ot);
        self.c.i(format!("store {ot} zeroinitializer, ptr {o}"));
        self.c.i(format!("store i32 {r}, ptr {o}"));
        let d = self.g.carga(&mut self.c, dest, &o, 1, 0);
        let mut x = self.c.load(t, &v);
        let mut suyo = t.to_string();
        if let Some(e) = entero.filter(|e| e.bits < 64) {
            suyo = format!("i{}", e.bits);
            let corto = self.c.t();
            self.c.i(format!("{corto} = trunc i64 {x} to {suyo}"));
            x = corto;
        }
        self.c.i(format!("store {suyo} {x}, ptr {d}"));
        self.c.load(&ot, &o)
    }

    /// Si el índice `i` está entre 0 y `hay`.
    pub fn en_rango(&mut self, hay: &str, i: &str, it: IntT) -> String {
        let i64v = Gen::a_i64(&mut self.c, i, it);
        let menor = self.c.op("icmp ult", "i64", &i64v, hay);
        if it.con_signo {
            let neg = self.c.op("icmp slt", &format!("i{}", it.bits), i, "0");
            let noneg = self.c.op("xor", "i1", &neg, "true");
            self.c.op("and", "i1", &noneg, &menor)
        } else if it.bits > 64 {
            panic!("índice de 128 bits")
        } else {
            menor
        }
    }
}
