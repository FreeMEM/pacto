//! Los lugares de una función a los que se llega solo por campos, como `x.voces` o `x.reloj.va`, y guardan un entero o una
//! lista. El demostrador (`demostrar`) los sigue como a cualquier local: aquí se le da uno a cada uno, detrás de los suyos.
//!
//! Que valga depende de que a un lugar solo se llegue por su nombre: lo que se presta con `ref` no cambia mientras dura el
//! préstamo (E0505), y lo que se presta con `mut` es el mismo lugar con otro nombre, no una dirección.

use crate::*;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// El local y los campos por los que se llega a un lugar.
pub(crate) type Camino = (LocalId, Vec<usize>);

/// El camino de un lugar. `None`, si pasa por un índice o por lo que lleva una variante.
pub(crate) fn camino(l: &Lugar) -> Option<Camino> {
    let campos = l.proy.iter().map(|p| if let Proy::Campo(i) = p { Some(*i) } else { None }).collect::<Option<_>>()?;
    Some((l.local, campos))
}

/// Los lugares con local propio de una función.
pub(crate) struct Nombres {
    /// Los locales que ya tenía la función: el lugar `k` es el local `suyos + k`.
    suyos: usize,
    son: Vec<Camino>,
    /// De cada local de la función, si alguno es una parte suya.
    con_partes: Vec<bool>,
}

impl Nombres {
    /// El local de la función del que es parte `x`, que puede ser él mismo.
    pub(crate) fn raiz(&self, x: LocalId) -> LocalId {
        if x < self.suyos { x } else { self.son[x - self.suyos].0 }
    }

    /// Si alguno es una parte de `l`.
    pub(crate) fn tiene_partes(&self, l: &Camino) -> bool {
        l.0 < self.suyos && self.con_partes[l.0]
    }

    /// Si el local `x` es una parte de `l`.
    pub(crate) fn es_parte(&self, x: LocalId, l: &Camino) -> bool {
        x >= self.suyos && self.son[x - self.suyos].0 == l.0 && self.son[x - self.suyos].1.starts_with(&l.1)
    }
}

/// La función con un local por cada uno de esos lugares, y cuáles son. Van por el orden en que salen.
pub(crate) fn con_nombres(prog: &TPrograma, f: &FuncionMir) -> (FuncionMir, Nombres) {
    let mut f = f.clone();
    let suyos = f.locales.len();
    let mut nombres = Nombres { suyos, son: vec![], con_partes: vec![false; suyos] };
    let mut bloques = std::mem::take(&mut f.bloques);
    // De cada lugar que ha salido, su local, si guarda un entero o una lista.
    let mut salen: HashMap<Camino, Option<LocalId>> = HashMap::new();
    let mut nombra = |l: &mut Lugar| {
        if l.proy.is_empty() {
            return;
        }
        let Some(c) = camino(l) else { return };
        let x = match salen.entry(c) {
            Entry::Occupied(x) => *x.get(),
            Entry::Vacant(sitio) => {
                let ty = f.tipo(prog, l);
                let vale = matches!(prog.base(&ty), TN::Int(_) | TN::List(_)).then(|| {
                    nombres.con_partes[l.local] = true;
                    nombres.son.push(sitio.key().clone());
                    f.locales.push(LocalMir { nombre: String::new(), ty, clase: ClaseMir::Valor, escrita: false });
                    f.locales.len() - 1
                });
                *sitio.insert(vale)
            }
        };
        if let Some(x) = x {
            *l = Lugar::de(x);
        }
    };
    for b in &mut bloques {
        b.instr.iter_mut().for_each(|ins| de_instr(ins, &mut nombra));
        if let Fin::Si(o, ..) | Fin::Segun(o, ..) | Fin::Devuelve(o) = &mut b.fin {
            de_op(o, &mut nombra);
        }
    }
    f.bloques = bloques;
    (f, nombres)
}

type Ve<'a> = &'a mut dyn FnMut(&mut Lugar);

/// Pasa por un lugar, después de los de sus índices.
fn de_lugar(l: &mut Lugar, ve: Ve) {
    for p in &mut l.proy {
        if let Proy::Indice(o) = p {
            de_op(o, ve);
        }
    }
    ve(l);
}

fn de_op(o: &mut Op, ve: Ve) {
    if let Op::Lugar(l) = o {
        de_lugar(l, ve);
    }
}

/// Pasa por todos los lugares que nombra una instrucción. El que escribe, el último.
fn de_instr(ins: &mut Instr, ve: Ve) {
    match ins {
        Instr::Asigna(l, v) => {
            match v {
                Valor::Usa(o) | Valor::No(o) | Valor::Conv(o, _, _) | Valor::Recorta(o, _, _) | Valor::Mostrar(o) | Valor::NegF(o, _) | Valor::AFlot(o, _)
                | Valor::AEntero(o) | Valor::Relleno(o) => de_op(o, ve),
                Valor::Arit(_, a, b, _) | Valor::Cmp(_, a, b, _) | Valor::Concat(a, b) | Valor::AritF(_, a, b, _) => {
                    de_op(a, ve);
                    de_op(b, ve);
                }
                Valor::Lista(_, os) | Valor::ListaPila(_, os) | Valor::Registro(_, os) | Valor::Variante(_, _, os) | Valor::Intr(_, os, _) => {
                    os.iter_mut().for_each(|o| de_op(o, ve))
                }
                Valor::Llama(_, args) | Valor::Par(_, args) | Valor::Externa(_, args, _) => {
                    for a in args {
                        match a {
                            ArgM::Valor(o) => de_op(o, ve),
                            ArgM::Ref(l) | ArgM::Mut(l) => de_lugar(l, ve),
                        }
                    }
                }
                Valor::Copia(l) | Valor::Direccion(l) | Valor::Etiqueta(l) | Valor::Vista(l) => de_lugar(l, ve),
                Valor::Texto(_) | Valor::Fija(_) | Valor::ListaFija(..) => {}
            }
            de_lugar(l, ve);
        }
        Instr::Bandera(..) | Instr::LiberaSi(_) | Instr::VaciaSi(_) => {}
        Instr::Libera(l) => de_lugar(l, ve),
        Instr::Check(c) => match c {
            Check::Desborde { a, b, .. } => {
                de_op(a, ve);
                de_op(b, ve);
            }
            Check::DivCero { b, .. } | Check::Paso { b, .. } | Check::Desplaza { b, .. } => de_op(b, ve),
            Check::Indice { lista, i, .. } => {
                de_lugar(lista, ve);
                de_op(i, ve);
            }
            Check::Trozo { lista, a, b, .. } => {
                de_lugar(lista, ve);
                de_op(a, ve);
                de_op(b, ve);
            }
            Check::Rango { v, .. } | Check::Refinado { v, .. } | Check::AEntero { v, .. } => de_op(v, ve),
            Check::Requires { cond, .. } => de_op(cond, ve),
            Check::Ensures { cond, resultado, .. } => {
                de_op(cond, ve);
                de_op(resultado, ve);
            }
            Check::Recursion { .. } => {}
        },
    }
}
