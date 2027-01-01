//! Las copias que no hacen falta (W0205). Se quita una y se comprueba otra vez la función: si sigue sin errores, sobraba, y las
//! demás se prueban ya sin ella. La de un `let n = c.nombre.copy();` se prueba también con `ref c.nombre`. Así lo decide quien sabe qué se puede entregar, prestar o mirar, y no unas reglas aparte.
//! Lo mismo, en `copias_de_mas`, de `propio/comprobador.pacto`.

use crate::*;

/// Pasa por todas las expresiones de un bloque: por las de dentro, antes que por la que las lleva. A `haz` le dice también si es
/// lo que vale un `let` que podría llevar `ref`.
fn bloque(b: &mut Bloque, haz: &mut dyn FnMut(&mut Expr, bool)) {
    for s in &mut b.stmts {
        match s {
            Stmt::Let { valor, mutable: false, ann, .. } if ann.get().is_none() => cada(valor, true, haz),
            Stmt::Let { valor: e, .. } | Stmt::Abre { valor: e, .. } | Stmt::Alias { lugar: e, .. } | Stmt::Return { valor: Some(e), .. } | Stmt::Expr { expr: e, .. } => {
                expr(e, haz);
            }
            Stmt::Assign { destino, valor, .. } => {
                expr(destino, haz);
                expr(valor, haz);
            }
            Stmt::Return { valor: None, .. } | Stmt::Sale { .. } => {}
        }
    }
    if let Some(c) = &mut b.cola {
        expr(c, haz);
    }
}

fn expr(e: &mut Expr, haz: &mut dyn FnMut(&mut Expr, bool)) {
    cada(e, false, haz);
}

fn cada(e: &mut Expr, de_let: bool, haz: &mut dyn FnMut(&mut Expr, bool)) {
    match &mut e.k {
        ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_) | ExprK::Bool(_) | ExprK::Unit | ExprK::Extremo | ExprK::Var(_) | ExprK::Cte { .. } => {}
        ExprK::Old { expr: x, .. } | ExprK::Unary { expr: x, .. } | ExprK::Ref(x) | ExprK::Try(x) | ExprK::Field { base: x, .. } => expr(x, haz),
        ExprK::List(l) => l.iter_mut().for_each(|x| expr(x, haz)),
        ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => bloque(b, haz),
        ExprK::Bin { izq: a, der: b, .. } | ExprK::Index { base: a, idx: b } => {
            expr(a, haz);
            expr(b, haz);
        }
        ExprK::RecordLit { campos, .. } => campos.iter_mut().for_each(|c| expr(&mut c.1, haz)),
        ExprK::Call { callee: x, args } | ExprK::Method { recv: x, args, .. } => {
            expr(x, haz);
            args.iter_mut().for_each(|a| expr(&mut a.expr, haz));
        }
        ExprK::If { cond, then, els } => {
            expr(cond, haz);
            bloque(then, haz);
            els.iter_mut().for_each(|b| bloque(b, haz));
        }
        ExprK::Match { subj, brazos } => {
            expr(subj, haz);
            brazos.iter_mut().for_each(|b| {
                b.si.iter_mut().for_each(|c| expr(c, haz));
                expr(&mut b.cuerpo, haz);
            });
        }
        ExprK::While { cond, cuerpo } => {
            expr(cond, haz);
            bloque(cuerpo, haz);
        }
        ExprK::For { inicio, fin, paso, cuerpo, .. } => {
            expr(inicio, haz);
            fin.iter_mut().chain(paso).for_each(|x| expr(x, haz));
            bloque(cuerpo, haz);
        }
    }
    haz(e, de_let);
}

fn es_copia(e: &Expr) -> bool {
    matches!(&e.k, ExprK::Method { nombre, args, .. } if nombre == "copy" && args.is_empty())
}

impl Comprobador<'_> {
    /// `f` ya está comprobada, y no tiene errores.
    pub(crate) fn copias_de_mas(&mut self, f: &Funcion) {
        let mut sin = f.clone();
        let mut copias: Vec<(Pos, bool)> = vec![];
        bloque(&mut sin.cuerpo, &mut |e, de_let| {
            // En `x += y`, el lugar está dos veces.
            if es_copia(e) && !copias.contains(&(e.pos, de_let)) {
                copias.push((e.pos, de_let));
            }
        });
        if copias.is_empty() {
            return;
        }
        // Lo que se apunta al probar no es del programa.
        let descartados = std::mem::take(&mut self.descartados);
        for (pos, de_let) in copias {
            let (mensaje, arreglo) = if let Some(p) = self.sin_copia(&sin, pos, false) {
                sin = p;
                ("esta copia no hace falta: sin ella, la función también vale", Arreglo::nuevo("quitar_copia", "quita '.copy()'"))
            } else if de_let && let Some(p) = self.sin_copia(&sin, pos, true) {
                sin = p;
                ("esta copia no hace falta: basta con verlo donde está", Arreglo::nuevo("ver_con_ref", "quita '.copy()' y pon 'ref' delante"))
            } else {
                continue;
            };
            let d = self.diag("W0205", "copia_de_mas", mensaje.into(), pos, vec![arreglo]);
            self.avisos.push(d);
        }
        self.descartados = descartados;
    }

    /// La función sin la copia que hay en `pos`, o con un `ref` en su lugar, si así tampoco tiene errores.
    fn sin_copia(&mut self, f: &Funcion, pos: Pos, con_ref: bool) -> Option<Funcion> {
        let mut prueba = f.clone();
        bloque(&mut prueba.cuerpo, &mut |e, _| {
            if e.pos == pos && es_copia(e) && let ExprK::Method { recv, .. } = std::mem::replace(&mut e.k, ExprK::Unit) {
                if con_ref {
                    e.k = ExprK::Ref(recv);
                } else {
                    *e = *recv;
                }
            }
        });
        let (errores, avisos) = (self.errores.len(), self.avisos.len());
        let ctx = self.ctx.replace(FnCtx::new(&f.nombre, &f.efectos, from_node(&f.ret)));
        self.tope = Some(errores);
        self.check_cuerpo(&prueba, errores);
        self.tope = None;
        self.ctx = ctx;
        let vale = self.errores.len() == errores;
        self.errores.truncate(errores);
        self.avisos.truncate(avisos);
        vale.then_some(prueba)
    }
}
