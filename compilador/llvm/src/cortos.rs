//! `if c { -v } else { v }`, sin saltar. Se hacen los dos lados, con `select` se queda lo del que toca, y que el cambio de signo
//! quepa se mira antes de si toca: casi siempre cabe, así que el procesador acierta ese salto. El de `c` suele ser a cara o cruz
//! (media onda hacia arriba y media hacia abajo), y fallarlo cuesta más que los dos lados.
//!
//! Sin esa comprobación ya lo escribe así LLVM; con ella no puede, porque salta fuera. Con más cuentas que una deja de compensar.

use pacto_comprobar::tipado::{TN, TPrograma};
use pacto_mir::*;
use std::collections::{HashMap, HashSet};

/// Por el bloque que acaba en uno de esos `if`, sus dos lados y dónde sigue.
pub(crate) type Cortos = HashMap<BloqueId, (BloqueId, BloqueId, BloqueId)>;

pub(crate) fn cortos(prog: &TPrograma, f: &FuncionMir) -> Cortos {
    let mut llegan = vec![0; f.bloques.len()];
    for b in &f.bloques {
        match &b.fin {
            Fin::Salta(a) => llegan[*a] += 1,
            Fin::Si(_, a, b) => [a, b].into_iter().for_each(|k| llegan[*k] += 1),
            Fin::Segun(_, casos, otro) => casos.iter().map(|c| &c.1).chain([otro]).for_each(|k| llegan[*k] += 1),
            Fin::Devuelve(_) | Fin::Inalcanzable => {}
        }
    }
    let mut van = HashMap::new();
    for (k, b) in f.bloques.iter().enumerate() {
        let Fin::Si(_, si, no) = b.fin else { continue };
        let (Some((n, sigue)), Some((m, otro))) = (lado(prog, f, si), lado(prog, f, no)) else { continue };
        if n + m == 1 && sigue == otro && llegan[si] == 1 && llegan[no] == 1 {
            van.insert(k, (si, no, sigue));
        }
    }
    van
}

/// Un lado que solo copia números, también a otro tipo, y les cambia el signo: cuántas veces lo comprueba, y a dónde va.
fn lado(prog: &TPrograma, f: &FuncionMir, b: BloqueId) -> Option<(usize, BloqueId)> {
    let Fin::Salta(sigue) = f.bloques[b].fin else { return None };
    let mut miradas = 0;
    for ins in &f.bloques[b].instr {
        match ins {
            Instr::Check(Check::Desborde { op: "-", a, b, .. }) if es_cero(prog, f, a, b) && se_lee(prog, f, b) => miradas += 1,
            Instr::Asigna(l, Valor::Arit("-", a, b, _)) if l.proy.is_empty() && esta(f, l) && es_cero(prog, f, a, b) && se_lee(prog, f, b) => {}
            Instr::Asigna(l, Valor::Usa(o) | Valor::Conv(o, ..)) if l.proy.is_empty() && esta(f, l) && se_lee(prog, f, o) => {}
            _ => return None,
        }
    }
    Some((miradas, sigue))
}

/// Un cero del mismo tipo que `b`: con un `U64` y uno con signo, la resta no es solo cambiarlo.
fn es_cero(prog: &TPrograma, f: &FuncionMir, o: &Op, b: &Op) -> bool {
    matches!(o, Op::Const(Const::Int(0, t)) if prog.base(&f.tipo_op(prog, b)) == TN::Int(*t))
}

/// Un número que se puede leer aunque no toque: uno escrito, o una variable o un campo suyo.
fn se_lee(prog: &TPrograma, f: &FuncionMir, o: &Op) -> bool {
    let Op::Lugar(l) = o else { return matches!(o, Op::Const(Const::Int(..))) };
    esta(f, l) && l.proy.iter().all(|p| matches!(p, Proy::Campo(_))) && matches!(prog.base(&f.tipo(prog, l)), TN::Int(_))
}

/// En una variable con su valor, o en un parámetro.
fn esta(f: &FuncionMir, l: &Lugar) -> bool {
    f.locales[l.local].clase != ClaseMir::Puntero || l.local < f.n_params
}

/// Las variables que pueden valer algo de antes de su lado: las que se ponen en más de un sitio. A las demás solo se las nombra
/// en él, porque fuera no tendrían valor.
pub(crate) fn de_antes(f: &FuncionMir) -> HashSet<LocalId> {
    let mut una: HashSet<LocalId> = HashSet::new();
    let mut van: HashSet<LocalId> = (0..f.n_params).collect();
    for ins in f.bloques.iter().flat_map(|b| &b.instr) {
        if let Instr::Asigna(l, _) = ins && l.proy.is_empty() && !una.insert(l.local) {
            van.insert(l.local);
        }
    }
    van
}
