//! `par for` (F6): saca el cuerpo de cada uno a una función aparte, que hace las vueltas `[desde, hasta)` y recibe por
//! puntero lo que usa de fuera (`ref`, o `mut` si es una lista de `with mut`). Los hilos la llaman cada uno con su
//! trozo del rango (`pacto_par`, en `rt`).
//!
//! La función se llama `f#par0`: en los diagnósticos es `f` (`nombre_visible`), como en el intérprete.

use pacto_comprobar::tipado::*;
use pacto_sintaxis::ast::Modo;
use std::collections::BTreeMap;

const MARCA: &str = "#par";

/// El nombre de una función como lo escribió la persona: el cuerpo de un `par for` lleva el de la función donde está, y la
/// copia de una genérica (`f[U64]`, F8), el de la genérica.
pub fn nombre_visible(n: &str) -> &str {
    sin_tipos(n.split(MARCA).next().unwrap_or(n))
}

/// ¿Es el cuerpo de un `par for`?
pub fn es_cuerpo_par(n: &str) -> bool {
    n.contains(MARCA)
}

/// Cada variable que se nombra en una expresión (para leerla o para darle valor).
fn cada_local(e: &mut TExpr, f: &mut dyn FnMut(&mut usize)) {
    fn patron(p: &mut TPatron, f: &mut dyn FnMut(&mut usize)) {
        match p {
            TPatron::Liga(i) => f(i),
            TPatron::Variante(_, s) | TPatron::Varios(s) => s.iter_mut().for_each(|x| patron(x, f)),
            TPatron::Comodin | TPatron::Lit(_) | TPatron::Rango(..) => {}
        }
    }
    match &mut e.k {
        TK::Local(i, _) | TK::ParaRango(i, ..) => f(i),
        TK::ParaLista { cual, var, .. } => {
            f(var);
            cual.iter_mut().for_each(&mut *f);
        }
        TK::ParRango { var, con, .. } => {
            f(var);
            con.iter_mut().for_each(&mut *f);
        }
        TK::Segun { brazos, .. } => brazos.iter_mut().for_each(|(p, ..)| patron(p, f)),
        _ => {}
    }
    e.bloques_mut(&mut |b| {
        for s in &mut b.stmts {
            match s {
                TStmt::Let(i, _) => f(i),
                TStmt::Abre(ids, _) => ids.iter_mut().for_each(|(_, i)| f(i)),
                _ => {}
            }
        }
    });
    e.hijos_mut(&mut |h| cada_local(h, f));
}

struct Sacar {
    nombre: String,
    n: usize,
    nuevas: Vec<TFuncion>,
}

impl Sacar {
    fn expr(&mut self, e: &mut TExpr, locales: &[Local]) {
        // De dentro afuera: un `par for` dentro de otro ya es una llamada cuando se saca el de fuera.
        e.hijos_mut(&mut |h| self.expr(h, locales));
        let TK::ParRango { .. } = &e.k else { return };
        let TK::ParRango { var, desde, hasta, cuerpo, con } = std::mem::replace(&mut e.k, TK::Unit) else { unreachable!() };
        let t = locales[var].ty.clone();
        let pos = e.pos;
        let mut cuerpo = TExpr { k: TK::Bloque(cuerpo), ty: TN::Unit, pos };
        // Las variables se numeran al declararlas: las anteriores a la del bucle son de fuera; las demás, del cuerpo. Una
        // constante está en todas partes.
        let mut fuera = Vec::new();
        cada_local(&mut cuerpo, &mut |i| {
            if *i < var && locales[*i].fija.is_none() && !fuera.contains(i) {
                fuera.push(*i);
            }
        });
        fuera.sort();
        let limite = |n: &str| Local { nombre: n.into(), ty: t.clone(), mutable: false, clase: Clase::Propia, fija: None, pos };
        let mut nuevos = vec![limite("_desde"), limite("_hasta")];
        let mut params = vec![Modo::Own, Modo::Own];
        let mut args = vec![TArg { modo: Modo::Own, e: *desde }, TArg { modo: Modo::Own, e: *hasta }];
        let mut mapa = BTreeMap::new();
        for i in fuera {
            let modo = if con.contains(&i) { Modo::Mut } else { Modo::Ref };
            mapa.insert(i, nuevos.len());
            nuevos.push(Local { clase: if modo == Modo::Mut { Clase::Mut } else { Clase::Ref }, ..locales[i].clone() });
            params.push(modo);
            args.push(TArg { modo, e: TExpr { k: TK::Local(i, Uso::Lee), ty: locales[i].ty.clone(), pos } });
        }
        let mut renumera = |i: &mut usize| {
            *i = *mapa.entry(*i).or_insert_with(|| {
                nuevos.push(locales[*i].clone());
                nuevos.len() - 1
            });
        };
        let mut v = var;
        renumera(&mut v);
        cada_local(&mut cuerpo, &mut renumera);
        let TK::Bloque(cuerpo) = cuerpo.k else { unreachable!() };
        let lee = |i| Box::new(TExpr { k: TK::Local(i, Uso::Lee), ty: t.clone(), pos });
        let bucle = TExpr { k: TK::ParaRango(v, lee(0), lee(1), cuerpo, Orden { paso: None, al_reves: false }), ty: TN::Unit, pos };
        let nombre = format!("{}{MARCA}{}", self.nombre, self.n);
        self.n += 1;
        self.nuevas.push(TFuncion {
            nombre: nombre.clone(),
            params,
            ret: TN::Unit,
            ret_prestado: false,
            pos_ret: pos,
            locales: nuevos,
            requires: vec![],
            ensures: vec![],
            olds: vec![],
            resultado: None,
            cuerpo: TBloque { stmts: vec![TStmt::Expr(bucle)], cola: None, ty: TN::Unit },
            pos,
        });
        e.k = TK::Par(nombre, args);
    }
}

/// El programa sin `par for`: cada uno es un `TK::Par` a su función nueva.
pub fn sacar(prog: &TPrograma) -> TPrograma {
    let mut p = prog.clone();
    let mut nuevas = Vec::new();
    for tf in &mut p.funciones {
        let mut s = Sacar { nombre: tf.nombre.clone(), n: 0, nuevas: vec![] };
        let mut e = TExpr { k: TK::Bloque(tf.cuerpo.clone()), ty: tf.cuerpo.ty.clone(), pos: tf.pos };
        s.expr(&mut e, &tf.locales);
        if s.n > 0 {
            let TK::Bloque(b) = e.k else { unreachable!() };
            tf.cuerpo = b;
            nuevas.append(&mut s.nuevas);
        }
    }
    p.funciones.append(&mut nuevas);
    p
}
