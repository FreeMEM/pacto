//! Quita las comprobaciones que nunca fallan. Un análisis hacia delante sobre los bloques de cada función sigue el
//! intervalo de cada local entero; una comprobación que el intervalo demuestra se borra. Solo lo usa `pacto build`:
//! el intérprete sigue con la MIR entera.
//!
//! La regla de oro: ante la duda, la comprobación se queda. Un dato que no se sabe vale todo su tipo, los enteros
//! de 128 bits no se siguen, y si el análisis no converge la función se deja como estaba.

use crate::*;
use std::collections::HashMap;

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

/// Lo que se sabe en un punto de la función.
#[derive(Clone, Debug, Default, PartialEq)]
struct Estado {
    /// Intervalo de cada local entero que se sabe acotado (si no está, vale todo su tipo).
    inter: HashMap<LocalId, Iv>,
    /// El punto no se alcanza.
    muerto: bool,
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
        Check::Indice { .. } => "indice",
        Check::Rango { .. } => "rango",
        Check::Refinado { .. } => "refinado",
        Check::Requires { .. } => "requires",
        Check::Ensures { .. } => "ensures",
        Check::Recursion { .. } => "recursion",
    }
}

fn pos_check(c: &Check, defecto: Pos) -> Pos {
    match c {
        Check::Desborde { pos, .. }
        | Check::DivCero { pos, .. }
        | Check::Indice { pos, .. }
        | Check::Rango { pos, .. }
        | Check::Refinado { pos, .. }
        | Check::Requires { pos, .. }
        | Check::Ensures { pos, .. } => *pos,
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
        "*" => esquinas(&|x, y| x.checked_mul(y)),
        // Con el divisor de un solo signo, la división truncada es monótona en cada operando.
        "/" if b.0 > 0 || b.1 < 0 => esquinas(&|x, y| x.checked_div(y)),
        "%" if b.0 > 0 || b.1 < 0 => {
            let m = b.0.checked_abs()?.max(b.1.checked_abs()?) - 1;
            Some(if a.0 >= 0 { (0, m.min(a.1)) } else if a.1 <= 0 { (-m.min(-a.0), 0) } else { (-m, m) })
        }
        _ => None,
    }
}

struct Analisis<'a> {
    prog: &'a TPrograma,
    f: &'a FuncionMir,
}

impl Analisis<'_> {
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

    /// Lo que se olvida de `x` al cambiar.
    fn olvida(&self, e: &mut Estado, x: LocalId) {
        e.inter.remove(&x);
    }

    fn paso(&self, e: &mut Estado, ins: &Instr) {
        match ins {
            Instr::Asigna(l, v) => {
                if !l.proy.is_empty() {
                    return;
                }
                let x = l.local;
                let iv = match v {
                    Valor::Usa(o) => self.iv(e, o),
                    Valor::Arit(op, a, b, t) => {
                        let r = match (self.iv(e, a), self.iv(e, b)) {
                            (Some(a), Some(b)) => aritmetica(op, a, b),
                            _ => None,
                        };
                        // Si la operación se pasara, su comprobación (que va antes) ya habría parado.
                        r.zip(limites(*t)).and_then(|(r, t)| corta(r, t))
                    }
                    Valor::Conv(o, _, a) => self.iv(e, o).zip(limites(*a)).and_then(|(r, t)| corta(r, t)),
                    Valor::Intr(n, _, _) if n == "m.len" => Some((0, i64::MAX as i128)),
                    _ => None,
                };
                self.olvida(e, x);
                self.fija(e, x, iv);
            }
            Instr::Check(c) => self.tras_check(e, c),
            Instr::Bandera(..) | Instr::LiberaSi(_) | Instr::Libera(_) => {}
        }
    }

    /// Lo que se sabe después de una comprobación que no paró el programa.
    fn tras_check(&self, e: &mut Estado, c: &Check) {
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
                match (self.iv(e, a), self.iv(e, b)) {
                    (Some(a), Some(b)) => aritmetica(op, a, b).is_some_and(|r| cabe(r, lim)),
                    _ => false,
                }
            }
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
        r
    }

    /// Tras varias vueltas, el extremo que sigue creciendo salta al límite del tipo.
    fn ensancha(&self, viejo: &Estado, nuevo: &mut Estado) {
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
        entrada[0] = Some(Estado::default());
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
            for (s, es) in self.sucesores(&e, &self.f.bloques[b].fin) {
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
