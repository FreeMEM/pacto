//! Quita las comprobaciones que nunca fallan. Un análisis hacia delante sobre los bloques de cada función sigue el
//! intervalo de cada local entero y hechos `a < b` / `a <= b` entre locales y largos de listas (de comparaciones,
//! `len()`, copias y sumas); una comprobación que eso demuestra se borra. Solo lo usa `pacto build`: el intérprete
//! sigue con la MIR entera.
//!
//! La regla de oro: ante la duda, la comprobación se queda. Un dato que no se sabe vale todo su tipo, los enteros
//! de 128 bits no se siguen, y si el análisis no converge la función se deja como estaba.

use crate::*;
use pacto_comprobar::tipado::{TExpr, TK};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Lo que quitó `demostrar` y lo que queda.
#[derive(Clone, Debug, Default)]
pub struct Informe {
    pub quitadas: usize,
    pub quedan: Vec<Quedan>,
}

/// Una comprobación que se queda: en qué función, de qué tipo y dónde.
#[derive(Clone, Debug)]
pub struct Quedan {
    pub funcion: String,
    /// `desbordamiento`, `division_por_cero`, `indice`, `rango`, `refinado`, `requires`, `ensures` o `recursion`.
    pub tipo: &'static str,
    pub pos: Pos,
}

type Iv = (i128, i128);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Termino {
    Local(LocalId),
    /// El largo de la lista que guarda un local.
    Largo(LocalId),
}

/// Un operando de un cálculo guardado: un término o una constante.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Operando {
    T(Termino),
    K(i128),
}

impl Operando {
    fn es(&self, t: Termino) -> bool {
        *self == Operando::T(t)
    }
}

/// `a < b` si es estricto; si no, `a <= b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Hecho {
    a: Termino,
    b: Termino,
    estricto: bool,
}

impl Hecho {
    fn nombra(&self, t: Termino) -> bool {
        self.a == t || self.b == t
    }
}

/// Lo que se sabe cuando una condición vale lo que sea (verdad o falso).
#[derive(Clone, Debug, Default, PartialEq)]
struct Lado {
    hechos: HashSet<Hecho>,
    cotas: BTreeMap<LocalId, Iv>,
}

/// `None`: la condición no puede valer eso (todo se cumple).
type Conj = Option<Lado>;

/// Lo que se sabe en un punto de la función.
#[derive(Clone, Debug, Default, PartialEq)]
struct Estado {
    /// Intervalo de cada local entero que se sabe acotado (si no está, vale todo su tipo).
    inter: HashMap<LocalId, Iv>,
    hechos: HashSet<Hecho>,
    /// Lo que se sabe si el local booleano vale verdad y si vale falso.
    conds: HashMap<LocalId, (Conj, Conj)>,
    /// Locales que guardan `a op b`: otro cálculo igual vale lo mismo.
    defs: HashMap<LocalId, (&'static str, Operando, Operando)>,
    /// El punto no se alcanza.
    muerto: bool,
}

/// Mete un hecho: el estricto sustituye al que no lo es.
fn mete(hs: &mut HashSet<Hecho>, h: Hecho) {
    let gemelo = Hecho { estricto: !h.estricto, ..h };
    if h.estricto {
        hs.remove(&gemelo);
    } else if hs.contains(&gemelo) {
        return;
    }
    hs.insert(h);
}

/// Todos los hechos que se deducen encadenando los de `hs`.
fn cierre(hs: &HashSet<Hecho>) -> HashSet<Hecho> {
    let mut sale: HashMap<Termino, Vec<Hecho>> = HashMap::new();
    for h in hs {
        sale.entry(h.a).or_default().push(*h);
    }
    let mut r = HashSet::new();
    for &t in sale.keys() {
        let mut vistos: HashMap<Termino, bool> = HashMap::new();
        let mut pila = vec![(t, false)];
        while let Some((u, estricto)) = pila.pop() {
            for h in sale.get(&u).map(|v| v.as_slice()).unwrap_or(&[]) {
                let e = estricto || h.estricto;
                match vistos.get(&h.b) {
                    Some(&ya) if ya || !e => {}
                    _ => {
                        vistos.insert(h.b, e);
                        pila.push((h.b, e));
                    }
                }
            }
        }
        for (b, estricto) in vistos {
            if b != t {
                mete(&mut r, Hecho { a: t, b, estricto });
            }
        }
    }
    r
}

/// Los hechos que valen en los dos conjuntos, también los que se deducen encadenando (si uno es estricto y el
/// otro no, queda el no estricto).
fn comunes(a: &HashSet<Hecho>, b: &HashSet<Hecho>) -> HashSet<Hecho> {
    let (a, b) = (&cierre(a), &cierre(b));
    let mut r = HashSet::new();
    for h in a {
        let gemelo = Hecho { estricto: !h.estricto, ..*h };
        if b.contains(h) {
            mete(&mut r, *h);
        } else if b.contains(&gemelo) {
            mete(&mut r, Hecho { estricto: false, ..*h });
        }
    }
    r
}

/// Lo que se sabe en los dos lados (la envolvente de las cotas).
fn comun_lado(a: &Conj, b: &Conj) -> Conj {
    match (a, b) {
        (None, x) | (x, None) => x.clone(),
        (Some(a), Some(b)) => Some(Lado {
            hechos: comunes(&a.hechos, &b.hechos),
            cotas: a.cotas.iter().filter_map(|(x, ia)| b.cotas.get(x).map(|ib| (*x, (ia.0.min(ib.0), ia.1.max(ib.1))))).collect(),
        }),
    }
}

/// Las veces que puede cambiar la entrada de un bloque antes de ensanchar sus intervalos.
const ANTES_DE_ENSANCHAR: usize = 3;
/// Tope de vueltas del punto fijo: si se pasa, la función se deja entera.
const MAX_VUELTAS: usize = 100_000;

/// Quita de cada función los `Check` demostrados y dice cuántos quitó y cuáles quedan.
pub fn demostrar(m: &mut Mir) -> Informe {
    let mut inf = Informe::default();
    for i in 0..m.funciones.len() {
        let quitar = {
            let a = Analisis { prog: &m.prog, f: &m.funciones[i] };
            a.punto_fijo().map(|entradas| a.demostradas(&entradas))
        };
        let f = &mut m.funciones[i];
        for (b, bloque) in f.bloques.iter_mut().enumerate() {
            let mut k = 0;
            bloque.instr.retain(|ins| {
                let quita = quitar.as_ref().is_some_and(|q| q.contains(&(b, k)));
                k += 1;
                if quita {
                    inf.quitadas += 1;
                } else if let Instr::Check(c) = ins {
                    inf.quedan.push(Quedan { funcion: f.nombre.clone(), tipo: tipo_check(c), pos: pos_check(c, f.pos) });
                }
                !quita
            });
        }
    }
    inf
}

fn tipo_check(c: &Check) -> &'static str {
    match c {
        Check::Desborde { .. } => "desbordamiento",
        Check::DivCero { .. } => "division_por_cero",
        Check::Desplaza { .. } => "desplazamiento",
        Check::Indice { .. } | Check::Trozo { .. } => "indice",
        Check::Rango { .. } => "rango",
        Check::Refinado { .. } => "refinado",
        Check::Requires { .. } => "requires",
        Check::Ensures { .. } => "ensures",
        Check::Recursion { .. } => "recursion",
        Check::AEntero { .. } => "desbordamiento",
    }
}

fn pos_check(c: &Check, defecto: Pos) -> Pos {
    match c {
        Check::Desborde { pos, .. }
        | Check::DivCero { pos, .. }
        | Check::Desplaza { pos, .. }
        | Check::Indice { pos, .. }
        | Check::Trozo { pos, .. }
        | Check::Rango { pos, .. }
        | Check::Refinado { pos, .. }
        | Check::Requires { pos, .. }
        | Check::Ensures { pos, .. }
        | Check::AEntero { pos, .. } => *pos,
        Check::Recursion { .. } => defecto,
    }
}

/// Los límites de un entero, o `None` si es de 128 bits (no se siguen).
fn limites(t: IntT) -> Option<Iv> {
    if t.bits >= 128 {
        return None;
    }
    Some(if t.con_signo {
        (-(1i128 << (t.bits - 1)), (1i128 << (t.bits - 1)) - 1)
    } else {
        (0, (1i128 << t.bits) - 1)
    })
}

fn cabe(iv: Iv, en: Iv) -> bool {
    en.0 <= iv.0 && iv.1 <= en.1
}

fn corta(a: Iv, b: Iv) -> Option<Iv> {
    let r = (a.0.max(b.0), a.1.min(b.1));
    (r.0 <= r.1).then_some(r)
}

/// El intervalo exacto de `a op b`, o `None` si no se sabe acotar (sin recortar al tipo).
fn aritmetica(op: &str, a: Iv, b: Iv) -> Option<Iv> {
    let esquinas = |f: &dyn Fn(i128, i128) -> Option<i128>| -> Option<Iv> {
        let v = [f(a.0, b.0)?, f(a.0, b.1)?, f(a.1, b.0)?, f(a.1, b.1)?];
        Some((*v.iter().min()?, *v.iter().max()?))
    };
    match op {
        "+" => Some((a.0.checked_add(b.0)?, a.1.checked_add(b.1)?)),
        "-" => Some((a.0.checked_sub(b.1)?, a.1.checked_sub(b.0)?)),
        // Si se pasa de 128 bits se queda en el borde: ya no cabe en ningún tipo de los que se siguen.
        "*" => esquinas(&|x, y| Some(x.saturating_mul(y))),
        // Con el divisor de un solo signo, la división truncada es monótona en cada operando.
        "/" if b.0 > 0 || b.1 < 0 => esquinas(&|x, y| x.checked_div(y)),
        "%" if b.0 > 0 || b.1 < 0 => {
            let m = b.0.checked_abs()?.max(b.1.checked_abs()?) - 1;
            Some(if a.0 >= 0 { (0, m.min(a.1)) } else if a.1 <= 0 { (-m.min(-a.0), 0) } else { (-m, m) })
        }
        "&" if a.0 >= 0 && b.0 >= 0 => Some((0, a.1.min(b.1))),
        "&" if b.0 >= 0 => Some((0, b.1)),
        "&" if a.0 >= 0 => Some((0, a.1)),
        // Sin signo, el resultado no tiene más bits que el mayor de los dos.
        "|" | "^" if a.0 >= 0 && b.0 >= 0 => {
            let techo = (1i128 << (128 - a.1.max(b.1).leading_zeros()).min(126)) - 1;
            Some((if op == "|" { a.0.max(b.0) } else { 0 }, techo))
        }
        // Su comprobación, que va antes, ya deja el desplazamiento entre 0 y 63.
        "<<" | ">>" => {
            let b = (b.0.clamp(0, 63), b.1.clamp(0, 63));
            if op == "<<" {
                let v = [a.0.checked_mul(1 << b.0)?, a.0.checked_mul(1 << b.1)?, a.1.checked_mul(1 << b.0)?, a.1.checked_mul(1 << b.1)?];
                Some((*v.iter().min()?, *v.iter().max()?))
            } else {
                let v = [a.0 >> b.0, a.0 >> b.1, a.1 >> b.0, a.1 >> b.1];
                Some((*v.iter().min()?, *v.iter().max()?))
            }
        }
        _ => None,
    }
}

struct Analisis<'a> {
    prog: &'a TPrograma,
    f: &'a FuncionMir,
}

/// El intervalo que da el predicado de un refinado si es una cadena de `and` que compara `value` con constantes
/// (`value <= 100`, `1 <= value`); con otra forma, `None`.
fn intervalo_refinado(prog: &TPrograma, nombre: &str) -> Option<Iv> {
    let r = prog.refinados.iter().find(|r| r.nombre == nombre)?;
    let TN::Int(t) = prog.base(&r.base) else { return None };
    let lim = limites(t)?;
    fn sin_conv(e: &TExpr) -> &TExpr {
        match &e.k {
            TK::Conv(x) => sin_conv(x),
            _ => e,
        }
    }
    fn hojas(e: &TExpr, r: &pacto_comprobar::tipado::TRefinado, iv: Iv) -> Option<Iv> {
        match &e.k {
            TK::Y(a, b) => hojas(b, r, hojas(a, r, iv)?),
            TK::Cmp(op, a, b) => {
                let es_value = |x: &TExpr| matches!(sin_conv(x).k, TK::Local(id, _) if r.locales[id].nombre == "value");
                let constante = |x: &TExpr| match sin_conv(x).k {
                    TK::Int(k) => Some(k),
                    _ => None,
                };
                // `value op k`, o `k op value` dado la vuelta.
                let (op, k) = if es_value(a) {
                    (*op, constante(b)?)
                } else if es_value(b) {
                    let op = match *op {
                        "<" => ">",
                        "<=" => ">=",
                        ">" => "<",
                        ">=" => "<=",
                        o => o,
                    };
                    (op, constante(a)?)
                } else {
                    return None;
                };
                let c = match op {
                    "<" => (i128::MIN, k.checked_sub(1)?),
                    "<=" => (i128::MIN, k),
                    ">" => (k.checked_add(1)?, i128::MAX),
                    ">=" => (k, i128::MAX),
                    "==" => (k, k),
                    _ => return None,
                };
                corta(iv, c)
            }
            _ => None,
        }
    }
    hojas(&r.pred, r, lim)
}

fn usa_op(o: &Op, r: &mut HashSet<LocalId>) {
    if let Op::Lugar(l) = o {
        usa_lugar(l, r);
    }
}

fn usa_lugar(l: &Lugar, r: &mut HashSet<LocalId>) {
    r.insert(l.local);
    for p in &l.proy {
        if let Proy::Indice(o) = p {
            usa_op(o, r);
        }
    }
}

/// Los locales que lee una instrucción y el local que escribe entero (si hay).
fn usos(ins: &Instr) -> (HashSet<LocalId>, Option<LocalId>) {
    let mut r = HashSet::new();
    let mut def = None;
    match ins {
        Instr::Asigna(l, v) => {
            if l.proy.is_empty() {
                def = Some(l.local);
            } else {
                usa_lugar(l, &mut r);
            }
            match v {
                Valor::Usa(o) | Valor::No(o) | Valor::Conv(o, _, _) | Valor::Mostrar(o) | Valor::NegF(o, _) | Valor::AFlot(o, _)
                | Valor::AEntero(o) | Valor::Relleno(o) => usa_op(o, &mut r),
                Valor::Arit(_, a, b, _) | Valor::Cmp(_, a, b, _) | Valor::Concat(a, b) | Valor::AritF(_, a, b, _) => {
                    usa_op(a, &mut r);
                    usa_op(b, &mut r);
                }
                Valor::Lista(_, os) | Valor::Registro(_, os) | Valor::Variante(_, _, os) | Valor::Intr(_, os, _) => {
                    os.iter().for_each(|o| usa_op(o, &mut r))
                }
                Valor::Llama(_, args) | Valor::Par(_, args) | Valor::Externa(_, args, _) => {
                    for a in args {
                        match a {
                            ArgM::Valor(o) => usa_op(o, &mut r),
                            ArgM::Ref(l) | ArgM::Mut(l) => usa_lugar(l, &mut r),
                        }
                    }
                }
                Valor::Copia(l) | Valor::Direccion(l) | Valor::Etiqueta(l) | Valor::Vista(l) => usa_lugar(l, &mut r),
                Valor::Texto(_) => {}
            }
        }
        Instr::Bandera(x, _) | Instr::LiberaSi(x) => {
            r.insert(*x);
        }
        Instr::Libera(l) => usa_lugar(l, &mut r),
        Instr::Check(c) => match c {
            Check::Desborde { a, b, .. } => {
                usa_op(a, &mut r);
                usa_op(b, &mut r);
            }
            Check::DivCero { b, .. } | Check::Desplaza { b, .. } => usa_op(b, &mut r),
            Check::Indice { lista, i, .. } => {
                usa_lugar(lista, &mut r);
                usa_op(i, &mut r);
            }
            Check::Trozo { lista, a, b, .. } => {
                usa_lugar(lista, &mut r);
                usa_op(a, &mut r);
                usa_op(b, &mut r);
            }
            Check::Rango { v, .. } | Check::Refinado { v, .. } | Check::AEntero { v, .. } => usa_op(v, &mut r),
            Check::Requires { cond, .. } => usa_op(cond, &mut r),
            Check::Ensures { cond, resultado, .. } => {
                usa_op(cond, &mut r);
                usa_op(resultado, &mut r);
            }
            Check::Recursion { .. } => {}
        },
    }
    (r, def)
}

/// Los locales vivos a la entrada de cada bloque (los que algo leerá antes de reescribirlos enteros).
fn vivos(f: &FuncionMir) -> Vec<HashSet<LocalId>> {
    let n = f.bloques.len();
    let sucesores = |b: usize| -> Vec<usize> {
        match &f.bloques[b].fin {
            Fin::Salta(s) => vec![*s],
            Fin::Si(_, t, e) => vec![*t, *e],
            Fin::Segun(_, cs, o) => cs.iter().map(|c| c.1).chain([*o]).collect(),
            Fin::Devuelve(_) | Fin::Inalcanzable => vec![],
        }
    };
    let mut entrada: Vec<HashSet<LocalId>> = vec![HashSet::new(); n];
    let mut cambia = true;
    while cambia {
        cambia = false;
        for b in (0..n).rev() {
            let mut v: HashSet<LocalId> = sucesores(b).into_iter().flat_map(|s| entrada[s].iter().copied()).collect();
            match &f.bloques[b].fin {
                Fin::Si(o, _, _) | Fin::Segun(o, _, _) | Fin::Devuelve(o) => usa_op(o, &mut v),
                _ => {}
            }
            for ins in f.bloques[b].instr.iter().rev() {
                let (u, d) = usos(ins);
                if let Some(d) = d {
                    v.remove(&d);
                }
                v.extend(u);
            }
            if v != entrada[b] {
                entrada[b] = v;
                cambia = true;
            }
        }
    }
    entrada
}

/// Deja solo lo que nombra locales vivos, tras encadenar los hechos para no perder lo que pasaba por los muertos.
fn poda(e: &mut Estado, vivos: &HashSet<LocalId>) {
    let v = |t: &Termino| match t {
        Termino::Local(y) | Termino::Largo(y) => vivos.contains(y),
    };
    // Los operandos muertos de un cálculo se cambian por un término vivo que valga lo mismo.
    let cl = cierre(&e.hechos);
    let canon = |t: Termino| -> Termino {
        if v(&t) {
            return t;
        }
        // Si hay varios, siempre el mismo: una tabla no tiene orden y la compilación cambiaría de una vez a otra.
        cl.iter()
            .filter(|h| h.a == t && !h.estricto && v(&h.b) && cl.contains(&Hecho { a: h.b, b: t, estricto: false }))
            .map(|h| h.b)
            .min_by_key(|t| match t {
                Termino::Local(x) => (*x, false),
                Termino::Largo(x) => (*x, true),
            })
            .unwrap_or(t)
    };
    let canon_op = |o: Operando| match o {
        Operando::T(t) => Operando::T(canon(t)),
        k => k,
    };
    for d in e.defs.values_mut() {
        *d = (d.0, canon_op(d.1), canon_op(d.2));
    }
    // Un local que guarda `a op b` con `a` y `b` vivos sigue sirviendo de nombre para ese cálculo.
    // Se repite porque un cálculo puede usar otro (`izq + t` con `t = 2 * ancho`).
    let mut vivos = vivos.clone();
    loop {
        let v_op = |o: &Operando| match o {
            Operando::T(Termino::Local(y) | Termino::Largo(y)) => vivos.contains(y),
            Operando::K(_) => true,
        };
        let nuevos: Vec<LocalId> =
            e.defs.iter().filter(|(x, (_, a, b))| !vivos.contains(*x) && v_op(a) && v_op(b)).map(|(x, _)| *x).collect();
        if nuevos.is_empty() {
            break;
        }
        vivos.extend(nuevos);
    }
    let vivos = &vivos;
    // Lo que sabe el camino también vale cuando valga cada condición: se suma antes de encadenar.
    let (hechos, inter) = (e.hechos.clone(), e.inter.clone());
    for (v, f) in e.conds.values_mut() {
        for lado in [v, f].into_iter().flatten() {
            lado.hechos.extend(hechos.iter().copied());
            for (x, iv) in &inter {
                let c = lado.cotas.entry(*x).or_insert(*iv);
                *c = (c.0.max(iv.0), c.1.min(iv.1));
            }
            // Las cotas de una copia que muere pasan a lo vivo que vale lo mismo: en `i >= 0 and i < 9` se compara una de `i`.
            let dice = |a, b| {
                lado.hechos.contains(&Hecho { a, b, estricto: false }) && !lado.hechos.contains(&Hecho { a, b, estricto: true })
            };
            let pasan: Vec<(LocalId, Iv)> = lado.hechos.iter().filter_map(|h| match (h.a, h.b) {
                (Termino::Local(x), Termino::Local(y)) if !vivos.contains(&x) && vivos.contains(&y) && dice(h.a, h.b) && dice(h.b, h.a) =>
                    lado.cotas.get(&x).map(|iv| (y, *iv)),
                _ => None,
            }).collect();
            for (y, iv) in pasan {
                let c = lado.cotas.entry(y).or_insert(iv);
                *c = (c.0.max(iv.0), c.1.min(iv.1));
            }
        }
    }
    let vivo = |t: &Termino| match t {
        Termino::Local(x) | Termino::Largo(x) => vivos.contains(x),
    };
    let poda_hechos = |hs: &HashSet<Hecho>| -> HashSet<Hecho> { cierre(hs).into_iter().filter(|h| vivo(&h.a) && vivo(&h.b)).collect() };
    e.hechos = poda_hechos(&e.hechos);
    e.inter.retain(|x, _| vivos.contains(x));
    let vivo_op = |o: &Operando| match o {
        Operando::T(t) => vivo(t),
        Operando::K(_) => true,
    };
    e.defs.retain(|x, (_, a, b)| vivos.contains(x) && vivo_op(a) && vivo_op(b));
    e.conds.retain(|x, _| vivos.contains(x));
    for (v, f) in e.conds.values_mut() {
        for lado in [v, f].into_iter().flatten() {
            lado.hechos = poda_hechos(&lado.hechos);
            lado.cotas.retain(|x, _| vivos.contains(x));
        }
    }
}

impl Analisis<'_> {
    /// Un parámetro `ref`: no cambia mientras dure la función (E0505 y `noalias`).
    fn es_ref(&self, x: LocalId) -> bool {
        x < self.f.n_params
            && self.prog.funciones.iter().find(|t| t.nombre == self.f.nombre).is_some_and(|t| t.params.get(x) == Some(&pacto_sintaxis::ast::Modo::Ref))
    }

    fn termino(o: &Op) -> Option<Termino> {
        match o {
            Op::Lugar(l) if l.proy.is_empty() => Some(Termino::Local(l.local)),
            _ => None,
        }
    }

    /// Los términos a los que se llega desde `a` siguiendo hechos, con si el camino tuvo algún `<`.
    fn alcanzables(&self, e: &Estado, a: Termino) -> HashMap<Termino, bool> {
        let mut vistos: HashMap<Termino, bool> = HashMap::new();
        let mut pila = vec![(a, false)];
        while let Some((t, estricto)) = pila.pop() {
            for h in e.hechos.iter().filter(|h| h.a == t) {
                let s = estricto || h.estricto;
                match vistos.get(&h.b) {
                    Some(&ya) if ya || !s => {}
                    _ => {
                        vistos.insert(h.b, s);
                        pila.push((h.b, s));
                    }
                }
            }
        }
        vistos
    }

    /// ¿`a < b` según los hechos?
    fn menor(&self, e: &Estado, a: Termino, b: Termino) -> bool {
        self.alcanzables(e, a).get(&b) == Some(&true)
    }

    /// ¿`a <= b` según los hechos?
    fn menor_igual(&self, e: &Estado, a: Termino, b: Termino) -> bool {
        a == b || self.alcanzables(e, a).contains_key(&b)
    }

    /// Los locales que valen lo mismo que `x` (un hecho en cada sentido).
    fn iguales(&self, e: &Estado, x: LocalId) -> Vec<LocalId> {
        let t = Termino::Local(x);
        let mut r = vec![x];
        for h in &e.hechos {
            if h.a == t && !h.estricto
                && let Termino::Local(y) = h.b
                && e.hechos.contains(&Hecho { a: h.b, b: t, estricto: false })
            {
                r.push(y);
            }
        }
        r
    }

    /// Olvida todo lo que nombra el término `t`.
    fn olvida_termino(&self, e: &mut Estado, t: Termino) {
        e.hechos.retain(|h| !h.nombra(t));
        e.defs.retain(|x, (_, a, b)| Termino::Local(*x) != t && !a.es(t) && !b.es(t));
        if let Termino::Local(x) = t {
            e.inter.remove(&x);
            e.conds.remove(&x);
        }
        for (v, f) in e.conds.values_mut() {
            for lado in [v, f].into_iter().flatten() {
                lado.hechos.retain(|h| !h.nombra(t));
                if let Termino::Local(x) = t {
                    lado.cotas.remove(&x);
                }
            }
        }
    }

    /// Lo que sabe una rama: sus hechos y sus cotas (y las de los locales iguales).
    fn aplica(&self, e: &mut Estado, c: &Conj) {
        let Some(c) = c else {
            e.muerto = true;
            return;
        };
        for h in &c.hechos {
            mete(&mut e.hechos, *h);
        }
        for (x, iv) in &c.cotas {
            for y in self.iguales(e, *x) {
                match self.iv_local(e, y).map(|a| corta(a, *iv)) {
                    Some(Some(r)) => self.fija(e, y, Some(r)),
                    Some(None) => e.muerto = true,
                    None => {}
                }
            }
        }
    }

    /// Lo que se sabe si `a op b` es verdad y si es falso.
    fn comparacion(&self, e: &Estado, op: &str, a: &Op, b: &Op) -> (Conj, Conj) {
        let (a, b, op) = match op {
            ">" => (b, a, "<"),
            ">=" => (b, a, "<="),
            _ => (a, b, op),
        };
        let (ta, tb) = (Self::termino(a), Self::termino(b));
        let (ia, ib) = (self.iv(e, a), self.iv(e, b));
        // `x < y` (estricto) o `x <= y`, con sus cotas.
        let lado = |x: &Op, tx: Option<Termino>, ix: Option<Iv>, y: &Op, ty: Option<Termino>, iy: Option<Iv>, estricto: bool| {
            let d = estricto as i128;
            let mut l = Lado::default();
            if let (Some(tx), Some(ty)) = (tx, ty) {
                mete(&mut l.hechos, Hecho { a: tx, b: ty, estricto });
            }
            if let (Op::Lugar(lx), Some(iy)) = (x, iy)
                && lx.proy.is_empty()
            {
                l.cotas.insert(lx.local, (i128::MIN, iy.1.saturating_sub(d)));
            }
            if let (Op::Lugar(ly), Some(ix)) = (y, ix)
                && ly.proy.is_empty()
            {
                let c = l.cotas.entry(ly.local).or_insert((i128::MIN, i128::MAX));
                c.0 = c.0.max(ix.0.saturating_add(d));
            }
            l
        };
        let menor = |estricto| lado(a, ta, ia, b, tb, ib, estricto);
        let mayor = |estricto| lado(b, tb, ib, a, ta, ia, estricto);
        let igual = || {
            let mut l = menor(false);
            let m = mayor(false);
            l.hechos.extend(m.hechos);
            for (x, c) in m.cotas {
                let e = l.cotas.entry(x).or_insert((i128::MIN, i128::MAX));
                *e = (e.0.max(c.0), e.1.min(c.1));
            }
            l
        };
        match op {
            "<" => (Some(menor(true)), Some(mayor(false))),
            "<=" => (Some(menor(false)), Some(mayor(true))),
            "==" => (Some(igual()), Some(Lado::default())),
            "!=" => (Some(Lado::default()), Some(igual())),
            _ => (Some(Lado::default()), Some(Lado::default())),
        }
    }

    fn int_de(&self, t: &TN) -> Option<IntT> {
        match self.prog.base(t) {
            TN::Int(t) => Some(t),
            _ => None,
        }
    }

    /// Lo que puede valer un local según su tipo.
    fn rango_local(&self, x: LocalId) -> Option<Iv> {
        self.int_de(&self.f.locales[x].ty).and_then(limites)
    }

    fn iv_local(&self, e: &Estado, x: LocalId) -> Option<Iv> {
        e.inter.get(&x).copied().or_else(|| self.rango_local(x))
    }

    /// Lo que puede valer un operando.
    fn iv(&self, e: &Estado, o: &Op) -> Option<Iv> {
        match o {
            Op::Const(Const::Int(v, t)) => limites(*t).map(|_| (*v, *v)),
            Op::Const(_) => None,
            Op::Lugar(l) if l.proy.is_empty() => self.iv_local(e, l.local),
            Op::Lugar(l) => self.int_de(&self.f.tipo(self.prog, l)).and_then(limites),
        }
    }

    /// `x` pasa a valer `iv` (recortado a su tipo); sin dato, vale todo su tipo.
    fn fija(&self, e: &mut Estado, x: LocalId, iv: Option<Iv>) {
        match (iv, self.rango_local(x)) {
            (Some(iv), Some(t)) => match corta(iv, t) {
                Some(r) if r != t => {
                    e.inter.insert(x, r);
                }
                _ => {
                    e.inter.remove(&x);
                }
            },
            _ => {
                e.inter.remove(&x);
            }
        }
    }

    fn paso(&self, e: &mut Estado, ins: &Instr) {
        match ins {
            Instr::Asigna(l, v) => {
                if !l.proy.is_empty() {
                    return;
                }
                let x = l.local;
                let mut nuevos: Vec<Hecho> = Vec::new();
                let mut cond: Option<(Conj, Conj)> = None;
                let mut def: Option<(&'static str, Operando, Operando)> = None;
                let xt = Termino::Local(x);
                match v {
                    Valor::Usa(Op::Lugar(y)) | Valor::Conv(Op::Lugar(y), _, _) if y.proy.is_empty() => {
                        let yt = Termino::Local(y.local);
                        nuevos.push(Hecho { a: xt, b: yt, estricto: false });
                        nuevos.push(Hecho { a: yt, b: xt, estricto: false });
                        cond = e.conds.get(&y.local).cloned();
                    }
                    Valor::Usa(Op::Const(Const::Bool(b))) => {
                        cond = Some(if *b { (Some(Lado::default()), None) } else { (None, Some(Lado::default())) });
                    }
                    Valor::No(Op::Lugar(y)) if y.proy.is_empty() => {
                        cond = e.conds.get(&y.local).map(|(v, f)| (f.clone(), v.clone()));
                    }
                    Valor::Cmp(op, a, b, t) if self.int_de(t).is_some() => cond = Some(self.comparacion(e, op, a, b)),
                    Valor::Arit(op, a, b, _) => {
                        let operando = |o: &Op| match o {
                            Op::Const(Const::Int(k, _)) => Some(Operando::K(*k)),
                            _ => Self::termino(o).map(Operando::T),
                        };
                        if let (Some(ta), Some(tb)) = (operando(a), operando(b)) {
                            let igual = |p: Operando, q: Operando| match (p, q) {
                                (Operando::T(p), Operando::T(q)) => self.menor_igual(e, p, q) && self.menor_igual(e, q, p),
                                (p, q) => p == q,
                            };
                            for (y, (op2, a2, b2)) in &e.defs {
                                if op2 == op && igual(*a2, ta) && igual(*b2, tb) && *y != x {
                                    nuevos.push(Hecho { a: xt, b: Termino::Local(*y), estricto: false });
                                    nuevos.push(Hecho { a: Termino::Local(*y), b: xt, estricto: false });
                                }
                            }
                            def = Some((*op, ta, tb));
                        }
                        let (ia, ib) = (self.iv(e, a), self.iv(e, b));
                        let lo = |i: Option<Iv>| i.map_or(i128::MIN, |i| i.0);
                        match *op {
                            "+" => {
                                for (s, o) in [(a, ib), (b, ia)] {
                                    if let Some(st) = Self::termino(s)
                                        && lo(o) >= 0
                                    {
                                        nuevos.push(Hecho { a: st, b: xt, estricto: lo(o) >= 1 });
                                    }
                                }
                            }
                            "-" => {
                                if let Some(at) = Self::termino(a)
                                    && lo(ib) >= 0
                                {
                                    nuevos.push(Hecho { a: xt, b: at, estricto: lo(ib) >= 1 });
                                }
                            }
                            _ => {}
                        }
                    }
                    Valor::Intr(n, args, _) if n == "m.len" => {
                        if let Some(Op::Lugar(lista)) = args.first()
                            && lista.proy.is_empty()
                        {
                            let lt = Termino::Largo(lista.local);
                            nuevos.push(Hecho { a: xt, b: lt, estricto: false });
                            nuevos.push(Hecho { a: lt, b: xt, estricto: false });
                        }
                    }
                    Valor::Intr(n, args, _) if n != "m.en_rango" => {
                        // Cualquier otra operación puede cambiar el largo de las listas que recibe.
                        for a in args {
                            if let Op::Lugar(l) = a
                                && !self.es_ref(l.local)
                            {
                                self.olvida_termino(e, Termino::Largo(l.local));
                            }
                        }
                    }
                    Valor::Llama(_, args) | Valor::Par(_, args) | Valor::Externa(_, args, _) => {
                        for a in args {
                            if let ArgM::Mut(l) = a {
                                self.olvida_termino(e, Termino::Local(l.local));
                                self.olvida_termino(e, Termino::Largo(l.local));
                            }
                        }
                    }
                    _ => {}
                }
                let iv = match v {
                    Valor::Usa(o) => self.iv(e, o),
                    Valor::Arit(op, a, b, t) => {
                        let r = match (self.iv(e, a), self.iv(e, b)) {
                            (Some(a), Some(b)) => aritmetica(match *op { "+%" => "+", "-%" => "-", "*%" => "*", o => o }, a, b),
                            // `x & 15` está entre 0 y 15 aunque de `x` no se sepa nada.
                            (None, Some(k)) | (Some(k), None) if *op == "&" && k.0 >= 0 => Some((0, k.1)),
                            _ => None,
                        };
                        // Las que dan la vuelta o pierden bits: si pueden pasarse, no se sabe nada.
                        let r = if matches!(*op, "+%" | "-%" | "*%" | "<<") { r.filter(|r| limites(*t).is_some_and(|l| cabe(*r, l))) } else { r };
                        // Si la operación se pasara, su comprobación (que va antes) ya habría parado.
                        r.zip(limites(*t)).and_then(|(r, t)| corta(r, t))
                    }
                    Valor::Conv(o, _, a) => self.iv(e, o).zip(limites(*a)).and_then(|(r, t)| corta(r, t)),
                    Valor::Intr(n, _, _) if n == "m.len" => Some((0, i64::MAX as i128)),
                    _ => None,
                };
                self.olvida_termino(e, xt);
                self.olvida_termino(e, Termino::Largo(x));
                self.fija(e, x, iv);
                // Lo que nombra el valor viejo de `x` ya no vale.
                let viejo = |h: &Hecho| (h.a == xt) == (h.b == xt);
                for h in nuevos.into_iter().filter(|h| !viejo(h)) {
                    mete(&mut e.hechos, h);
                }
                if let Some(d) = def
                    && !d.1.es(xt)
                    && !d.2.es(xt)
                {
                    e.defs.insert(x, d);
                }
                if let Some(mut c) = cond {
                    for lado in [&mut c.0, &mut c.1].into_iter().flatten() {
                        lado.hechos.retain(|h| !h.nombra(xt));
                        lado.cotas.remove(&x);
                    }
                    e.conds.insert(x, c);
                }
            }
            Instr::Check(c) => self.tras_check(e, c),
            Instr::Bandera(..) | Instr::LiberaSi(_) | Instr::Libera(_) => {}
        }
    }

    /// Lo que se sabe después de una comprobación que no paró el programa.
    fn tras_check(&self, e: &mut Estado, c: &Check) {
        match c {
            Check::Requires { cond: Op::Lugar(l), .. } | Check::Ensures { cond: Op::Lugar(l), .. } if l.proy.is_empty() => {
                if let Some((v, _)) = e.conds.get(&l.local).cloned() {
                    self.aplica(e, &v);
                }
            }
            Check::Refinado { nombre, v: Op::Lugar(l), .. } if l.proy.is_empty() => {
                if let Some(r) = intervalo_refinado(self.prog, nombre) {
                    let iv = self.iv_local(e, l.local).and_then(|a| corta(a, r));
                    self.fija(e, l.local, iv.or(Some(r)));
                }
            }
            _ => {}
        }
        if let Check::Indice { lista, i, .. } = c
            && lista.proy.is_empty()
            && let Some(ti) = Self::termino(i)
        {
            mete(&mut e.hechos, Hecho { a: ti, b: Termino::Largo(lista.local), estricto: true });
        }
        if let Check::Trozo { lista, a, b, .. } = c
            && let Some(tb) = Self::termino(b)
        {
            if let Some(ta) = Self::termino(a) {
                mete(&mut e.hechos, Hecho { a: ta, b: tb, estricto: false });
            }
            if lista.proy.is_empty() {
                mete(&mut e.hechos, Hecho { a: tb, b: Termino::Largo(lista.local), estricto: false });
            }
        }
        if let Check::Rango { v: Op::Lugar(l), a, .. } = c
            && l.proy.is_empty()
        {
            let iv = self.iv_local(e, l.local).zip(limites(*a)).and_then(|(r, t)| corta(r, t));
            self.fija(e, l.local, iv);
        }
    }

    /// ¿Esta comprobación nunca falla en el estado `e`?
    fn demuestra(&self, e: &Estado, c: &Check) -> bool {
        match c {
            Check::Desborde { op, a, b, t, .. } => {
                let Some(lim) = limites(*t) else { return false };
                if let (Some(ia), Some(ib)) = (self.iv(e, a), self.iv(e, b))
                    && aritmetica(op, ia, ib).is_some_and(|r| cabe(r, lim))
                {
                    return true;
                }
                match *op {
                    // `x + 1` con `x < y` (y del mismo tipo, o un largo si el tipo llega a i64::MAX): no pasa del máximo.
                    "+" => [(a, b), (b, a)].into_iter().any(|(x, uno)| {
                        let Some(tx) = Self::termino(x) else { return false };
                        self.iv(e, uno).is_some_and(|u| u.0 >= 0 && u.1 <= 1)
                            && self.alcanzables(e, tx).iter().any(|(term, &estricto)| {
                                estricto
                                    && match term {
                                        Termino::Local(y) => self.int_de(&self.f.locales[*y].ty) == Some(*t),
                                        Termino::Largo(_) => lim.1 >= i64::MAX as i128,
                                    }
                            })
                    }),
                    // Sin signo, `a - b` con `b <= a`.
                    "-" if !t.con_signo => match (Self::termino(a), Self::termino(b)) {
                        (Some(ta), Some(tb)) => self.menor_igual(e, tb, ta),
                        _ => false,
                    },
                    _ => false,
                }
            }
            // El largo de un Array es una constante: basta con que el índice quepa en 0..N.
            Check::Indice { lista, i, .. } if matches!(self.prog.base(&self.f.tipo(self.prog, lista)), TN::Array(..)) => {
                let TN::Array(_, n) = self.prog.base(&self.f.tipo(self.prog, lista)) else { unreachable!() };
                let n = n as i128;
                if !self.iv(e, i).is_some_and(|iv| iv.0 >= 0) {
                    return false;
                }
                // Cabe por su intervalo, o es menor que algo que no pasa de N (`i < a.len()`).
                self.iv(e, i).is_some_and(|iv| iv.1 < n)
                    || Self::termino(i).is_some_and(|ti| e.inter.iter().any(|(y, iv)| iv.1 <= n && self.menor(e, ti, Termino::Local(*y))))
            }
            Check::Indice { lista, i, .. } if lista.proy.is_empty() => {
                let largo = Termino::Largo(lista.local);
                if !self.iv(e, i).is_some_and(|iv| iv.0 >= 0) {
                    return false;
                }
                match (Self::termino(i), i) {
                    (Some(ti), _) => self.menor(e, ti, largo),
                    // Una constante: algún local mayor que ella que no pase del largo.
                    (None, Op::Const(Const::Int(k, _))) => e.inter.iter().any(|(y, iv)| {
                        iv.0 > *k && self.menor_igual(e, Termino::Local(*y), largo)
                    }),
                    _ => false,
                }
            }
            Check::Trozo { lista, a, b, .. } => {
                let (Some(ia), Some(ib)) = (self.iv(e, a), self.iv(e, b)) else { return false };
                let (ta, tb) = (Self::termino(a), Self::termino(b));
                let en_orden = ia.1 <= ib.0 || ta.zip(tb).is_some_and(|(x, y)| self.menor_igual(e, x, y));
                ia.0 >= 0
                    && en_orden
                    && match self.prog.base(&self.f.tipo(self.prog, lista)) {
                        TN::Array(_, n) => ib.1 <= n as i128,
                        _ => lista.proy.is_empty() && tb.is_some_and(|y| self.menor_igual(e, y, Termino::Largo(lista.local))),
                    }
            }
            Check::Desplaza { b, t, .. } => self.iv(e, b).is_some_and(|b| b.0 >= 0 && b.1 < t.bits as i128),
            Check::DivCero { b, .. } => self.iv(e, b).is_some_and(|b| b.0 > 0 || b.1 < 0),
            Check::Rango { v, de, a, .. } => {
                limites(*de).is_some() && limites(*a).zip(self.iv(e, v)).is_some_and(|(lim, iv)| cabe(iv, lim))
            }
            _ => false,
        }
    }

    /// Los sucesores de un bloque con el estado con el que entran.
    fn sucesores(&self, e: &Estado, fin: &Fin) -> Vec<(BloqueId, Estado)> {
        match fin {
            Fin::Salta(b) => vec![(*b, e.clone())],
            Fin::Si(Op::Const(Const::Bool(v)), t, f) => vec![(if *v { *t } else { *f }, e.clone())],
            Fin::Si(Op::Lugar(c), t, f) if c.proy.is_empty() => {
                let (mut et, mut ef) = (e.clone(), e.clone());
                if let Some((v, fa)) = e.conds.get(&c.local) {
                    self.aplica(&mut et, v);
                    self.aplica(&mut ef, fa);
                }
                vec![(*t, et), (*f, ef)]
            }
            Fin::Si(_, t, f) => vec![(*t, e.clone()), (*f, e.clone())],
            Fin::Segun(_, casos, otro) => casos.iter().map(|(_, b)| *b).chain([*otro]).map(|b| (b, e.clone())).collect(),
            Fin::Devuelve(_) | Fin::Inalcanzable => vec![],
        }
    }

    /// Lo que se sabe en los dos caminos a la vez.
    fn unir(&self, a: &Estado, b: &Estado) -> Estado {
        if a.muerto {
            return b.clone();
        }
        if b.muerto {
            return a.clone();
        }
        let mut r = Estado::default();
        for (x, ia) in &a.inter {
            if let Some(ib) = b.inter.get(x) {
                r.inter.insert(*x, (ia.0.min(ib.0), ia.1.max(ib.1)));
            }
        }
        r.hechos = comunes(&a.hechos, &b.hechos);
        r.defs = a.defs.iter().filter(|(x, d)| b.defs.get(x) == Some(d)).map(|(x, d)| (*x, *d)).collect();
        // Cada camino aporta a una condición lo que dice ella y lo que ya sabía ese camino.
        let amplia = |c: Option<&Conj>, st: &Estado| -> Conj {
            let c = c.cloned().unwrap_or_else(|| Some(Lado::default()));
            c.map(|mut l| {
                l.hechos.extend(st.hechos.iter().copied());
                for (x, iv) in &st.inter {
                    let e = l.cotas.entry(*x).or_insert(*iv);
                    *e = (e.0.max(iv.0), e.1.min(iv.1));
                }
                l
            })
        };
        let claves: HashSet<LocalId> = a.conds.keys().chain(b.conds.keys()).copied().collect();
        for x in claves {
            let (ca, cb) = (a.conds.get(&x), b.conds.get(&x));
            let v = comun_lado(&amplia(ca.map(|c| &c.0), a), &amplia(cb.map(|c| &c.0), b));
            let f = comun_lado(&amplia(ca.map(|c| &c.1), a), &amplia(cb.map(|c| &c.1), b));
            r.conds.insert(x, (v, f));
        }
        r
    }

    /// Tras varias vueltas, el extremo que sigue creciendo salta al límite del tipo.
    fn ensancha(&self, viejo: &Estado, nuevo: &mut Estado) {
        for (v, f) in nuevo.conds.values_mut() {
            for lado in [v, f].into_iter().flatten() {
                lado.cotas.clear();
            }
        }
        let xs: Vec<LocalId> = nuevo.inter.keys().copied().collect();
        for x in xs {
            let (Some(v), Some(t)) = (viejo.inter.get(&x).copied(), self.rango_local(x)) else {
                nuevo.inter.remove(&x);
                continue;
            };
            let n = nuevo.inter[&x];
            let r = (if n.0 < v.0 { t.0 } else { n.0 }, if n.1 > v.1 { t.1 } else { n.1 });
            self.fija(nuevo, x, Some(r));
        }
    }

    /// El estado a la entrada de cada bloque (`None`: no se alcanza), o `None` si no converge.
    fn punto_fijo(&self) -> Option<Vec<Option<Estado>>> {
        let n = self.f.bloques.len();
        let mut entrada: Vec<Option<Estado>> = vec![None; n];
        let mut cambios = vec![0usize; n];
        if n == 0 {
            return Some(entrada);
        }
        let vivos = vivos(self.f);
        // Un parámetro de tipo refinado ya se comprobó en la llamada.
        let mut inicio = Estado::default();
        for x in 0..self.f.n_params {
            if let TN::Refin(n) = &self.f.locales[x].ty
                && let Some(iv) = intervalo_refinado(self.prog, n)
            {
                self.fija(&mut inicio, x, Some(iv));
            }
        }
        entrada[0] = Some(inicio);
        let mut pendientes = vec![0usize];
        let mut vueltas = 0;
        while let Some(b) = pendientes.pop() {
            vueltas += 1;
            if vueltas > MAX_VUELTAS {
                return None;
            }
            let mut e = entrada[b].clone().expect("bloque alcanzado");
            if e.muerto {
                continue;
            }
            for ins in &self.f.bloques[b].instr {
                self.paso(&mut e, ins);
            }
            for (s, mut es) in self.sucesores(&e, &self.f.bloques[b].fin) {
                poda(&mut es, &vivos[s]);
                let mut nueva = match &entrada[s] {
                    None => es,
                    Some(vieja) => self.unir(vieja, &es),
                };
                if entrada[s].as_ref() == Some(&nueva) {
                    continue;
                }
                cambios[s] += 1;
                if cambios[s] > ANTES_DE_ENSANCHAR
                    && let Some(vieja) = &entrada[s]
                {
                    self.ensancha(vieja, &mut nueva);
                }
                if entrada[s].as_ref() == Some(&nueva) {
                    continue;
                }
                entrada[s] = Some(nueva);
                if !pendientes.contains(&s) {
                    pendientes.push(s);
                }
            }
        }
        Some(entrada)
    }

    /// Las comprobaciones (bloque, posición) que nunca fallan.
    fn demostradas(&self, entradas: &[Option<Estado>]) -> Vec<(BloqueId, usize)> {
        let mut r = Vec::new();
        for (b, bloque) in self.f.bloques.iter().enumerate() {
            let Some(mut e) = entradas[b].clone() else { continue };
            if e.muerto {
                continue;
            }
            for (k, ins) in bloque.instr.iter().enumerate() {
                if let Instr::Check(c) = ins
                    && self.demuestra(&e, c)
                {
                    r.push((b, k));
                }
                self.paso(&mut e, ins);
            }
        }
        r
    }
}
