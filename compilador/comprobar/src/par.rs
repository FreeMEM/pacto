//! Las reglas de `par for` (F6), que hacen que repartir las vueltas entre hilos dé lo mismo que un `for`:
//!
//! - E1201: lo de fuera solo se lee (ni se asigna ni se cambia con `push`, `pop` o un préstamo `mut`).
//! - E1202: una lista de `with mut` solo se usa como `lista[i]`, con la `i` del bucle, o `lista.len()`; y el bucle
//!   recorre un rango `a..b`.
//! - E1203: sin efectos de fuera (lo comprueba `need_effect` mientras `FnCtx::par` está puesto).
//! - E1204: sin salir del bucle (`return`, `break` ni `?`); `continue` pasa a la vuelta siguiente, y vale.
//!
//! Es una pasada sobre el árbol: sabe qué nombres son de dentro del cuerpo y cuáles de fuera.

use crate::Comprobador;
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Arreglo, Pos};
use std::collections::HashSet;

struct Reglas<'a> {
    var: &'a str,
    con: HashSet<&'a str>,
    locales: Vec<HashSet<String>>,
    errores: Vec<(&'static str, &'static str, String, Pos, Vec<Arreglo>)>,
    /// Los bucles abiertos dentro del cuerpo: de esos sí se sale con `break`.
    bucles: u32,
    /// Los nombres de fuera que se leen, con su primera posición.
    fuera: Vec<(String, Pos)>,
}

impl Reglas<'_> {
    fn local(&self, n: &str) -> bool {
        self.locales.iter().any(|s| s.contains(n))
    }

    fn declarar(&mut self, n: &str) {
        if let Some(s) = self.locales.last_mut() {
            s.insert(n.to_string());
        }
    }

    /// Un nombre de fuera (ni del cuerpo ni la variable del bucle).
    fn de_fuera(&self, n: &str) -> bool {
        n != self.var && !self.local(n)
    }

    fn es_con(&self, n: &str) -> bool {
        self.con.contains(n) && self.de_fuera(n)
    }

    /// `lista[i]` con la `i` del bucle.
    fn es_su_elemento(&self, e: &Expr) -> bool {
        matches!(&e.k, ExprK::Index { base, idx }
            if matches!(&base.k, ExprK::Var(n) if self.es_con(n)) && matches!(&idx.k, ExprK::Var(i) if i == self.var && !self.local(i)))
    }

    fn e1201(&mut self, n: &str, pos: Pos) {
        self.errores.push(("E1201", "par_cambia_fuera",
            format!("dentro de par for, '{n}' es de fuera y solo se puede leer: las vueltas van a la vez"), pos,
            vec![Arreglo::nuevo("escribir_por_indice", format!("escribe el resultado de cada vuelta en una lista de 'with mut', en su posición [{}]", self.var))]));
    }

    fn e1202(&mut self, n: &str, pos: Pos) {
        let v = self.var;
        self.errores.push(("E1202", "par_indice",
            format!("dentro de par for, '{n}' solo se usa como {n}[{v}] o {n}.len(): otra posición puede ser de otra vuelta"), pos,
            vec![Arreglo::nuevo("usar_su_posicion", format!("usa {n}[{v}]"))]));
    }

    fn e1204(&mut self, que: &str, pos: Pos) {
        self.errores.push(("E1204", "par_sale", format!("dentro de par for no se puede salir del bucle con {que}"), pos,
            vec![Arreglo::nuevo("guardar_resultado", "guarda lo que pase en la lista de esa vuelta y míralo tras el bucle")]));
    }

    /// Lo que cambia un lugar (asignar, `push`, `pop`, prestar con `mut`).
    fn cambia(&mut self, destino: &Expr, pos: Pos) {
        // También una parte de su elemento: `lista[i].campo`, `lista[i][k]`.
        let mut parte = destino;
        loop {
            if self.es_su_elemento(parte) {
                return;
            }
            match &parte.k {
                ExprK::Field { base, .. } | ExprK::Index { base, .. } => parte = base,
                _ => break,
            }
        }
        if let Some(n) = Comprobador::root_var(destino)
            && self.de_fuera(n)
        {
            let n = n.to_string();
            if self.con.contains(n.as_str()) {
                self.e1202(&n, pos);
            } else {
                self.e1201(&n, pos);
            }
        }
    }

    fn bloque(&mut self, b: &Bloque) {
        self.locales.push(HashSet::new());
        for s in &b.stmts {
            match s {
                Stmt::Let { nombre, valor, .. } => {
                    self.expr(valor);
                    self.declarar(nombre);
                }
                Stmt::Alias { nombre, lugar, .. } => {
                    self.cambia(lugar, lugar.pos);
                    self.lugar(lugar);
                    self.declarar(nombre);
                }
                Stmt::Abre { campos, valor, .. } => {
                    self.expr(valor);
                    for n in campos.iter().filter_map(|c| c.var.as_ref()) {
                        self.declarar(n);
                    }
                }
                Stmt::Assign { destino, valor, pos } => {
                    self.cambia(destino, *pos);
                    self.lugar(destino);
                    self.expr(valor);
                }
                Stmt::Return { valor, pos } => {
                    self.e1204("return", *pos);
                    if let Some(v) = valor {
                        self.expr(v);
                    }
                }
                Stmt::Sale { a, pos } => {
                    if *a == Salto::Rompe && self.bucles == 0 {
                        self.e1204("break", *pos);
                    }
                }
                Stmt::Expr { expr, .. } => self.expr(expr),
            }
        }
        if let Some(c) = &b.cola {
            self.expr(c);
        }
        self.locales.pop();
    }

    /// El destino de una asignación: lo que se lee dentro (los índices) y, si es de una lista de `with mut`, que sea
    /// su elemento.
    fn lugar(&mut self, e: &Expr) {
        match &e.k {
            ExprK::Var(_) => {}
            ExprK::Field { base, .. } => self.lugar(base),
            ExprK::Index { base, idx } => {
                if !self.es_su_elemento(e) {
                    self.lugar(base);
                }
                self.expr(idx);
            }
            _ => self.expr(e),
        }
    }

    fn patron(&mut self, p: &Patron) {
        match &p.k {
            PatronK::Bind(n) => self.declarar(n),
            PatronK::Variant { subs, .. } => {
                for s in subs {
                    self.patron(s);
                }
            }
            PatronK::Varios(v) => v.iter().for_each(|s| self.patron(s)),
            PatronK::Wild | PatronK::Lit(_) | PatronK::Rango(..) => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        match &e.k {
            ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_) | ExprK::Bool(_) | ExprK::Unit | ExprK::Extremo | ExprK::Cte { .. } => {}
            ExprK::Var(n) => {
                if self.es_con(n) {
                    let n = n.clone();
                    self.e1202(&n, e.pos);
                } else if self.de_fuera(n) && !self.fuera.iter().any(|f| f.0 == *n) {
                    self.fuera.push((n.clone(), e.pos));
                }
            }
            ExprK::Index { base, idx } => {
                if !self.es_su_elemento(e) {
                    self.expr(base);
                }
                self.expr(idx);
            }
            ExprK::Method { recv, nombre, args } => {
                let es_len = nombre == "len" && args.is_empty() && matches!(&recv.k, ExprK::Var(n) if self.es_con(n));
                if crate::tipado::CAMBIAN.contains(&nombre.as_str()) {
                    self.cambia(recv, e.pos);
                    self.lugar(recv);
                } else if !es_len {
                    self.expr(recv);
                }
                for a in args {
                    self.arg(a);
                }
            }
            ExprK::Call { callee, args } => {
                self.expr(callee);
                for a in args {
                    self.arg(a);
                }
            }
            ExprK::Try(x) => {
                self.e1204("?", e.pos);
                self.expr(x);
            }
            ExprK::Old { expr, .. } | ExprK::Ref(expr) | ExprK::Unary { expr, .. } => self.expr(expr),
            ExprK::List(v) => {
                for x in v {
                    self.expr(x);
                }
            }
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => self.bloque(b),
            ExprK::Bin { izq, der, .. } => {
                self.expr(izq);
                self.expr(der);
            }
            ExprK::Field { base, .. } => self.expr(base),
            ExprK::RecordLit { campos, .. } => {
                for (_, x, _) in campos {
                    self.expr(x);
                }
            }
            ExprK::If { cond, then, els } => {
                self.expr(cond);
                self.bloque(then);
                if let Some(b) = els {
                    self.bloque(b);
                }
            }
            ExprK::Match { subj, brazos } => {
                if let Some(l) = subj.con_mut() {
                    self.cambia(l, l.pos);
                    self.lugar(l);
                } else {
                    self.expr(subj);
                }
                for b in brazos {
                    self.locales.push(HashSet::new());
                    self.patron(&b.patron);
                    b.si.iter().for_each(|c| self.expr(c));
                    self.expr(&b.cuerpo);
                    self.locales.pop();
                }
            }
            ExprK::While { cond, cuerpo } => {
                self.expr(cond);
                self.bucles += 1;
                self.bloque(cuerpo);
                self.bucles -= 1;
            }
            ExprK::For { cual, cambia, var, inicio, fin, cuerpo, .. } => {
                if *cambia {
                    self.cambia(inicio, inicio.pos);
                    self.lugar(inicio);
                } else {
                    self.expr(inicio);
                }
                if let Some(f) = fin {
                    self.expr(f);
                }
                self.locales.push(HashSet::new());
                cual.iter().for_each(|v| self.declarar(v));
                self.declarar(var);
                self.bucles += 1;
                self.bloque(cuerpo);
                self.bucles -= 1;
                self.locales.pop();
            }
        }
    }

    fn arg(&mut self, a: &Arg) {
        if a.modo == Modo::Mut {
            self.cambia(&a.expr, a.pos);
            self.lugar(&a.expr);
        } else {
            self.expr(&a.expr);
        }
    }
}

impl Comprobador<'_> {
    /// Las reglas E1201, E1202 y E1204 sobre el cuerpo de un `par for` con variable `var`.
    pub(crate) fn reglas_par(&mut self, var: &str, con: &[(String, Pos)], rango: bool, cuerpo: &Bloque, pos: Pos) {
        if !rango {
            self.err_con("E1202", "par_indice", "par for recorre un rango a..b, para saber qué posición es de cada vuelta", pos,
                         vec![Arreglo::nuevo("usar_rango", "recorre 0..lista.len() y lee lista[i]")]);
        }
        let mut r = Reglas { var, con: con.iter().map(|c| c.0.as_str()).collect(), locales: vec![], errores: vec![], bucles: 0, fuera: vec![] };
        r.bloque(cuerpo);
        let fuera = std::mem::take(&mut r.fuera);
        for (k, (n, npos)) in con.iter().enumerate() {
            if con[..k].iter().any(|c| c.0 == *n) {
                self.err("E0102", "nombre_duplicado", format!("'{n}' está dos veces en with mut"), *npos);
            }
            // Una vista de la lista leería, por otro nombre, lo que escribe otra vuelta.
            let Some(uid) = self.lookup(n).map(|v| v.uid) else { continue };
            for (f, fpos) in &fuera {
                if self.lookup(f).is_some_and(|v| v.origenes.contains(&uid)) {
                    self.err_con("E1202", "par_indice", format!("dentro de par for, '{f}' mira dentro de '{n}', que cambian las otras vueltas"), *fpos,
                                 vec![Arreglo::nuevo("copiar_antes", format!("guarda una copia de '{f}' antes del bucle, con .copy()"))]);
                }
            }
        }
        for (c, t, m, p, a) in r.errores {
            self.err_con(c, t, m, p, a);
        }
    }
}
