//! Quita las comprobaciones que nunca fallan. Un análisis hacia delante sobre los bloques de cada función sigue el
//! intervalo de cada local entero y del largo de cada lista, y hechos `a < b` / `a <= b` entre locales y largos de
//! listas (de comparaciones, `len()`, copias y sumas); una comprobación que eso demuestra se borra. Los campos que son un
//! entero o una lista, como `x.voces`, se siguen igual (`lugares`). Solo lo usa `pacto build`: el intérprete sigue con la
//! MIR entera.
//!
//! La regla de oro: ante la duda, la comprobación se queda. Un dato que no se sabe vale todo su tipo, los enteros
//! de 128 bits no se siguen, y si el análisis no converge la función se deja como estaba.

use crate::lugares::{Nombres, camino, con_nombres};
use crate::*;
use pacto_comprobar::tipado::{self, TExpr, TK};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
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

impl Termino {
    /// Su sitio en las marcas.
    fn sitio(self) -> usize {
        match self {
            Termino::Local(x) => x * 2,
            Termino::Largo(x) => x * 2 + 1,
        }
    }

    fn local(self) -> LocalId {
        match self {
            Termino::Local(x) | Termino::Largo(x) => x,
        }
    }
}

/// `a < b` si es estricto; si no, `a <= b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    hechos: Hechos,
    cotas: BTreeMap<LocalId, Iv>,
}

/// `None`: la condición no puede valer eso (todo se cumple).
type Conj = Option<Lado>;

/// Lo que se sabe en un punto de la función.
#[derive(Clone, Debug, Default, PartialEq)]
struct Estado {
    /// Intervalo de cada local entero que se sabe acotado (si no está, vale todo su tipo). El de una lista es el de su largo.
    inter: HashMap<LocalId, Iv>,
    hechos: Hechos,
    /// Lo que se sabe si el local booleano vale verdad y si vale falso.
    conds: HashMap<LocalId, (Conj, Conj)>,
    /// Locales que guardan `a op b`: otro cálculo igual vale lo mismo.
    defs: HashMap<LocalId, (&'static str, Operando, Operando)>,
    /// El punto no se alcanza.
    muerto: bool,
}

/// Para recorrer los hechos: por cada término, en qué recorrido se llegó a él y si por algún `<`.
struct Marcas {
    visto: Vec<(usize, bool)>,
    turno: usize,
}

impl Marcas {
    fn para(locales: usize) -> Marcas {
        Marcas { visto: vec![(0, false); locales * 2], turno: 0 }
    }

    /// Si el último recorrido llegó a `t` y, si llegó, si fue por algún `<`.
    fn llega(&self, t: Termino) -> Option<bool> {
        let (turno, estricto) = self.visto[t.sitio()];
        (turno == self.turno).then_some(estricto)
    }
}

/// Lo que se sabe entre términos: en orden y un hecho por pareja, así se buscan deprisa y dos iguales dicen lo mismo.
#[derive(Clone, Debug, Default, PartialEq)]
struct Hechos(Vec<Hecho>);

impl Hechos {
    fn sitio(&self, a: Termino, b: Termino) -> Result<usize, usize> {
        self.0.binary_search_by(|h| (h.a, h.b).cmp(&(a, b)))
    }

    /// Mete un hecho: el estricto vale por el que no lo es.
    fn mete(&mut self, h: Hecho) {
        match self.sitio(h.a, h.b) {
            Ok(k) => self.0[k].estricto |= h.estricto,
            Err(k) => self.0.insert(k, h),
        }
    }

    /// Lo que se sabe de otros por pasar por `t`, que va a olvidarse: con `a <= t` y `t < b`, `a < b`.
    fn encadena(&mut self, t: Termino) {
        let nuevos: Vec<Hecho> = self
            .0
            .iter()
            .filter(|p| p.b == t)
            .flat_map(|p| self.desde(t).iter().filter(|q| q.b != p.a).map(|q| Hecho { a: p.a, b: q.b, estricto: p.estricto || q.estricto }))
            .collect();
        nuevos.into_iter().for_each(|h| self.mete(h));
    }

    /// Mete también los de otra lista.
    fn junta(&mut self, otros: &Hechos) {
        if self.0.is_empty() {
            self.0.clone_from(&otros.0);
            return;
        }
        let mut da = Vec::with_capacity(self.0.len() + otros.0.len());
        let (mut i, mut j) = (0, 0);
        while let (Some(p), Some(q)) = (self.0.get(i), otros.0.get(j)) {
            let orden = (p.a, p.b).cmp(&(q.a, q.b));
            i += orden.is_le() as usize;
            j += orden.is_ge() as usize;
            da.push(match orden {
                std::cmp::Ordering::Less => *p,
                std::cmp::Ordering::Greater => *q,
                std::cmp::Ordering::Equal => Hecho { estricto: p.estricto || q.estricto, ..*p },
            });
        }
        da.extend(&self.0[i..]);
        da.extend(&otros.0[j..]);
        self.0 = da;
    }

    /// Los que dicen que `t` es menor que algo.
    fn desde(&self, t: Termino) -> &[Hecho] {
        let k = self.0.partition_point(|h| h.a < t);
        let hay = self.0[k..].iter().take_while(|h| h.a == t).count();
        &self.0[k..k + hay]
    }

    /// Los términos a los que se llega desde `t` siguiendo hechos; las marcas dicen si el camino tuvo algún `<`.
    fn alcanza(&self, t: Termino, m: &mut Marcas) -> Vec<Termino> {
        m.turno += 1;
        let mut da = vec![];
        let mut pila = vec![(t, false)];
        while let Some((u, estricto)) = pila.pop() {
            for h in self.desde(u) {
                let e = estricto || h.estricto;
                let ya = m.llega(h.b);
                if ya.is_some_and(|ya| ya || !e) {
                    continue;
                }
                m.visto[h.b.sitio()] = (m.turno, e);
                if ya.is_none() {
                    da.push(h.b);
                }
                pila.push((h.b, e));
            }
        }
        da
    }

    /// Deja marcados los términos que valen lo mismo que `t`: se llega a ellos y desde ellos. A `t`, solo si hay alguno.
    fn marca_iguales(&self, t: Termino, m: &mut Marcas) {
        let mut vienen = Hechos(vec![]);
        for u in self.alcanza(t, m).into_iter().filter(|u| *u != t).chain([t]) {
            vienen.0.extend(self.desde(u).iter().map(|h| Hecho { a: h.b, b: u, estricto: false }));
        }
        vienen.0.sort_unstable_by_key(|h| (h.a, h.b));
        vienen.alcanza(t, m);
    }

    /// Los otros términos que valen lo mismo que `t`.
    fn mismos(&self, t: Termino, m: &mut Marcas) -> Vec<Termino> {
        let mut van: Vec<Termino> = self.alcanza(t, m).into_iter().filter(|u| *u != t && m.llega(*u) == Some(false)).collect();
        if !van.is_empty() {
            self.marca_iguales(t, m);
            van.retain(|u| m.llega(*u).is_some());
        }
        van
    }

    /// Todos los hechos que se deducen encadenando estos, entre los términos que valen.
    fn cierre(&self, vale: impl Fn(Termino) -> bool, m: &mut Marcas) -> Hechos {
        let mut da = vec![];
        let mut k = 0;
        while k < self.0.len() {
            let t = self.0[k].a;
            while k < self.0.len() && self.0[k].a == t {
                k += 1;
            }
            if !vale(t) {
                continue;
            }
            let desde = da.len();
            let llega = self.alcanza(t, m);
            da.extend(llega.into_iter().filter(|b| *b != t && vale(*b)).map(|b| Hecho { a: t, b, estricto: m.llega(b) == Some(true) }));
            da[desde..].sort_unstable_by_key(|h| h.b);
        }
        Hechos(da)
    }
}

/// Los hechos que valen en los dos conjuntos, también los que se deducen encadenando (si uno es estricto y el
/// otro no, queda el no estricto).
fn comunes(a: &Hechos, b: &Hechos, m: &mut Marcas) -> Hechos {
    let (a, b) = (a.cierre(|_| true, m), b.cierre(|_| true, m));
    Hechos(a.0.iter().filter_map(|h| b.sitio(h.a, h.b).ok().map(|k| Hecho { estricto: h.estricto && b.0[k].estricto, ..*h })).collect())
}

/// Lo que se sabe en los dos lados (la envolvente de las cotas).
fn comun_lado(a: &Conj, b: &Conj, m: &mut Marcas) -> Conj {
    match (a, b) {
        (None, x) | (x, None) => x.clone(),
        (Some(a), Some(b)) => Some(Lado {
            hechos: comunes(&a.hechos, &b.hechos, m),
            cotas: a.cotas.iter().filter_map(|(x, ia)| b.cotas.get(x).map(|ib| (*x, (ia.0.min(ib.0), ia.1.max(ib.1))))).collect(),
        }),
    }
}

/// Las veces que puede cambiar la entrada de un bloque antes de ensanchar todos los intervalos que cambia su bucle. Los que
/// crecen a partir de sí mismos se ensanchan en cuanto cambian.
const ANTES_DE_ENSANCHAR: usize = 3;
/// Tope de vueltas del punto fijo: si se pasa, la función se deja entera.
const MAX_VUELTAS: usize = 100_000;

/// Quita de cada función los `Check` demostrados y dice cuántos quitó y cuáles quedan.
pub fn demostrar(m: &mut Mir) -> Informe {
    let mut inf = Informe::default();
    let todas = lo_que_sobra(m);
    for (f, quitar) in m.funciones.iter_mut().zip(todas) {
        for (b, bloque) in f.bloques.iter_mut().enumerate() {
            // Un `if` que siempre va por el mismo lado, también.
            if let Some(va) = quitar.as_ref().and_then(|q| q.siempre.get(&b)) {
                bloque.fin = Fin::Salta(*va);
            }
            let mut k = 0;
            bloque.instr.retain(|ins| {
                let quita = quitar.as_ref().is_some_and(|q| q.checks.contains(&(b, k)));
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

/// Lo que sobra en una función, si se sabe.
type Sobran = Option<Sobra>;

#[derive(Clone, Default)]
struct Sobra {
    /// Bloque y puesto de cada comprobación que nunca falla.
    checks: HashSet<(BloqueId, usize)>,
    /// Los bloques que acaban en un `if` que siempre va al mismo lado, y a cuál.
    siempre: HashMap<BloqueId, BloqueId>,
}

/// Lo que sobra en cada función. Cada una se mira sola, así que se reparten entre los núcleos; el resultado no depende de cuántos.
fn lo_que_sobra(m: &Mir) -> Vec<Sobran> {
    let una = |f: &FuncionMir| -> Sobran {
        let (f, nombres) = con_nombres(&m.prog, f);
        let f = &f;
        let a = Analisis { prog: &m.prog, f, nombres, listas: listas(&m.prog, f), marcas: RefCell::new(Marcas::para(f.locales.len())) };
        a.demostradas()
    };
    // Con pocas funciones cuesta más repartir que mirarlas.
    let hilos = std::thread::available_parallelism().map_or(1, |n| n.get()).min(m.funciones.len() / 32);
    if hilos < 2 {
        return m.funciones.iter().map(una).collect();
    }
    // Cada hilo coge la siguiente que nadie ha cogido: unas cuestan mil veces más que otras.
    let va = AtomicUsize::new(0);
    let mut todas: Vec<Sobran> = vec![None; m.funciones.len()];
    std::thread::scope(|s| {
        let hilos: Vec<_> = (0..hilos)
            .map(|_| {
                s.spawn(|| {
                    let mut suyas = Vec::new();
                    loop {
                        let i = va.fetch_add(1, Ordering::Relaxed);
                        let Some(f) = m.funciones.get(i) else { return suyas };
                        suyas.push((i, una(f)));
                    }
                })
            })
            .collect();
        for h in hilos {
            for (i, q) in h.join().expect("el análisis no falla") {
                todas[i] = q;
            }
        }
    });
    todas
}

fn tipo_check(c: &Check) -> &'static str {
    match c {
        Check::Desborde { .. } => "desbordamiento",
        Check::DivCero { .. } => "division_por_cero",
        Check::Paso { .. } => "paso_de_un_for",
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
        | Check::Paso { pos, .. }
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
        "min" => Some((a.0.min(b.0), a.1.min(b.1))),
        "max" => Some((a.0.max(b.0), a.1.max(b.1))),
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
    /// Los lugares que son un local más.
    nombres: Nombres,
    /// Los locales que son una lista, y así su intervalo es el de su largo.
    listas: Vec<bool>,
    marcas: RefCell<Marcas>,
}

/// Lo que se sabe al llegar a cada bloque (`None`: no se alcanza), y lo que hizo falta para saberlo.
struct Fijo {
    entrada: Vec<Option<Estado>>,
    /// Si hubo que dar por perdido algo que quizá se pueda saber.
    ensanchado: bool,
    orden: Vec<BloqueId>,
    /// En qué puesto de `orden` está cada bloque.
    puesto: Vec<usize>,
    vivos: Vec<HashSet<LocalId>>,
}

/// Cómo cambia el largo de una lista: uno más, los que sean o uno menos, si lo hay.
#[derive(Clone, Copy, PartialEq)]
enum Cambio {
    Suma,
    Crece,
    Mengua,
}

/// Lo más que mide una lista.
const MAYOR_LARGO: i128 = i64::MAX as i128;

/// Los locales que son una lista.
fn listas(prog: &TPrograma, f: &FuncionMir) -> Vec<bool> {
    f.locales.iter().map(|l| matches!(prog.base(&l.ty), TN::List(_))).collect()
}

/// De qué local es el intervalo que acota `t`: de un entero, él; de una lista, su largo.
fn duenyo(t: Termino, listas: &[bool]) -> Option<LocalId> {
    match t {
        Termino::Local(x) if !listas[x] => Some(x),
        Termino::Largo(x) if listas[x] => Some(x),
        _ => None,
    }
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
                Valor::Usa(o) | Valor::No(o) | Valor::Conv(o, _, _) | Valor::Recorta(o, _, _) | Valor::Mostrar(o) | Valor::NegF(o, _) | Valor::AFlot(o, _)
                | Valor::AEntero(o) | Valor::Relleno(o) => usa_op(o, &mut r),
                Valor::Arit(_, a, b, _) | Valor::Cmp(_, a, b, _) | Valor::Concat(a, b) | Valor::AritF(_, a, b, _) => {
                    usa_op(a, &mut r);
                    usa_op(b, &mut r);
                }
                Valor::Lista(_, os) | Valor::ListaPila(_, os) | Valor::Registro(_, os) | Valor::Variante(_, _, os) | Valor::Intr(_, os, _) => {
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
                Valor::Texto(_) | Valor::Fija(_) | Valor::ListaFija(..) => {}
            }
        }
        Instr::Bandera(x, _) | Instr::LiberaSi(x) | Instr::VaciaSi(x) => {
            r.insert(*x);
        }
        Instr::Libera(l) => usa_lugar(l, &mut r),
        Instr::Check(c) => match c {
            Check::Desborde { a, b, .. } => {
                usa_op(a, &mut r);
                usa_op(b, &mut r);
            }
            Check::DivCero { b, .. } | Check::Paso { b, .. } | Check::Desplaza { b, .. } => usa_op(b, &mut r),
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

/// Los bloques a los que se puede ir desde el final de uno.
fn siguientes(fin: &Fin) -> Vec<BloqueId> {
    match fin {
        Fin::Salta(s) => vec![*s],
        Fin::Si(_, t, e) => vec![*t, *e],
        Fin::Segun(_, cs, otro) => cs.iter().map(|c| c.1).chain([*otro]).collect(),
        Fin::Devuelve(_) | Fin::Inalcanzable => vec![],
    }
}

/// Los bloques en el orden en que se miran: cada uno, detrás de los que llegan a él, menos si llegan dando la vuelta a un
/// bucle; y lo de dentro de un bucle, antes que lo que va detrás.
fn en_orden(f: &FuncionMir) -> Vec<BloqueId> {
    let mut visto = vec![false; f.bloques.len()];
    let mut orden = Vec::new();
    // Cada bloque del camino, con los siguientes que le quedan por mirar: del último al primero.
    let mut camino = vec![(0, siguientes(&f.bloques[0].fin))];
    visto[0] = true;
    while let Some((b, faltan)) = camino.last_mut() {
        match faltan.pop() {
            Some(s) if !visto[s] => {
                visto[s] = true;
                camino.push((s, siguientes(&f.bloques[s].fin)));
            }
            Some(_) => {}
            None => {
                orden.push(*b);
                camino.pop();
            }
        }
    }
    orden.reverse();
    orden
}

/// Los locales que crecen, o menguan, a partir de sí mismos: `k` en `k += 1`.
fn crecen(f: &FuncionMir) -> HashSet<LocalId> {
    let mut r = HashSet::new();
    for b in &f.bloques {
        // Lo último que se dio a cada local en este bloque.
        let mut dado: HashMap<LocalId, &Valor> = HashMap::new();
        for ins in &b.instr {
            let Instr::Asigna(l, v) = ins else { continue };
            r.extend(alarga(v));
            if l.proy.is_empty() {
                if viene_de(l.local, v, false, &dado, 8) {
                    r.insert(l.local);
                }
                dado.insert(l.local, v);
            }
        }
    }
    r
}

/// Si `v` sale de una cuenta con lo que valía `x`. `cuenta`: si ya se ha pasado por alguna. Las que no dan más de lo que
/// reciben, como `&` o `%`, no hacen crecer nada.
fn viene_de(x: LocalId, v: &Valor, cuenta: bool, dado: &HashMap<LocalId, &Valor>, hondo: u32) -> bool {
    let (os, cuenta) = match v {
        Valor::Usa(o) | Valor::Conv(o, _, _) | Valor::Recorta(o, _, _) => (vec![o], cuenta),
        Valor::Arit(op, a, b, _) if !matches!(*op, "&" | "%" | "/" | ">>" | "min" | "max") => (vec![a, b], true),
        _ => return false,
    };
    os.into_iter().any(|o| match o {
        Op::Lugar(l) if l.proy.is_empty() && l.local == x => cuenta,
        Op::Lugar(l) if l.proy.is_empty() && hondo > 0 => dado.get(&l.local).is_some_and(|v| viene_de(x, v, cuenta, dado, hondo - 1)),
        _ => false,
    })
}

/// Los métodos que cambian el largo de una lista de forma que se puede seguir.
const ALARGAN: [&str; 6] = ["m.push", "m.pop", "m.insert", "m.remove", "m.empuja", "m.vierte"];

/// La lista a la que `v` le cambia el largo poco a poco. Lo que cambia una llamada, u otra operación, se olvida en el acto.
fn alarga(v: &Valor) -> Option<LocalId> {
    match v {
        Valor::Intr(n, args, _) if ALARGAN.contains(&n.as_str()) => match args.first() {
            Some(Op::Lugar(l)) if l.proy.is_empty() => Some(l.local),
            _ => None,
        },
        _ => None,
    }
}

/// De cada bloque al que vuelve un bucle, los locales a los que ese bucle les cambia el valor, o el largo si son una lista.
fn bucles(f: &FuncionMir, orden: &[BloqueId], puesto: &[usize]) -> Vec<Option<HashSet<LocalId>>> {
    let mut llegan: Vec<Vec<BloqueId>> = vec![vec![]; f.bloques.len()];
    for &b in orden {
        siguientes(&f.bloques[b].fin).into_iter().for_each(|s| llegan[s].push(b));
    }
    let mut r = vec![None; f.bloques.len()];
    for &s in orden {
        // Los de dentro: los que llegan a donde vuelve sin pasar por él.
        let mut faltan: Vec<BloqueId> = llegan[s].iter().copied().filter(|&b| puesto[s] <= puesto[b]).collect();
        if faltan.is_empty() {
            continue;
        }
        let mut dentro: HashSet<BloqueId> = HashSet::from([s]);
        let mut cambia = HashSet::new();
        while let Some(b) = faltan.pop() {
            if dentro.insert(b) {
                faltan.extend(&llegan[b]);
            }
        }
        for b in dentro {
            for ins in &f.bloques[b].instr {
                let Instr::Asigna(l, v) = ins else { continue };
                if l.proy.is_empty() {
                    cambia.insert(l.local);
                }
                cambia.extend(alarga(v));
            }
        }
        r[s] = Some(cambia);
    }
    r
}

/// Los locales vivos a la entrada de cada bloque (los que algo leerá antes de reescribirlos enteros). Cada local se sigue
/// hacia atrás desde donde se lee, solo por donde vive: repasar todos los bloques hasta que nada cambie es, en una función
/// enorme, casi todo lo que se tarda en compilarla.
fn vivos(f: &FuncionMir) -> Vec<HashSet<LocalId>> {
    let n = f.bloques.len();
    let mut llegan: Vec<Vec<BloqueId>> = vec![vec![]; n];
    // De cada local, los bloques que lo leen antes de escribirlo y los que lo escriben entero.
    let mut leen: Vec<Vec<BloqueId>> = vec![vec![]; f.locales.len()];
    let mut ponen: Vec<Vec<BloqueId>> = vec![vec![]; f.locales.len()];
    for (b, bloque) in f.bloques.iter().enumerate() {
        let mut lee = |u: HashSet<LocalId>, ponen: &[Vec<BloqueId>]| {
            for x in u {
                if ponen[x].last() != Some(&b) && leen[x].last() != Some(&b) {
                    leen[x].push(b);
                }
            }
        };
        for ins in &bloque.instr {
            let (u, d) = usos(ins);
            lee(u, &ponen);
            if let Some(d) = d
                && ponen[d].last() != Some(&b)
            {
                ponen[d].push(b);
            }
        }
        let mut u = HashSet::new();
        if let Fin::Si(o, ..) | Fin::Segun(o, ..) | Fin::Devuelve(o) = &bloque.fin {
            usa_op(o, &mut u);
        }
        siguientes(&bloque.fin).into_iter().for_each(|s| llegan[s].push(b));
        lee(u, &ponen);
    }
    let mut entrada: Vec<HashSet<LocalId>> = vec![HashSet::new(); n];
    // El último local que escribe cada bloque, de los que se han mirado.
    let mut pone = vec![usize::MAX; n];
    for (x, mut faltan) in leen.into_iter().enumerate() {
        ponen[x].iter().for_each(|&b| pone[b] = x);
        faltan.iter().for_each(|&b| {
            entrada[b].insert(x);
        });
        while let Some(b) = faltan.pop() {
            for &p in &llegan[b] {
                if pone[p] != x && entrada[p].insert(x) {
                    faltan.push(p);
                }
            }
        }
    }
    entrada
}

/// Deja solo lo que nombra locales vivos, tras encadenar los hechos para no perder lo que pasaba por los muertos.
fn poda(e: &mut Estado, vivos: &HashSet<LocalId>, listas: &[bool], m: &mut Marcas) {
    let v = |t: Termino| vivos.contains(&t.local());
    // Los operandos muertos de un cálculo se cambian por un término vivo que valga lo mismo.
    let hechos = &e.hechos;
    let mut canon_op = |o: Operando| match o {
        Operando::T(t) if !v(t) => {
            let mut iguales = hechos.alcanza(t, m);
            iguales.retain(|b| *b != t && v(*b) && m.llega(*b) == Some(false));
            // Si hay varios, siempre el mismo: el primero.
            iguales.sort_unstable_by_key(|b| b.sitio());
            let suyo = iguales.into_iter().find(|b| {
                hechos.alcanza(*b, m);
                m.llega(t) == Some(false)
            });
            Operando::T(suyo.unwrap_or(t))
        }
        o => o,
    };
    for d in e.defs.values_mut() {
        *d = (d.0, canon_op(d.1), canon_op(d.2));
    }
    // Un local que guarda `a op b` con `a` y `b` vivos sigue sirviendo de nombre para ese cálculo. Con uno por cálculo basta:
    // uno vivo o, si no hay, el primero. Con cien `l[k & 7]` seguidos habría cien, y todo lo que se sabe entre ellos.
    let mut nombres: HashMap<_, LocalId>;
    loop {
        nombres = HashMap::new();
        for (x, d) in &e.defs {
            let n = nombres.entry(*d).or_insert(*x);
            if (!vivos.contains(x), *x) < (!vivos.contains(n), *n) {
                *n = *x;
            }
        }
        // Los cálculos que usan otro de los nombres pasan a usar ese, y así pueden quedar dos iguales.
        let mut cambian = Vec::new();
        for (x, d) in &e.defs {
            let el_suyo = |o: Operando| match o {
                Operando::T(Termino::Local(y)) if !vivos.contains(&y) => e.defs.get(&y).map_or(o, |d| Operando::T(Termino::Local(nombres[d]))),
                o => o,
            };
            let nuevo = (d.0, el_suyo(d.1), el_suyo(d.2));
            if nuevo != *d {
                cambian.push((*x, nuevo));
            }
        }
        if cambian.is_empty() {
            break;
        }
        e.defs.extend(cambian);
    }
    // Se repite porque un cálculo puede usar otro (`izq + t` con `t = 2 * ancho`).
    let mut vivos = vivos.clone();
    loop {
        let v_op = |o: &Operando| match o {
            Operando::T(Termino::Local(y) | Termino::Largo(y)) => vivos.contains(y),
            Operando::K(_) => true,
        };
        let nuevos: Vec<LocalId> =
            nombres.iter().filter(|((_, a, b), x)| !vivos.contains(*x) && v_op(a) && v_op(b)).map(|(_, x)| *x).collect();
        if nuevos.is_empty() {
            break;
        }
        vivos.extend(nuevos);
    }
    let vivos = &vivos;
    // Lo que sabe el camino también vale cuando valga cada condición: se suma antes de encadenar.
    let (hechos, inter) = (&e.hechos, &e.inter);
    for (v, f) in e.conds.values_mut() {
        for lado in [v, f].into_iter().flatten() {
            lado.hechos.junta(hechos);
            // Las cotas de una copia que muere pasan a lo vivo que vale lo mismo: en `i >= 0 and i < 9` se compara una de `i`. Las
            // del camino ya las tienen todos los que valen lo mismo (`aplica`).
            let muertas = lado.cotas.iter().filter(|(x, _)| !listas[**x] && !vivos.contains(x));
            let pasan: Vec<(LocalId, Iv)> = muertas.flat_map(|(x, iv)| {
                let mismos = lado.hechos.mismos(Termino::Local(*x), m).into_iter().filter_map(|u| duenyo(u, listas));
                mismos.filter(|y| vivos.contains(y)).map(|y| (y, *iv)).collect::<Vec<_>>()
            }).collect();
            for (y, iv) in pasan.into_iter().chain(inter.iter().map(|(x, iv)| (*x, *iv))) {
                let c = lado.cotas.entry(y).or_insert(iv);
                *c = (c.0.max(iv.0), c.1.min(iv.1));
            }
        }
    }
    let vivo = |t: Termino| vivos.contains(&t.local());
    e.hechos = e.hechos.cierre(vivo, m);
    e.inter.retain(|x, _| vivos.contains(x));
    let vivo_op = |o: &Operando| match o {
        Operando::T(t) => vivo(*t),
        Operando::K(_) => true,
    };
    e.defs.retain(|x, (_, a, b)| vivos.contains(x) && vivo_op(a) && vivo_op(b));
    e.conds.retain(|x, _| vivos.contains(x));
    for (v, f) in e.conds.values_mut() {
        for lado in [v, f].into_iter().flatten() {
            lado.hechos = lado.hechos.cierre(vivo, m);
            lado.cotas.retain(|x, _| vivos.contains(x));
        }
    }
}

impl Analisis<'_> {
    /// Un parámetro `ref`: no cambia mientras dure la función (E0505 y `noalias`).
    fn es_ref(&self, x: LocalId) -> bool {
        let x = self.nombres.raiz(x);
        x < self.f.n_params
            && self.prog.funciones.iter().find(|t| t.nombre == self.f.nombre).is_some_and(|t| t.params.get(x) == Some(&pacto_sintaxis::ast::Modo::Ref))
    }

    fn termino(o: &Op) -> Option<Termino> {
        match o {
            Op::Lugar(l) if l.proy.is_empty() => Some(Termino::Local(l.local)),
            _ => None,
        }
    }

    /// Si uno de los dos guarda el otro cambiado de signo, `0 - x`.
    fn es_lo_contrario(e: &Estado, a: &Op, b: &Op) -> bool {
        [(a, b), (b, a)].into_iter().any(|(x, y)| {
            let (Some(x), Some(y)) = (Self::termino(x), Self::termino(y)) else { return false };
            e.defs.get(&y.local()).is_some_and(|d| d.0 == "-" && d.1 == Operando::K(0) && d.2.es(x))
        })
    }

    /// Los términos mayores que `a` según los hechos.
    fn mayores(&self, e: &Estado, a: Termino) -> Vec<Termino> {
        let m = &mut self.marcas.borrow_mut();
        let mut da = e.hechos.alcanza(a, m);
        da.retain(|b| m.llega(*b) == Some(true));
        da
    }

    /// ¿`a < b` según los hechos?
    fn menor(&self, e: &Estado, a: Termino, b: Termino) -> bool {
        let m = &mut self.marcas.borrow_mut();
        e.hechos.alcanza(a, m);
        m.llega(b) == Some(true)
    }

    /// ¿`a <= b` según los hechos?
    fn menor_igual(&self, e: &Estado, a: Termino, b: Termino) -> bool {
        let m = &mut self.marcas.borrow_mut();
        a == b || {
            e.hechos.alcanza(a, m);
            m.llega(b).is_some()
        }
    }

    /// Los locales con el mismo intervalo que `x`: los que valen lo mismo, y las listas que miden eso.
    fn iguales(&self, e: &Estado, x: LocalId) -> Vec<LocalId> {
        let t = if self.listas[x] { Termino::Largo(x) } else { Termino::Local(x) };
        let mismos = e.hechos.mismos(t, &mut self.marcas.borrow_mut());
        mismos.into_iter().filter_map(|u| duenyo(u, &self.listas)).chain([x]).collect()
    }

    /// Olvida todo lo que nombra el término `t`.
    fn olvida_termino(&self, e: &mut Estado, t: Termino) {
        e.hechos.0.retain(|h| !h.nombra(t));
        e.defs.retain(|x, (_, a, b)| Termino::Local(*x) != t && !a.es(t) && !b.es(t));
        if let Termino::Local(x) = t {
            e.conds.remove(&x);
        }
        let suyo = duenyo(t, &self.listas);
        if let Some(x) = suyo {
            e.inter.remove(&x);
        }
        for (v, f) in e.conds.values_mut() {
            for lado in [v, f].into_iter().flatten() {
                lado.hechos.0.retain(|h| !h.nombra(t));
                if let Some(x) = suyo {
                    lado.cotas.remove(&x);
                }
            }
        }
    }

    /// Olvida las partes de lo que una instrucción puede cambiar sin nombrarlas: `f(mut x)` y `x = y` cambian `x.voces`.
    fn cambia_partes(&self, e: &mut Estado, ins: &Instr) {
        let Instr::Asigna(l, v) = ins else { return };
        self.olvida_partes(e, l);
        if let Valor::Llama(_, args) | Valor::Par(_, args) | Valor::Externa(_, args, _) = v {
            args.iter().for_each(|a| if let ArgM::Mut(l) = a { self.olvida_partes(e, l) });
        }
    }

    fn olvida_partes(&self, e: &mut Estado, l: &Lugar) {
        let Some(l) = camino(l).filter(|l| self.nombres.tiene_partes(l)) else { return };
        let va = |x: &LocalId| self.nombres.es_parte(*x, &l);
        let va_op = |o: &Operando| matches!(o, Operando::T(t) if va(&t.local()));
        e.hechos.0.retain(|h| !va(&h.a.local()) && !va(&h.b.local()));
        e.defs.retain(|x, (_, a, b)| !va(x) && !va_op(a) && !va_op(b));
        e.inter.retain(|x, _| !va(x));
        for lado in e.conds.values_mut().flat_map(|(v, f)| [v, f]).flatten() {
            lado.hechos.0.retain(|h| !va(&h.a.local()) && !va(&h.b.local()));
            lado.cotas.retain(|x, _| !va(x));
        }
    }

    /// La lista `x` cambia de largo, y pasa a medir `iv`.
    fn cambia_largo(&self, e: &mut Estado, x: LocalId, como: Cambio, iv: Iv) {
        let t = Termino::Largo(x);
        let queda = |h: &mut Hecho| {
            if h.b != t {
                return h.a != t || como == Cambio::Mengua;
            }
            match como {
                Cambio::Suma => h.estricto = true,
                Cambio::Crece => {}
                // Lo que era menor que el largo, como mucho es igual.
                Cambio::Mengua => return std::mem::take(&mut h.estricto),
            }
            true
        };
        e.hechos.0.retain_mut(queda);
        e.defs.retain(|_, (_, a, b)| !a.es(t) && !b.es(t));
        for (v, f) in e.conds.values_mut() {
            for lado in [v, f].into_iter().flatten() {
                lado.hechos.0.retain_mut(queda);
                lado.cotas.remove(&x);
            }
        }
        self.fija(e, x, Some(iv));
    }

    /// La lista que guarda un operando, si se sigue, y entre qué números está su largo.
    fn lista(&self, e: &Estado, o: Option<&Op>) -> Option<(LocalId, Iv)> {
        match o {
            Some(Op::Lugar(l)) if l.proy.is_empty() && self.listas[l.local] => self.iv_local(e, l.local).map(|iv| (l.local, iv)),
            _ => None,
        }
    }

    /// Si `x.wrap_u8()` puede no valer lo mismo que `x`.
    fn pierde_bits(&self, e: &Estado, v: &Valor) -> bool {
        matches!(v, Valor::Recorta(o, _, a) if !self.iv(e, o).zip(limites(*a)).is_some_and(|(r, t)| cabe(r, t)))
    }

    /// `x` mide como poco `n`.
    fn mide(&self, e: &mut Estado, x: LocalId, n: i128) {
        if let Some(r) = self.iv_local(e, x).and_then(|iv| corta(iv, (n, MAYOR_LARGO))) {
            self.fija(e, x, Some(r));
        }
    }

    /// Lo que sabe una rama: sus hechos y sus cotas (y las de los locales iguales).
    fn aplica(&self, e: &mut Estado, c: &Conj) {
        let Some(c) = c else {
            e.muerto = true;
            return;
        };
        e.hechos.junta(&c.hechos);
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
                l.hechos.mete(Hecho { a: tx, b: ty, estricto });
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
            l.hechos.junta(&m.hechos);
            for (x, c) in m.cotas {
                let e = l.cotas.entry(x).or_insert((i128::MIN, i128::MAX));
                *e = (e.0.max(c.0), e.1.min(c.1));
            }
            l
        };
        // Si no es el número que está en uno de sus extremos, ese extremo se corre uno.
        let otro = || {
            let mut l = Lado::default();
            for (x, ix, k) in [(a, ia, ib), (b, ib, ia)] {
                if let (Op::Lugar(x), Some(ix), Some(k)) = (x, ix, k)
                    && x.proy.is_empty()
                    && k.0 == k.1
                    && ix.0 < ix.1
                {
                    if k.0 == ix.0 {
                        l.cotas.insert(x.local, (k.0 + 1, ix.1));
                    } else if k.0 == ix.1 {
                        l.cotas.insert(x.local, (ix.0, k.0 - 1));
                    }
                }
            }
            l
        };
        match op {
            "<" => (Some(menor(true)), Some(mayor(false))),
            "<=" => (Some(menor(false)), Some(mayor(true))),
            "==" => (Some(igual()), Some(otro())),
            "!=" => (Some(otro()), Some(igual())),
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
        if self.listas[x] {
            return Some((0, MAYOR_LARGO));
        }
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

    /// Lo que se sabe de `x`, que pasa a ser `s + k`, o `s - k` si no `sube`, por lo que se sabe de `s`. Si `s < n`, `s + 1 <= n`; y
    /// si `n < s`, `n <= s - 1`. En `s -= k`, lo que no pasaba de algo sigue sin pasar.
    fn corre(&self, e: &Estado, s: Termino, x: Termino, sube: bool, k: Option<Iv>, nuevos: &mut Vec<Hecho>) {
        let Some(k) = k else { return };
        let (uno, la_misma) = (k == (1, 1), s == x);
        if !uno && !la_misma {
            return;
        }
        for h in e.hechos.0.iter().filter(|h| h.a == s && h.b != x) {
            if sube && uno && h.estricto {
                nuevos.push(Hecho { a: x, b: h.b, estricto: false });
            } else if !sube && la_misma {
                nuevos.push(Hecho { a: x, b: h.b, estricto: h.estricto || k.0 >= 1 });
            }
        }
        for h in e.hechos.0.iter().filter(|h| h.b == s && h.a != x) {
            if !sube && uno && h.estricto {
                nuevos.push(Hecho { a: h.a, b: x, estricto: false });
            } else if sube && la_misma {
                nuevos.push(Hecho { a: h.a, b: x, estricto: h.estricto || k.0 >= 1 });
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
                // Lo que mide la lista que sale.
                let mut mide: Option<Iv> = None;
                // Lo que se sabe de las variables que ya guardan esta cuenta.
                let mut ya: Option<Iv> = None;
                let (xt, lx) = (Termino::Local(x), Termino::Largo(x));
                let miden = |nuevos: &mut Vec<Hecho>, t: Termino| {
                    nuevos.push(Hecho { a: lx, b: t, estricto: false });
                    nuevos.push(Hecho { a: t, b: lx, estricto: false });
                };
                match v {
                    // Lo que se presta entero (`let v = ref l`) no cambia mientras dura el préstamo (E0505).
                    Valor::Usa(Op::Lugar(y)) | Valor::Copia(y) | Valor::Direccion(y) if self.listas[x] => {
                        if y.proy.is_empty() && self.listas[y.local] {
                            miden(&mut nuevos, Termino::Largo(y.local));
                            mide = self.iv_local(e, y.local);
                        }
                    }
                    Valor::Lista(_, os) if self.listas[x] => mide = Some((os.len() as i128, os.len() as i128)),
                    Valor::Fija(k) if let tipado::Fijo::Lista(v) = &self.prog.fijas[*k].vale => mide = Some((v.len() as i128, v.len() as i128)),
                    Valor::Concat(a, b) if self.listas[x] => {
                        let (a, b) = (self.lista(e, Some(a)), self.lista(e, Some(b)));
                        for (l, _) in [a, b].into_iter().flatten() {
                            nuevos.push(Hecho { a: Termino::Largo(l), b: lx, estricto: false });
                        }
                        let suyo = |l: Option<(LocalId, Iv)>| l.map_or((0, MAYOR_LARGO), |l| l.1);
                        mide = Some((suyo(a).0 + suyo(b).0, suyo(a).1 + suyo(b).1));
                    }
                    Valor::Intr(n, args, _) if n == "m.llena" => {
                        if let Some(t) = Self::termino(&args[1]) {
                            miden(&mut nuevos, t);
                        }
                        mide = self.iv(e, &args[1]);
                    }
                    // Partir un texto da siempre algún trozo.
                    Valor::Intr(n, _, _) if n == "m.split" => mide = Some((1, MAYOR_LARGO)),
                    Valor::Intr(n, args, _) if n == "m.trozo" && self.listas[x] => {
                        if let Some((l, _)) = self.lista(e, args.first()) {
                            nuevos.push(Hecho { a: lx, b: Termino::Largo(l), estricto: false });
                        }
                        let (a, b) = (self.iv(e, &args[1]), self.iv(e, &args[2]));
                        if let Some(t) = Self::termino(&args[2]) {
                            nuevos.push(Hecho { a: lx, b: t, estricto: false });
                            if a == Some((0, 0)) {
                                nuevos.push(Hecho { a: t, b: lx, estricto: false });
                            }
                        }
                        // Su comprobación, que va antes, ya deja los dos en orden.
                        mide = a.zip(b).and_then(|(a, b)| corta((b.0 - a.1, b.1 - a.0), (0, MAYOR_LARGO)));
                    }
                    Valor::Intr(n, args, _) if n == "m.is_empty" => {
                        if let Some((l, _)) = self.lista(e, args.first()) {
                            let lado = |iv| Some(Lado { hechos: Hechos::default(), cotas: BTreeMap::from([(l, iv)]) });
                            cond = Some((lado((0, 0)), lado((1, MAYOR_LARGO))));
                        }
                    }
                    Valor::Intr(n, args, _) if ALARGAN.contains(&n.as_str()) => {
                        if let Some((l, iv)) = self.lista(e, args.first()) {
                            let (como, suyo) = match n.as_str() {
                                "m.push" | "m.insert" => (Cambio::Suma, (iv.0 + 1, iv.1 + 1)),
                                "m.pop" | "m.remove" => (Cambio::Mengua, ((iv.0 - 1).max(0), (iv.1 - 1).max(0))),
                                _ => (Cambio::Crece, self.lista(e, args.get(1)).map_or((iv.0, MAYOR_LARGO), |l| (iv.0 + l.1.0, iv.1 + l.1.1))),
                            };
                            self.cambia_largo(e, l, como, suyo);
                        } else if let Some(Op::Lugar(l)) = args.first() {
                            self.olvida_termino(e, Termino::Largo(l.local));
                        }
                        // La otra se queda vacía.
                        if let ("m.vierte", Some(Op::Lugar(o))) = (n.as_str(), args.get(1)) {
                            self.olvida_termino(e, Termino::Largo(o.local));
                        }
                    }
                    // Recortar algo que cabe lo deja igual.
                    Valor::Usa(Op::Lugar(y)) | Valor::Conv(Op::Lugar(y), _, _) | Valor::Recorta(Op::Lugar(y), _, _)
                        if y.proy.is_empty() && !self.pierde_bits(e, v) =>
                    {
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
                            // Las variables que ya guardan esta cuenta, o la de algo que vale lo mismo.
                            let m = &mut self.marcas.borrow_mut();
                            let mut van: Vec<_> = e.defs.iter().filter(|(y, d)| **y != x && d.0 == *op).map(|(y, d)| (Termino::Local(*y), d.1, d.2)).collect();
                            for (o, suyo) in [(ta, 1), (tb, 2)] {
                                if van.is_empty() {
                                    break;
                                }
                                if let Operando::T(t) = o {
                                    e.hechos.marca_iguales(t, m);
                                }
                                van.retain(|d| {
                                    let otro = if suyo == 1 { d.1 } else { d.2 };
                                    otro == o || matches!((otro, o), (Operando::T(p), Operando::T(_)) if m.llega(p).is_some())
                                });
                            }
                            for (y, _, _) in van {
                                if let Some(b) = e.inter.get(&y.local()) {
                                    ya = Some(ya.map_or(*b, |a| (a.0.max(b.0), a.1.min(b.1))));
                                }
                                nuevos.push(Hecho { a: xt, b: y, estricto: false });
                                nuevos.push(Hecho { a: y, b: xt, estricto: false });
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
                                        self.corre(e, st, xt, true, o, &mut nuevos);
                                    }
                                }
                            }
                            "-" => {
                                if let Some(at) = Self::termino(a)
                                    && lo(ib) >= 0
                                {
                                    nuevos.push(Hecho { a: xt, b: at, estricto: lo(ib) >= 1 });
                                    self.corre(e, at, xt, false, ib, &mut nuevos);
                                }
                            }
                            // No pasa de ninguno de los dos, o no baja de ninguno.
                            "min" | "max" => {
                                for st in [a, b].into_iter().filter_map(Self::termino) {
                                    let (a, b) = if *op == "min" { (xt, st) } else { (st, xt) };
                                    nuevos.push(Hecho { a, b, estricto: false });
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
                    Valor::Intr(n, args, _) if !matches!(n.as_str(), "m.en_rango" | "m.une" | "m.contains" | "m.join" | "m.swap") => {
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
                    // `x.abs()`: uno de los dos no es negativo.
                    Valor::Arit("max", a, b, t) if Self::es_lo_contrario(e, a, b) => {
                        let l = limites(*t);
                        let (a, b) = (self.iv(e, a).or(l), self.iv(e, b).or(l));
                        a.zip(b).and_then(|(a, b)| corta(aritmetica("max", a, b)?, (0, l?.1)))
                    }
                    Valor::Arit(op, a, b, t) => {
                        let r = match (self.iv(e, a), self.iv(e, b)) {
                            (Some(a), Some(b)) => aritmetica(match *op { "+%" => "+", "-%" => "-", "*%" => "*", o => o }, a, b),
                            // `x & 15` está entre 0 y 15 aunque de `x` no se sepa nada.
                            (None, Some(k)) | (Some(k), None) if *op == "&" && k.0 >= 0 => Some((0, k.1)),
                            (a, b) if matches!(*op, "min" | "max") => limites(*t).and_then(|l| aritmetica(op, a.unwrap_or(l), b.unwrap_or(l))),
                            _ => None,
                        };
                        // Las que dan la vuelta o pierden bits: si pueden pasarse, no se sabe nada.
                        let r = if matches!(*op, "+%" | "-%" | "*%" | "<<") { r.filter(|r| limites(*t).is_some_and(|l| cabe(*r, l))) } else { r };
                        // Si la operación se pasara, su comprobación (que va antes) ya habría parado.
                        r.zip(limites(*t)).and_then(|(r, t)| corta(r, t))
                    }
                    Valor::Recorta(..) if self.pierde_bits(e, v) => None,
                    Valor::Conv(o, _, a) | Valor::Recorta(o, _, a) => self.iv(e, o).zip(limites(*a)).and_then(|(r, t)| corta(r, t)),
                    Valor::Intr(n, args, _) if n == "m.len" => Some(self.lista(e, args.first()).map_or((0, MAYOR_LARGO), |l| l.1)),
                    _ => mide,
                };
                let iv = iv.zip(ya).and_then(|(a, b)| corta(a, b)).or(iv).or(ya);
                e.hechos.encadena(xt);
                self.olvida_termino(e, xt);
                self.olvida_termino(e, Termino::Largo(x));
                self.fija(e, x, iv);
                // Lo que nombra el valor viejo de `x` ya no vale.
                for h in nuevos.into_iter().filter(|h| h.a != h.b) {
                    e.hechos.mete(h);
                }
                if let Some(d) = def
                    && !d.1.es(xt)
                    && !d.2.es(xt)
                {
                    e.defs.insert(x, d);
                }
                if let Some(mut c) = cond {
                    for lado in [&mut c.0, &mut c.1].into_iter().flatten() {
                        lado.hechos.0.retain(|h| !h.nombra(xt));
                        lado.cotas.remove(&x);
                    }
                    e.conds.insert(x, c);
                }
            }
            Instr::Check(c) => self.tras_check(e, c),
            Instr::Bandera(..) | Instr::LiberaSi(_) | Instr::VaciaSi(_) | Instr::Libera(_) => {}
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
                self.queda_entre(e, l.local, intervalo_refinado(self.prog, nombre));
            }
            _ => {}
        }
        if let Check::Indice { lista, i, .. } = c
            && lista.proy.is_empty()
        {
            if let Some(ti) = Self::termino(i) {
                e.hechos.mete(Hecho { a: ti, b: Termino::Largo(lista.local), estricto: true });
            }
            if self.listas[lista.local]
                && let Some(iv) = self.iv(e, i)
            {
                self.mide(e, lista.local, iv.0 + 1);
            }
        }
        if let Check::Trozo { lista, b, .. } = c
            && lista.proy.is_empty()
            && self.listas[lista.local]
            && let Some(iv) = self.iv(e, b)
        {
            self.mide(e, lista.local, iv.0);
        }
        if let Check::Trozo { lista, a, b, .. } = c
            && let Some(tb) = Self::termino(b)
        {
            if let Some(ta) = Self::termino(a) {
                e.hechos.mete(Hecho { a: ta, b: tb, estricto: false });
            }
            if lista.proy.is_empty() {
                e.hechos.mete(Hecho { a: tb, b: Termino::Largo(lista.local), estricto: false });
            }
        }
        if let Check::Rango { v: Op::Lugar(l), a, .. } = c
            && l.proy.is_empty()
        {
            self.queda_entre(e, l.local, limites(*a));
        }
    }

    /// `x`, y todo lo que vale lo mismo, está en `iv`: lo que se mira es una copia de la variable.
    fn queda_entre(&self, e: &mut Estado, x: LocalId, iv: Option<Iv>) {
        if let Some(iv) = iv {
            self.aplica(e, &Some(Lado { cotas: BTreeMap::from([(x, iv)]), ..Lado::default() }));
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
                        // Uno con signo y un U64 pueden sumar menos que cero.
                        self.iv(e, uno).is_some_and(|u| u.0 >= 0 && u.1 <= 1)
                            && self.iv(e, x).is_some_and(|x| x.0 >= lim.0)
                            && self.mayores(e, tx).into_iter().any(|term| {
                                match term {
                                        Termino::Local(y) => self.int_de(&self.f.locales[y].ty) == Some(*t),
                                        Termino::Largo(_) => lim.1 >= i64::MAX as i128,
                                    }
                            })
                    }),
                    // Sin signo, `a - b` con `b <= a`. Si `b` lo lleva y es negativo, lo que puede pasar es que no quepa por arriba.
                    "-" if !t.con_signo && self.iv(e, b).is_some_and(|b| b.0 >= 0) => match (Self::termino(a), Self::termino(b)) {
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
                    || Self::termino(i).is_some_and(|ti| self.mayores(e, ti).into_iter().any(|t| matches!(t, Termino::Local(y) if e.inter.get(&y).is_some_and(|iv| iv.1 <= n))))
            }
            Check::Indice { lista, i, .. } if lista.proy.is_empty() => {
                let largo = Termino::Largo(lista.local);
                let Some(suyo) = self.iv(e, i).filter(|iv| iv.0 >= 0) else { return false };
                if self.listas[lista.local] && self.iv_local(e, lista.local).is_some_and(|l| suyo.1 < l.0) {
                    return true;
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
                        _ => {
                            lista.proy.is_empty()
                                && (tb.is_some_and(|y| self.menor_igual(e, y, Termino::Largo(lista.local)))
                                    || (self.listas[lista.local] && self.iv_local(e, lista.local).is_some_and(|l| ib.1 <= l.0)))
                        }
                    }
            }
            Check::Desplaza { b, t, .. } => self.iv(e, b).is_some_and(|b| b.0 >= 0 && b.1 < t.bits as i128),
            Check::DivCero { b, .. } => self.iv(e, b).is_some_and(|b| b.0 > 0 || b.1 < 0),
            Check::Paso { b, .. } => self.iv(e, b).is_some_and(|b| b.0 > 0),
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
        r.hechos = comunes(&a.hechos, &b.hechos, &mut self.marcas.borrow_mut());
        r.defs = a.defs.iter().filter(|(x, d)| b.defs.get(x) == Some(d)).map(|(x, d)| (*x, *d)).collect();
        // Cada camino aporta a una condición lo que dice ella y lo que ya sabía ese camino.
        let amplia = |c: Option<&Conj>, st: &Estado| -> Conj {
            let c = c.cloned().unwrap_or_else(|| Some(Lado::default()));
            c.map(|mut l| {
                l.hechos.junta(&st.hechos);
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
            let m = &mut self.marcas.borrow_mut();
            let v = comun_lado(&amplia(ca.map(|c| &c.0), a), &amplia(cb.map(|c| &c.0), b), m);
            let f = comun_lado(&amplia(ca.map(|c| &c.1), a), &amplia(cb.map(|c| &c.1), b), m);
            r.conds.insert(x, (v, f));
        }
        r
    }

    /// Tras varias vueltas, el extremo que sigue creciendo salta al límite del tipo, en los locales que diga `cual`.
    fn ensancha(&self, viejo: &Estado, nuevo: &mut Estado, cual: &dyn Fn(&LocalId) -> bool) {
        for (v, f) in nuevo.conds.values_mut() {
            for lado in [v, f].into_iter().flatten() {
                lado.cotas.clear();
            }
        }
        let xs: Vec<LocalId> = nuevo.inter.keys().copied().filter(cual).collect();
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

    /// El estado a la entrada de cada bloque, o `None` si no converge.
    fn punto_fijo(&self) -> Option<Fijo> {
        let n = self.f.bloques.len();
        let mut entrada: Vec<Option<Estado>> = vec![None; n];
        let mut cambios = vec![0usize; n];
        let vivos = vivos(self.f);
        entrada[0] = Some(self.inicio());
        // Siempre el primero: así un bucle se asienta antes de seguir por lo que va detrás.
        let mut pendientes = BTreeSet::from([0usize]);
        let orden = en_orden(self.f);
        let mut puesto = vec![0; n];
        for (k, &b) in orden.iter().enumerate() {
            puesto[b] = k;
        }
        // Donde vuelve un bucle, lo que cambia dentro. Toda vuelta pasa por alguno, y basta con ensanchar ahí.
        let crecen = crecen(self.f);
        let vuelven = bucles(self.f, &orden, &puesto);
        let mut vueltas = 0;
        let mut ensanchado = false;
        while let Some(k) = pendientes.pop_first() {
            let b = orden[k];
            vueltas += 1;
            if vueltas > MAX_VUELTAS {
                return None;
            }
            let e = entrada[b].clone().expect("bloque alcanzado");
            for (s, es) in self.salidas(b, e, &vivos, &mut |_, _| {}) {
                let mut nueva = match &entrada[s] {
                    None => es,
                    Some(vieja) => self.unir(vieja, &es),
                };
                if entrada[s].as_ref() == Some(&nueva) {
                    continue;
                }
                cambios[s] += 1;
                if let Some(cambia) = &vuelven[s]
                    && let Some(vieja) = &entrada[s]
                {
                    let todo = cambios[s] > ANTES_DE_ENSANCHAR;
                    self.ensancha(vieja, &mut nueva, &|x| cambia.contains(x) && (todo || crecen.contains(x)));
                    ensanchado = true;
                }
                if entrada[s].as_ref() == Some(&nueva) {
                    continue;
                }
                entrada[s] = Some(nueva);
                pendientes.insert(puesto[s]);
            }
        }
        Some(Fijo { entrada, ensanchado, orden, puesto, vivos })
    }

    /// Lo que se sabe al empezar la función: un parámetro de tipo refinado ya se comprobó en la llamada.
    fn inicio(&self) -> Estado {
        let mut e = Estado::default();
        for x in 0..self.f.n_params {
            if let TN::Refin(n) = &self.f.locales[x].ty
                && let Some(iv) = intervalo_refinado(self.prog, n)
            {
                self.fija(&mut e, x, Some(iv));
            }
        }
        e
    }

    /// Los estados con los que se sale de un bloque si se entra con `e`. `mira` ve lo que se sabe antes de cada instrucción.
    fn salidas(&self, b: BloqueId, mut e: Estado, vivos: &[HashSet<LocalId>], mira: &mut dyn FnMut(&Estado, usize)) -> Vec<(BloqueId, Estado)> {
        if e.muerto {
            return vec![];
        }
        for (k, ins) in self.f.bloques[b].instr.iter().enumerate() {
            mira(&e, k);
            self.paso(&mut e, ins);
            self.cambia_partes(&mut e, ins);
        }
        let mut r = self.sucesores(&e, &self.f.bloques[b].fin);
        for (s, es) in &mut r {
            poda(es, &vivos[*s], &self.listas, &mut self.marcas.borrow_mut());
        }
        r
    }

    /// Las comprobaciones que nunca fallan y los `if` que no eligen, o `None` si no se sabe.
    ///
    /// Si algo se ensanchó, se miran con lo que sale de verdad de cada bloque, ya sin ensanchar: en `while k < 7 { k += 1; }`
    /// `k` se ensanchó hasta el límite de su tipo, y así se sabe que acaba en 7. Con una pasada basta.
    fn demostradas(&self) -> Sobran {
        let Fijo { mut entrada, ensanchado, orden, puesto, vivos } = self.punto_fijo()?;
        let atras = |b: BloqueId, s: BloqueId| puesto[s] <= puesto[b];
        let junta = |nueva: &mut Vec<Option<Estado>>, s: BloqueId, es: Estado| {
            nueva[s] = Some(match &nueva[s] {
                None => es,
                Some(ya) => self.unir(ya, &es),
            });
        };
        let mut nueva: Vec<Option<Estado>> = vec![None; entrada.len()];
        if ensanchado {
            nueva[0] = Some(self.inicio());
            // Lo que llega dando la vuelta sale de lo que ya se sabía.
            for &b in &orden {
                if siguientes(&self.f.bloques[b].fin).iter().any(|&s| atras(b, s))
                    && let Some(e) = &entrada[b]
                {
                    let sale = self.salidas(b, e.clone(), &vivos, &mut |_, _| {});
                    sale.into_iter().filter(|x| atras(b, x.0)).for_each(|(s, es)| junta(&mut nueva, s, es));
                }
            }
        }
        let mut r = Sobra::default();
        for &b in &orden {
            let Some(e) = (if ensanchado { nueva[b].take() } else { entrada[b].take() }) else { continue };
            let sale = self.salidas(b, e, &vivos, &mut |e, k| {
                if let Instr::Check(c) = &self.f.bloques[b].instr[k]
                    && self.demuestra(e, c)
                {
                    r.checks.insert((b, k));
                }
            });
            if let [(si, es), (no, en)] = &sale[..]
                && si != no
                && es.muerto != en.muerto
            {
                r.siempre.insert(b, if es.muerto { *no } else { *si });
            }
            if ensanchado {
                sale.into_iter().filter(|x| !atras(b, x.0)).for_each(|(s, es)| junta(&mut nueva, s, es));
            }
        }
        Some(r)
    }
}
