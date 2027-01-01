//! Quita las copias que nadie nota, las de pasar de un texto a sus bytes y al revés y las de sacar un trozo de una lista, y
//! la memoria de las listas escritas que no cambian de tamaño. Lo que hace el programa no cambia.
//!
//! - `t.bytes()` que solo se mira, mientras `t` no cambia: los bytes de `t`, sin copiarlos (`Valor::Vista`).
//! - `l[a..b]` que solo se mira, mientras `l` no cambia: lo mismo (`m.trozo_visto`).
//! - `t.bytes()` y `l.utf8()` cuando `t` o `l` ya no se usan más: su memoria, sin copiarla (`m.bytes_suyos` y
//!   `m.utf8_suyos`, que copian si no es suya: un literal o un trozo de otro texto).
//! - `[1, 2, 3]`, `["a", "b"]` y `[Nota { … }, Nota { … }]` que solo se miran: una tabla del programa, sin reservar memoria
//!   (`Valor::ListaFija`).
//! - `[x, y]`, no muy grande, a la que nadie mete ni quita nada ni la entrega: en la pila (`Valor::ListaPila`).
//!
//! Ante la duda, se copia o se reserva. Se hace igual en `propio/aprovecha.pacto`.

use crate::*;

/// Lo que hace un paso con una variable que nombra.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trato {
    /// La suelta al cerrar su bloque, si aún es suya.
    Suelta,
    /// La mira, y al acabar el paso no queda nada que apunte a ella.
    Mira,
    /// Lo que deja apunta a ella.
    Presta,
    /// La cambia o la entrega, entera o en parte.
    Cambia,
    /// Le da otro valor, entera.
    Nueva,
}

/// Un paso: su bloque y su sitio en él. La salida del bloque es el que va detrás del último.
type Punto = (BloqueId, usize);

struct Uso<'a> {
    en: Punto,
    trato: Trato,
    /// Con qué parte de ella lo hace.
    parte: &'a [Proy],
}

/// ¿Son partes de una variable que no se tocan? Se separan en un campo antes de pasar por ningún índice.
fn aparte(a: &[Proy], b: &[Proy]) -> bool {
    for x in a.iter().zip(b) {
        match x {
            (Proy::Campo(i), Proy::Campo(j)) if i != j => return true,
            (Proy::Campo(_), Proy::Campo(_)) => {}
            _ => return false,
        }
    }
    false
}

/// Los pasos a los que se llega desde otro.
struct Llega {
    desde: Punto,
    /// Los bloques a los que se llega por el principio.
    entra: Vec<bool>,
    /// Donde se deja de seguir.
    para: Vec<Punto>,
}

impl Llega {
    fn nuevo(f: &FuncionMir, desde: Punto, para: Vec<Punto>) -> Llega {
        let mut da = Llega { desde, entra: vec![false; f.bloques.len()], para };
        let mut faltan = if da.pasa(desde.0, desde.1 + 1, usize::MAX) { salidas(&f.bloques[desde.0].fin) } else { vec![] };
        while let Some(b) = faltan.pop() {
            if !std::mem::replace(&mut da.entra[b], true) && da.pasa(b, 0, usize::MAX) {
                faltan.extend(salidas(&f.bloques[b].fin));
            }
        }
        da
    }

    /// Si del paso `de` de un bloque se llega al `a` sin parar antes.
    fn pasa(&self, b: BloqueId, de: usize, a: usize) -> bool {
        !self.para.iter().any(|p| p.0 == b && p.1 >= de && p.1 < a)
    }

    fn a(&self, p: Punto) -> bool {
        (p.0 == self.desde.0 && p.1 > self.desde.1 && self.pasa(p.0, self.desde.1 + 1, p.1)) || (self.entra[p.0] && self.pasa(p.0, 0, p.1))
    }
}

fn salidas(f: &Fin) -> Vec<BloqueId> {
    match f {
        Fin::Salta(a) => vec![*a],
        Fin::Si(_, a, b) => vec![*a, *b],
        Fin::Segun(_, casos, otro) => casos.iter().map(|c| c.1).chain([*otro]).collect(),
        Fin::Devuelve(_) | Fin::Inalcanzable => vec![],
    }
}

/// Apunta lo que se hace con cada variable en una función.
struct Apunta<'a> {
    prog: &'a TPrograma,
    f: &'a FuncionMir,
    en: Punto,
    usos: Vec<(LocalId, Uso<'a>)>,
}

impl<'a> Apunta<'a> {
    fn lugar(&mut self, l: &'a Lugar, trato: Trato) {
        self.usos.push((l.local, Uso { en: self.en, trato, parte: &l.proy }));
        for p in &l.proy {
            if let Proy::Indice(i) = p {
                self.mira(i);
            }
        }
    }

    fn mira(&mut self, o: &'a Op) {
        if let Op::Lugar(l) = o {
            self.lugar(l, Trato::Mira);
        }
    }

    /// Un valor que pasa a otro sitio: si no se copia solo, se entrega.
    fn lee(&mut self, o: &'a Op) {
        if let Op::Lugar(l) = o {
            self.lugar(l, if self.prog.es_copia(&self.f.tipo(self.prog, l)) { Trato::Mira } else { Trato::Cambia });
        }
    }

    fn args(&mut self, args: &'a [ArgM], prestado: Trato) {
        for a in args {
            match a {
                ArgM::Valor(o) => self.lee(o),
                ArgM::Ref(l) => self.lugar(l, prestado),
                ArgM::Mut(l) => self.lugar(l, Trato::Cambia),
            }
        }
    }

    fn valor(&mut self, v: &'a Valor) {
        match v {
            Valor::Usa(o) | Valor::Relleno(o) => self.lee(o),
            Valor::Lista(_, v) | Valor::ListaPila(_, v) | Valor::Registro(_, v) | Valor::Variante(_, _, v) => v.iter().for_each(|o| self.lee(o)),
            Valor::Arit(_, a, b, _) | Valor::AritF(_, a, b, _) | Valor::Cmp(_, a, b, _) | Valor::Concat(a, b) => {
                self.mira(a);
                self.mira(b);
            }
            Valor::No(o) | Valor::NegF(o, _) | Valor::Conv(o, ..) | Valor::Recorta(o, ..) | Valor::AFlot(o, _) | Valor::AEntero(o) | Valor::Mostrar(o) => self.mira(o),
            Valor::Texto(_) | Valor::Fija(_) | Valor::ListaFija(..) => {}
            Valor::Llama(n, a) => {
                let presta = self.prog.funciones.iter().any(|t| t.nombre == *n && t.ret_prestado);
                self.args(a, if presta { Trato::Presta } else { Trato::Mira });
            }
            Valor::Externa(_, a, _) => self.args(a, Trato::Presta),
            Valor::Par(_, a) => self.args(a, Trato::Mira),
            Valor::Intr(n, a, _) => {
                let primero = match n.as_str() {
                    "m.push" | "m.pop" | "m.take" | "m.insert" | "m.remove" | "m.empuja" | "m.vierte" | "m.swap" | "m.ajusta" => Trato::Cambia,
                    "m.trim" | "m.lines" | "m.split" | "m.trozo_visto" => Trato::Presta,
                    _ => Trato::Mira,
                };
                for (k, o) in a.iter().enumerate() {
                    match o {
                        Op::Lugar(l) if k == 0 => self.lugar(l, primero),
                        Op::Lugar(l) if matches!(n.as_str(), "m.vierte" | "m.swap") => self.lugar(l, Trato::Cambia),
                        _ if matches!(n.as_str(), "m.push" | "m.insert") => self.lee(o),
                        _ => self.mira(o),
                    }
                }
            }
            Valor::Copia(l) | Valor::Etiqueta(l) => self.lugar(l, Trato::Mira),
            Valor::Direccion(l) | Valor::Vista(l) => self.lugar(l, Trato::Presta),
        }
    }

    fn check(&mut self, c: &'a Check) {
        match c {
            Check::Desborde { a, b, .. } => {
                self.mira(a);
                self.mira(b);
            }
            Check::Indice { lista, i, .. } => {
                self.lugar(lista, Trato::Mira);
                self.mira(i);
            }
            Check::Trozo { lista, a, b, .. } => {
                self.lugar(lista, Trato::Mira);
                self.mira(a);
                self.mira(b);
            }
            Check::Ensures { cond, resultado, .. } => {
                self.mira(cond);
                self.mira(resultado);
            }
            Check::DivCero { b: o, .. } | Check::Paso { b: o, .. } | Check::Desplaza { b: o, .. } | Check::Rango { v: o, .. } | Check::Refinado { v: o, .. } | Check::Requires { cond: o, .. }
            | Check::AEntero { v: o, .. } => self.mira(o),
            Check::Recursion { .. } => {}
        }
    }

    fn paso(&mut self, ins: &'a Instr) {
        match ins {
            Instr::Asigna(l, v) => {
                self.valor(v);
                self.lugar(l, if l.proy.is_empty() { Trato::Nueva } else { Trato::Cambia });
            }
            Instr::Bandera(..) => {}
            Instr::LiberaSi(l) | Instr::VaciaSi(l) => self.usos.push((*l, Uso { en: self.en, trato: Trato::Suelta, parte: &[] })),
            Instr::Libera(l) => self.lugar(l, Trato::Cambia),
            Instr::Check(c) => self.check(c),
        }
    }
}

fn usos<'a>(prog: &'a TPrograma, f: &'a FuncionMir) -> Vec<Vec<Uso<'a>>> {
    let mut a = Apunta { prog, f, en: (0, 0), usos: vec![] };
    for (b, bloque) in f.bloques.iter().enumerate() {
        for (i, ins) in bloque.instr.iter().enumerate() {
            a.en = (b, i);
            a.paso(ins);
        }
        a.en = (b, bloque.instr.len());
        if let Fin::Si(o, ..) | Fin::Segun(o, ..) | Fin::Devuelve(o) = &bloque.fin {
            a.lee(o);
        }
    }
    let mut da: Vec<Vec<Uso>> = f.locales.iter().map(|_| vec![]).collect();
    a.usos.into_iter().for_each(|(x, u)| da[x].push(u));
    da
}

/// Una variable a la que apunta otra, y a qué parte. `None`: a ella no, a lo que ella apuntara, que se lo ha pasado.
type Enlace = (LocalId, Option<Vec<Proy>>);

/// De cada variable, a cuáles puede apuntar por lo que se le ha dado.
fn enlaces(prog: &TPrograma, f: &FuncionMir) -> Vec<Vec<Enlace>> {
    let mut da: Vec<Vec<Enlace>> = f.locales.iter().map(|_| vec![]).collect();
    for ins in f.bloques.iter().flat_map(|b| &b.instr) {
        let Instr::Asigna(l, v) = ins else { continue };
        let mut reciben = vec![l.local];
        match v {
            Valor::Intr(_, a, _) => reciben.extend(a.first().and_then(|o| if let Op::Lugar(l) = o { Some(l.local) } else { None })),
            Valor::Llama(_, a) | Valor::Externa(_, a, _) => reciben.extend(a.iter().filter_map(|a| if let ArgM::Mut(l) = a { Some(l.local) } else { None })),
            _ => {}
        }
        let mut a = Apunta { prog, f, en: (0, 0), usos: vec![] };
        a.valor(v);
        for x in reciben {
            for (y, u) in a.usos.iter().filter(|(y, _)| *y != x) {
                match u.trato {
                    Trato::Presta => da[x].push((*y, Some(u.parte.to_vec()))),
                    Trato::Cambia => da[x].push((*y, None)),
                    _ => {}
                }
            }
        }
    }
    da
}

/// A qué variables puede apuntar lo que hay en `x`, y a qué parte de cada una.
fn a_que_apunta(enlaces: &[Vec<Enlace>], x: LocalId) -> Vec<(LocalId, &[Proy])> {
    let mut da = vec![];
    let mut van = vec![false; enlaces.len()];
    van[x] = true;
    let mut faltan = vec![x];
    while let Some(x) = faltan.pop() {
        for (y, parte) in &enlaces[x] {
            da.extend(parte.as_ref().map(|p| (*y, &p[..])));
            if !std::mem::replace(&mut van[*y], true) {
                faltan.push(*y);
            }
        }
    }
    da
}

/// Las variables por las que pasa lo que deja `t` si nadie lo cambia ni lo entrega, salvo lo que diga `vale`; vacío si no es así.
fn solo_miran(f: &FuncionMir, usos: &[Vec<Uso>], t: LocalId, vale: &dyn Fn(LocalId, &Uso) -> bool) -> Vec<LocalId> {
    let mut suyas = vec![t];
    let mut k = 0;
    while k < suyas.len() {
        let s = suyas[k];
        if s < f.n_params || f.locales[s].clase != ClaseMir::Valor || usos[s].iter().filter(|u| u.trato == Trato::Nueva).count() != 1 {
            return vec![];
        }
        for u in usos[s].iter().filter(|u| u.trato == Trato::Cambia && !vale(s, u)) {
            // Pasar entera a otra variable no es entregarla.
            match f.bloques[u.en.0].instr.get(u.en.1) {
                Some(Instr::Asigna(x, Valor::Usa(Op::Lugar(l)))) if x.proy.is_empty() && l.proy.is_empty() && l.local == s && f.locales[x.local].ty == f.locales[t].ty => {
                    suyas.push(x.local);
                }
                _ => return vec![],
            }
        }
        k += 1;
    }
    suyas
}

/// Si lo que deja el paso `p` en `t` puede ser lo que hay en `l`, sin copiarlo, las variables por las que pasa. `l` puede ser una
/// vista: entonces tampoco puede cambiar lo que mira.
fn se_presta(f: &FuncionMir, usos: &[Vec<Uso>], enlaces: &[Vec<Enlace>], p: Punto, t: LocalId, l: &Lugar) -> Vec<LocalId> {
    let suyas = solo_miran(f, usos, t, &|_, _| false);
    let miran = || suyas.iter().flat_map(|s| &usos[*s]).filter(|u| u.trato != Trato::Nueva);
    // Lo que apunta a ellas no pasa de donde se sueltan.
    let hay_mas = miran().any(|u| u.trato == Trato::Presta);
    let desde = Llega::nuevo(f, p, vec![p]);
    let sigue = |de: LocalId, parte: &[Proy]| {
        usos[de].iter().filter(|w| !matches!(w.trato, Trato::Mira | Trato::Presta) && !aparte(w.parte, parte) && desde.a(w.en)).all(|w| {
            let luego = Llega::nuevo(f, w.en, vec![p]);
            !miran().any(|u| (u.trato != Trato::Suelta || (hay_mas && w.trato != Trato::Suelta)) && (u.en == w.en || luego.a(u.en)))
        })
    };
    let bien = !suyas.is_empty() && sigue(l.local, &l.proy) && a_que_apunta(enlaces, l.local).into_iter().all(|(y, parte)| sigue(y, parte));
    if bien { suyas } else { vec![] }
}

/// Si tras el paso `p` nadie usa más la variable `de`, que es dueña de lo suyo.
fn ya_no_se_usa(f: &FuncionMir, usos: &[Vec<Uso>], p: Punto, de: LocalId) -> bool {
    if f.locales[de].clase != ClaseMir::Valor || usos[de].iter().any(|u| u.trato == Trato::Presta) {
        return false;
    }
    let luego = Llega::nuevo(f, p, usos[de].iter().filter(|u| u.trato == Trato::Nueva).map(|u| u.en).collect());
    !usos[de].iter().any(|u| matches!(u.trato, Trato::Mira | Trato::Cambia) && luego.a(u.en))
}

/// Los pasos que llaman a ese método de un lugar, y la variable donde lo dejan.
fn llaman<'f>(f: &'f FuncionMir, metodos: &[&str]) -> Vec<(Punto, LocalId, &'f Lugar)> {
    let mut da = vec![];
    for (b, bloque) in f.bloques.iter().enumerate() {
        for (i, ins) in bloque.instr.iter().enumerate() {
            if let Instr::Asigna(t, Valor::Intr(n, a, _)) = ins
                && metodos.contains(&n.as_str())
                && let Op::Lugar(l) = &a[0]
            {
                da.push(((b, i), t.local, l));
            }
        }
    }
    da
}

/// Lo que valen unos operandos del paso `p`, si es siempre lo mismo.
fn fijos(f: &FuncionMir, usos: &[Vec<Uso>], p: Punto, v: &[Op], partes: &mut Vec<LocalId>) -> Option<Vec<Fijo>> {
    v.iter().map(|o| fijo(f, usos, p, o, partes)).collect()
}

/// Lo que vale un operando del paso `p`, si es siempre lo mismo. Un texto, un registro, un caso o una lista están en una variable,
/// que se apunta en `partes`: solo se le da valor una vez y solo se usa en ese paso. Un parámetro no, que ya trae el suyo.
fn fijo(f: &FuncionMir, usos: &[Vec<Uso>], p: Punto, o: &Op, partes: &mut Vec<LocalId>) -> Option<Fijo> {
    match o {
        Op::Const(Const::Int(v, _)) => Some(Fijo::Int(*v)),
        Op::Const(Const::Float(x, _)) => Some(Fijo::Float(*x)),
        Op::Const(Const::Bool(b)) => Some(Fijo::Bool(*b)),
        Op::Lugar(l) if l.proy.is_empty() && l.local >= f.n_params && f.locales[l.local].clase == ClaseMir::Valor => {
            let mut suyos = usos[l.local].iter().filter(|u| u.trato != Trato::Suelta && u.en != p);
            let (Some(u), None) = (suyos.next(), suyos.next()) else { return None };
            let Some(Instr::Asigna(x, v)) = f.bloques[u.en.0].instr.get(u.en.1) else { return None };
            if u.trato != Trato::Nueva || x.local != l.local {
                return None;
            }
            partes.push(l.local);
            match v {
                Valor::Texto(s) => Some(Fijo::Texto(s.clone())),
                Valor::Registro(_, v) => fijos(f, usos, u.en, v, partes).map(Fijo::Registro),
                Valor::Variante(_, k, v) => fijos(f, usos, u.en, v, partes).map(|v| Fijo::Caso(*k, v)),
                Valor::Lista(_, v) => fijos(f, usos, u.en, v, partes).map(Fijo::Lista),
                Valor::Usa(o) => fijo(f, usos, u.en, o, partes),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Las variables que solo llevan listas de los pasos `listas`: nadie las cambia ni las entrega, salvo enteras a otra de ellas.
fn llevan_fijas(prog: &TPrograma, f: &FuncionMir, usos: &[Vec<Uso>], listas: &[Punto]) -> Vec<bool> {
    let mut son: Vec<bool> = f.locales.iter().enumerate().map(|(s, l)| s >= f.n_params && l.clase == ClaseMir::Valor && matches!(prog.base(&l.ty), TN::List(_))).collect();
    loop {
        let pasa = |p: Punto| match f.bloques[p.0].instr.get(p.1) {
            Some(Instr::Asigna(x, Valor::Usa(Op::Lugar(l)))) => x.proy.is_empty() && l.proy.is_empty() && son[x.local] && son[l.local],
            _ => false,
        };
        let vale = |u: &Uso| match u.trato {
            Trato::Nueva => listas.contains(&u.en) || pasa(u.en),
            Trato::Cambia => pasa(u.en),
            Trato::Suelta | Trato::Mira | Trato::Presta => true,
        };
        let fuera: Vec<LocalId> = (0..son.len()).filter(|s| son[*s] && !usos[*s].iter().all(vale)).collect();
        if fuera.is_empty() {
            return son;
        }
        fuera.into_iter().for_each(|s| son[s] = false);
    }
}

/// Pone en el programa las listas escritas que solo se miran, y apunta en `ajenas` las variables que las llevan. Da las de sus
/// partes, que ya no hacen falta.
fn listas_fijas(prog: &TPrograma, f: &mut FuncionMir, ajenas: &mut [bool]) -> Vec<LocalId> {
    let mut sobran = vec![];
    let hay = |ins: &Instr| matches!(ins, Instr::Asigna(_, Valor::Lista(_, v)) if !v.is_empty());
    if !f.bloques.iter().any(|b| b.instr.iter().any(hay)) {
        return sobran;
    }
    let u = usos(prog, f);
    let mut listas = vec![];
    for (b, bloque) in f.bloques.iter().enumerate() {
        for (i, ins) in bloque.instr.iter().enumerate() {
            let Instr::Asigna(t, Valor::Lista(el, v)) = ins else { continue };
            let mut partes = vec![];
            if let Some(son) = fijos(f, &u, (b, i), v, &mut partes) {
                listas.push(((b, i), t.local, Valor::ListaFija(el.clone(), son), partes));
            }
        }
    }
    let son = llevan_fijas(prog, f, &u, &listas.iter().map(|l| l.0).collect::<Vec<_>>());
    for ((b, i), t, nueva, partes) in listas {
        if let Instr::Asigna(_, v) = &mut f.bloques[b].instr[i]
            && son[t]
        {
            *v = nueva;
            sobran.extend(partes);
        }
    }
    son.into_iter().enumerate().filter(|s| s.1).for_each(|s| ajenas[s.0] = true);
    sobran
}

/// Los bytes que pueden ocupar en la pila las listas escritas de una función. Cada llamada anidada tiene las suyas, y
/// la pila es para 10.000 (en WASM, 8 MB para 2.000).
const EN_LA_PILA: u64 = 512;

/// Deja en la pila las listas escritas a las que nadie mete ni quita nada ni las entrega, las primeras que quepan. Sus elementos
/// pueden cambiar.
fn listas_en_la_pila(prog: &TPrograma, f: &mut FuncionMir) {
    let mut listas: Vec<(Punto, LocalId, u64)> = vec![];
    for (b, bloque) in f.bloques.iter().enumerate() {
        for (i, ins) in bloque.instr.iter().enumerate() {
            if let Instr::Asigna(t, Valor::Lista(_, v)) = ins
                && t.proy.is_empty()
                && !v.is_empty()
                && matches!(prog.base(&f.locales[t.local].ty), TN::List(_))
            {
                listas.push(((b, i), t.local, v.len() as u64));
            }
        }
    }
    if listas.is_empty() {
        return;
    }
    let u = usos(prog, f);
    // De una variable de una lista en la pila, si sus elementos llevan algo que liberar.
    let mut suyas: Vec<Option<bool>> = vec![None; f.locales.len()];
    let mut van = vec![];
    let mut queda = EN_LA_PILA;
    for (p, t, cuantos) in listas {
        // `l += [a, b]` se lleva sus elementos y la deja vacía.
        let vale = |s: LocalId, u: &Uso| {
            matches!(u.parte.first(), Some(Proy::Indice(_)))
                || matches!(f.bloques[u.en.0].instr.get(u.en.1), Some(Instr::Asigna(_, Valor::Intr(n, a, _)))
                    if n == "m.vierte" && matches!(&a[0], Op::Lugar(l) if l.local != s))
        };
        let son = solo_miran(f, &u, t, &vale);
        if let (false, TN::List(el)) = (son.is_empty(), prog.base(&f.locales[t].ty)) {
            let ocupa = prog.tam(&el).0 * cuantos;
            if ocupa > queda {
                continue;
            }
            queda -= ocupa;
            son.into_iter().for_each(|s| suyas[s] = Some(necesita_liberar(prog, &el)));
            van.push(p);
        }
    }
    for (b, i) in van {
        if let Instr::Asigna(_, v) = &mut f.bloques[b].instr[i]
            && let Valor::Lista(el, x) = v
        {
            *v = Valor::ListaPila(el.clone(), std::mem::take(x));
        }
    }
    for b in &mut f.bloques {
        b.instr.retain_mut(|ins| match ins {
            Instr::Bandera(x, _) => suyas[*x] != Some(false),
            Instr::LiberaSi(x) => {
                let s = suyas[*x];
                if s == Some(true) {
                    *ins = Instr::VaciaSi(*x);
                }
                s != Some(false)
            }
            _ => true,
        });
    }
}

/// Quita las copias y las reservas de una función.
fn funcion(prog: &TPrograma, f: &mut FuncionMir) {
    let mut ajenas = vec![false; f.locales.len()];
    // De una en una y de atrás adelante: si de una lista ya se presta un trozo, eso cuenta al mirar si ella se presta.
    let todos: Vec<_> = llaman(f, &["m.bytes", "m.trozo"]).into_iter().map(|(p, t, l)| (p, t, l.clone())).collect();
    let enlaces = if todos.is_empty() { vec![] } else { enlaces(prog, f) };
    for ((b, i), t, l) in todos.into_iter().rev() {
        // De lo que no tiene nombre no se sabe si es un trozo de otra cosa, que sí puede cambiar; lo prestado sí lo es.
        if !f.locales[l.local].escrita || ajenas[l.local] {
            continue;
        }
        let suyas = se_presta(f, &usos(prog, f), &enlaces, (b, i), t, &l);
        if suyas.is_empty() {
            continue;
        }
        suyas.iter().for_each(|s| ajenas[*s] = true);
        if let Instr::Asigna(_, v) = &mut f.bloques[b].instr[i] {
            match v {
                Valor::Intr(n, ..) if n == "m.trozo" => *n = "m.trozo_visto".into(),
                _ => *v = Valor::Vista(l),
            }
        }
    }
    let mut sobra = vec![false; f.locales.len()];
    listas_fijas(prog, f, &mut ajenas).into_iter().for_each(|s| sobra[s] = true);
    // Lo que no es suyo no se suelta, y lo que ya está en una tabla no hace falta.
    for b in &mut f.bloques {
        b.instr.retain(|ins| match ins {
            Instr::Bandera(x, _) | Instr::LiberaSi(x) => !ajenas[*x] && !sobra[*x],
            Instr::Asigna(l, _) => !sobra[l.local],
            _ => true,
        });
    }
    listas_en_la_pila(prog, f);
    if llaman(f, &["m.bytes", "m.utf8"]).is_empty() {
        return;
    }
    let u = usos(prog, f);
    let suyos: Vec<Punto> = llaman(f, &["m.bytes", "m.utf8"]).into_iter().filter(|(p, _, l)| ya_no_se_usa(f, &u, *p, l.local)).map(|x| x.0).collect();
    for (b, i) in suyos {
        if let Instr::Asigna(_, Valor::Intr(n, ..)) = &mut f.bloques[b].instr[i] {
            *n += "_suyos";
        }
    }
}

/// Quita de un programa las copias que nadie nota y la memoria de las listas que no cambian de tamaño.
pub fn aprovechar(m: &mut Mir) {
    for f in &mut m.funciones {
        funcion(&m.prog, f);
    }
}
