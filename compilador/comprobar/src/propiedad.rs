//! Propiedad y préstamos: mover, prestar, asignar y bucles (E0401–E0403, E0501–E0505).

use crate::tipos::*;
use crate::{Comprobador, Var};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Arreglo, Pos};
use std::collections::HashSet;

impl<'a> Comprobador<'a> {
    /// La variable de la que cuelga un lugar (`a.b[i]` → `a`).
    pub(crate) fn root_var(e: &Expr) -> Option<&str> {
        let mut e = e;
        loop {
            match &e.k {
                ExprK::Field { base, .. } | ExprK::Index { base, .. } => e = base,
                ExprK::Var(n) => return Some(n),
                _ => return None,
            }
        }
    }

    fn root_pos(e: &Expr) -> Pos {
        let mut e = e;
        while let ExprK::Field { base, .. } | ExprK::Index { base, .. } = &e.k {
            e = base;
        }
        e.pos
    }

    pub(crate) fn assign_target(&mut self, target: &Expr, pos: Pos) {
        let Some(rv) = Self::root_var(target) else {
            self.err("E0001", "sintaxis", "destino de asignación no válido", pos);
            return;
        };
        let rpos = Self::root_pos(target);
        let Some(v) = self.lookup(rv) else {
            self.err("E0101", "nombre_no_definido", format!("'{rv}' no está definido"), rpos);
            return;
        };
        if !v.mutable {
            let fix = if v.mode == Modo::Own {
                Arreglo::nuevo("declarar_mut", format!("declara 'let mut {}'", v.name))
            } else {
                Arreglo::nuevo("pedir_mut", format!("recibe '{}' como 'mut' en lugar de 'ref'", v.name))
            };
            self.err_con("E0401", "asignacion_inmutable", format!("'{}' no es mutable", v.name), pos, vec![fix]);
        }
        self.check_not_iterated(&v, pos);
        if !matches!(target.k, ExprK::Var(_)) {
            self.check_not_moved(&v, rpos);
            if let ExprK::Index { idx, .. } = &target.k {
                self.expr(idx, false, false);
            }
        }
    }

    /// E0505: lo que un `for` recorre no cambia dentro del bucle, y el origen de una vista viva no cambia ni se
    /// entrega. Devuelve si hubo error.
    pub(crate) fn check_not_iterated(&mut self, v: &Var, pos: Pos) -> bool {
        if self.ctx().recorridas.contains(&v.uid) {
            self.err_con("E0505", "prestamo_solapado", format!("'{}' se está recorriendo con for: no se puede cambiar dentro del bucle", v.name), pos,
                         vec![Arreglo::nuevo("cambiar_despues", "guarda los cambios en otra variable y aplícalos al salir del bucle")]);
            return true;
        }
        self.check_vista_viva(v, pos)
    }

    /// E0505: el origen de una vista que sigue en su ámbito no cambia ni se entrega. Si hay varias, lo dice la primera.
    pub(crate) fn check_vista_viva(&mut self, v: &Var, pos: Pos) -> bool {
        let vista = self.ctx().scopes.iter().flat_map(|s| s.values()).filter(|w| w.vista && w.origenes.contains(&v.uid)).min_by_key(|w| w.uid).map(|w| w.name.clone());
        if let Some(w) = vista {
            self.err_con("E0505", "prestamo_solapado",
                         format!("'{w}' es una vista de '{}' y sigue viva: '{}' no puede cambiar ni entregarse mientras tanto", v.name, v.name), pos,
                         vec![Arreglo::nuevo("copiar", format!("guarda '{w}' con .copy() si tiene que sobrevivir a '{}'", v.name))]);
            return true;
        }
        false
    }

    /// Si `e` es una vista (de `lines`, `split` o `trim`, o una variable que guarda una), las variables de las que
    /// cuelga. Un literal no cuelga de nada: está en memoria estática.
    pub(crate) fn vista_de(&self, e: &Expr) -> Option<Vec<u64>> {
        match &e.k {
            ExprK::Method { recv, nombre, .. } if crate::expr::VISTAS.contains(&nombre.as_str()) => {
                if let Some(o) = self.vista_de(recv) {
                    return Some(o);
                }
                if matches!(recv.k, ExprK::Str(_)) {
                    return Some(vec![]);
                }
                let v = self.lookup(Self::root_var(recv)?)?;
                let mut o = vec![v.uid];
                o.extend(v.origenes.iter().copied());
                Some(o)
            }
            ExprK::Var(n) => self.lookup(n).filter(|v| v.vista).map(|v| v.origenes),
            ExprK::Ref(x) => Some(self.origenes_de(x)),
            // Una función que devuelve con región: lo devuelto cuelga de los argumentos de esa región.
            ExprK::Call { callee, args } => {
                let ExprK::Var(n) = &callee.k else { return None };
                let f = self.fns.get(n)?;
                let r = f.ret_region.as_ref()?;
                let mut o = Vec::new();
                for (p, a) in f.params.iter().zip(args) {
                    if p.region.as_ref() == Some(r) {
                        o.extend(self.origenes_de(&a.expr));
                    }
                }
                Some(o)
            }
            _ => None,
        }
    }

    /// Si guardar la vista `e`, de tipo `t`, es guardar una dirección (ver `Var::puntero`).
    pub(crate) fn es_puntero(&self, e: &Expr, t: &T) -> bool {
        let texto = self.base_of(t).is_some_and(|b| b.name == "Text");
        !texto && match &e.k {
            ExprK::Ref(_) => true,
            ExprK::Var(n) => self.lookup(n).is_some_and(|v| v.puntero),
            ExprK::Call { .. } => true,
            _ => false,
        }
    }

    /// El cuerpo de una función que devuelve con región: su cola se devuelve prestada.
    pub(crate) fn bloque_prestado(&mut self, b: &Bloque) -> (T, bool) {
        self.push();
        let mut div = false;
        for s in &b.stmts {
            if self.stmt(s) {
                div = true;
            }
        }
        let t = b.cola.as_ref().and_then(|c| self.devolver_prestado(c));
        div |= b.cola.as_ref().is_some_and(|c| c.sale());
        self.pop();
        (t, div)
    }

    /// Lo que devuelve una función con región: cada valor posible (por cada rama de `if` y `match`) cuelga de los
    /// parámetros de esa región: `ref lugar`, uno de esos parámetros o una vista suya (E0503 si no).
    pub(crate) fn devolver_prestado(&mut self, e: &Expr) -> T {
        let antes = std::mem::replace(&mut self.ctx().ref_ok, true);
        let t = self.expr(e, false, false);
        self.ctx().ref_ok = antes;
        let mut hojas = Vec::new();
        if !self.ctx().region_mal {
            hojas_de(e, &mut hojas);
        }
        let region = self.ctx().region_params.clone();
        let r = self.ctx().ret_region.clone().unwrap_or_default();
        // Un texto prestado se devuelve como vista, también por ramas; lo demás es un puntero a un lugar, y una rama
        // de `if` o `match` daría un valor, no un lugar.
        let ret = Some(self.ctx().ret.clone());
        let texto = self.base_of(&ret).is_some_and(|b| b.name == "Text");
        if !texto && !e.sale() && matches!(e.k, ExprK::If { .. } | ExprK::Match { .. } | ExprK::Block(_)) {
            self.err_con("E0503", "prestamo_devuelto", "un préstamo se devuelve con 'return' en cada rama, no como valor de un if o un match", e.pos,
                         vec![Arreglo::nuevo("devolver_en_cada_rama", "escribe 'return ...;' dentro de cada rama")]);
            return t;
        }
        for h in hojas {
            let o = match &h.k {
                ExprK::Ref(x) => Some(self.origenes_de(x)),
                ExprK::Var(n) => self.lookup(n).map(|v| if v.vista { v.origenes } else { vec![v.uid] }),
                _ => self.vista_de(h),
            };
            let bien = o.is_some_and(|o| (o.is_empty() && self.vista_de(h).is_some()) || (!o.is_empty() && o.iter().all(|u| region.contains(u) || self.es_vista(*u)) && o.iter().any(|u| region.contains(u))));
            if !bien {
                self.err_con("E0503", "prestamo_devuelto",
                             format!("lo que se devuelve tiene que colgar de un parámetro de la región '{r}"), h.pos,
                             vec![Arreglo::nuevo("prestar_de_la_region", format!("devuelve 'ref' de un parámetro 'ref['{r}]', o recibe éste con esa región"))]);
            }
        }
        t
    }

    fn es_vista(&self, uid: u64) -> bool {
        self.ctx.as_ref().is_some_and(|c| c.scopes.iter().flat_map(|s| s.values()).any(|v| v.uid == uid && v.vista))
    }

    /// Las variables de las que cuelga un lugar o una vista: su raíz y lo que cuelga de ella. Vacío si es temporal.
    pub(crate) fn origenes_de(&self, e: &Expr) -> Vec<u64> {
        if let Some(o) = self.vista_de(e) {
            return o;
        }
        let Some(v) = Self::root_var(e).and_then(|n| self.lookup(n)) else { return vec![] };
        let mut o = vec![v.uid];
        o.extend(v.origenes.iter().copied());
        o
    }

    /// Un campo o un elemento que no se copia, donde se consume. Un campo de un registro propio se mueve (el registro
    /// queda deshecho); de una lista, un préstamo o una vista no se saca nada sin decirlo (E0506).
    pub(crate) fn consumir_lugar(&mut self, e: &Expr) {
        let mut x = e;
        let mut indice = false;
        while let ExprK::Field { base, .. } | ExprK::Index { base, .. } = &x.k {
            indice |= matches!(x.k, ExprK::Index { .. });
            x = base;
        }
        let ExprK::Var(n) = &x.k else {
            if indice {
                self.copia_escondida(e, "de una lista no se saca nada");
            }
            return;
        };
        let Some(v) = self.lookup(n) else { return };
        if indice {
            self.copia_escondida(e, "de una lista no se saca nada");
        } else if v.mode != Modo::Own || v.vista {
            self.copia_escondida(e, &format!("'{}' es un préstamo: lo que tiene dentro no es tuyo", v.name));
        } else {
            self.mover(&v, e.pos, false);
        }
    }

    /// E0506 de un campo o un elemento que se copiaría sin decirlo: se presta con `ref` o se copia con `.copy()`.
    fn copia_escondida(&mut self, e: &Expr, porque: &str) {
        let l = pacto_sintaxis::formato::fmt_expr(e);
        self.err_con("E0506", "copia_escondida", format!("leer '{l}' aquí lo copiaría sin decirlo: {porque}"), e.pos,
                     vec![Arreglo::nuevo("prestar", format!("guárdalo prestado con 'let x = ref {l};' si solo hay que leerlo")),
                          Arreglo::nuevo("copiar", format!("escribe '{l}.copy()' si hace falta una copia propia"))]);
    }

    /// E0506: una vista no se guarda (en un campo, una lista, un parámetro propio o un retorno) sin copiarla.
    pub(crate) fn vista_guardada(&mut self, pos: Pos) {
        self.err_con("E0506", "copia_escondida",
                     "esto es una vista o un préstamo de otra cosa (sin copia): para guardarlo hace falta una copia propia", pos,
                     vec![Arreglo::nuevo("copiar", "escribe .copy() detrás para guardar una copia propia")]);
    }

    /// Los pasos de un lugar desde su variable: `r.a[i].b` da `a`, un índice y `b`.
    fn pasos(e: &Expr) -> Vec<Option<&str>> {
        let (mut e, mut v) = (e, Vec::new());
        loop {
            match &e.k {
                ExprK::Field { base, nombre } => {
                    v.push(Some(nombre.as_str()));
                    e = base;
                }
                ExprK::Index { base, .. } => {
                    v.push(None);
                    e = base;
                }
                _ => break,
            }
        }
        v.reverse();
        v
    }

    /// ¿Seguro que dos lugares de la misma variable no se tocan? Sí si en algún paso van a campos distintos, como
    /// `r.a[i]` y `r.b`. Dos índices pueden ser el mismo.
    fn separados(a: &Expr, b: &Expr) -> bool {
        Self::pasos(a).iter().zip(Self::pasos(b)).any(|(x, y)| matches!((x, y), (Some(x), Some(y)) if *x != y))
    }

    /// E0505: lo prestado con `mut` no va en ningún otro argumento de la misma llamada (ni entero ni una parte).
    pub(crate) fn check_disjoint(&mut self, name: &str, args: &[Arg]) {
        let roots: Vec<Option<&str>> = args.iter().map(|a| Self::root_var(&a.expr)).collect();
        for (j, a) in args.iter().enumerate() {
            let Some(rj) = roots[j] else { continue };
            if (0..j).any(|i| roots[i] == Some(rj) && (args[i].modo == Modo::Mut || a.modo == Modo::Mut) && !Self::separados(&args[i].expr, &a.expr)) {
                self.err_con("E0505", "prestamo_solapado",
                             format!("'{rj}' se presta con 'mut' y va también en otro argumento: '{name}' vería cambiar lo que lee"), a.pos,
                             vec![Arreglo::nuevo("separar_argumentos", format!("pasa en otra variable lo que '{name}' necesite leer de '{rj}'"))]);
            }
        }
    }

    pub(crate) fn check_not_moved(&mut self, v: &Var, pos: Pos) {
        if self.ctx().moved.contains(&v.uid) {
            self.err_con("E0501", "uso_tras_mover", format!("'{}' ya se entregó (se movió) antes y no se puede volver a usar", v.name), pos,
                         vec![Arreglo::nuevo("prestar", format!("pasa 'ref {}' en la llamada anterior si solo había que leerlo", v.name))]);
        }
    }

    pub(crate) fn mover(&mut self, v: &Var, pos: Pos, returning: bool) {
        if self.is_copy(&v.ty) {
            return;
        }
        if v.vista {
            self.vista_guardada(pos);
            return;
        }
        if self.check_vista_viva(v, pos) {
            return;
        }
        if v.mode != Modo::Own {
            let m = v.mode.as_str();
            if returning {
                // Sin arreglo, como el prototipo (f08 da lo mismo en los dos).
                self.err("E0503", "prestamo_devuelto",
                         format!("'{}' es un préstamo: no se puede devolver, solo usar dentro de la función", v.name), pos);
            } else {
                self.err_con("E0502", "mover_prestamo",
                             format!("'{}' es un préstamo ({m}): no se puede entregar; pásalo como '{m} {}'", v.name, v.name), pos,
                             vec![Arreglo::nuevo("pasar_prestado", format!("usa '{m} {}'", v.name))]);
            }
            return;
        }
        // Lo que un `for` recorre no se entrega dentro, aunque sea la última vuelta: su variable aún lo mira.
        if self.ctx().recorridas.contains(&v.uid) {
            self.en_cada_vuelta(v, pos);
        } else if let Some(b) = self.ctx().bucles.last_mut()
            && b.fuera.contains(&v.uid) {
                b.entregadas.push((v.clone(), pos));
            }
        self.ctx().moved.insert(v.uid);
    }

    fn en_cada_vuelta(&mut self, v: &Var, pos: Pos) {
        self.err_con("E0504", "mover_en_bucle",
                     format!("'{}' se entregaría en cada vuelta del bucle; tras la primera ya no existe", v.name), pos,
                     vec![Arreglo::nuevo("prestar", format!("pasa 'ref {}'", v.name))]);
    }

    pub(crate) fn abre_bucle(&mut self) {
        let c = self.ctx();
        let fuera = c.scopes.iter().flat_map(|s| s.values().map(|v| v.uid)).collect();
        c.bucles.push(crate::Bucle { fuera, entregadas: vec![], salen: vec![], siguen: vec![] });
    }

    /// Comprueba el cuerpo del bucle que abrió `abre_bucle`. Entregar algo de fuera solo es un error si después puede
    /// venir otra vuelta: con un `break` o un `return` detrás, no se repite.
    pub(crate) fn loop_body(&mut self, body: &Bloque) {
        let antes = self.ctx().moved.clone();
        let (_, sale) = self.block(body, true, false);
        let c = self.ctx();
        let b = c.bucles.pop().expect("bucle abierto");
        let mut repite: HashSet<u64> = b.siguen.into_iter().flatten().collect();
        if !sale {
            repite.extend(&c.moved);
        }
        c.moved = antes.union(&repite).copied().chain(b.salen.into_iter().flatten()).collect();
        for (v, pos) in b.entregadas {
            if repite.contains(&v.uid) {
                self.en_cada_vuelta(&v, pos);
            } else if let Some(f) = self.ctx().bucles.last_mut()
                && f.fuera.contains(&v.uid) {
                    f.entregadas.push((v, pos));
                }
        }
    }

    pub(crate) fn check_arg(&mut self, a: &Arg, pmode: Modo, ptype: &T, what: &str) -> T {
        if a.modo != pmode {
            let want = match pmode {
                Modo::Own => "sin ref ni mut",
                Modo::Ref => "con 'ref'",
                Modo::Mut => "con 'mut'",
            };
            self.err_con("E0403", "modo_de_paso", format!("{what} se pasa {want}: la llamada debe decir lo mismo que la firma"), a.pos,
                         vec![Arreglo::nuevo("ajustar_llamada", format!("escribe el argumento {want}"))]);
        }
        let t;
        if a.modo != Modo::Own {
            match Self::root_var(&a.expr) {
                // Un literal de texto se presta para leer: está en memoria estática y no es de nadie.
                None if a.modo == Modo::Ref && matches!(a.expr.k, ExprK::Str(_)) => {
                    t = self.expr(&a.expr, false, false);
                }
                None => {
                    self.err_con("E0403", "modo_de_paso", "solo se presta una variable o una parte de ella", a.pos,
                                 vec![Arreglo::nuevo("guardar_en_variable", "guárdalo antes en una variable: let t = …;")]);
                    t = self.expr(&a.expr, false, false);
                }
                Some(rv) => {
                    t = self.expr(&a.expr, false, false);
                    if let Some(v) = self.lookup(rv)
                        && a.modo == Modo::Mut {
                            if !v.mutable {
                                self.err_con("E0402", "prestamo_mut", format!("'{}' no es mutable: no se puede prestar con 'mut'", v.name), a.pos,
                                             vec![Arreglo::nuevo("declarar_mut", format!("declara 'let mut {}'", v.name))]);
                            }
                            self.check_not_iterated(&v, a.pos);
                        }
                }
            }
        } else {
            t = self.expr(&a.expr, pmode == Modo::Own, false);
        }
        self.expect_type(ptype, &t, a.pos, what);
        self.literales(&a.expr, ptype, false);
        t
    }
}

/// Los valores que puede dar una expresión: las colas de las ramas de `if`, `match` y bloques.
fn hojas_de<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.k {
        ExprK::If { then, els, .. } => {
            if let Some(c) = &then.cola {
                hojas_de(c, out);
            }
            if let Some(c) = els.as_ref().and_then(|b| b.cola.as_ref()) {
                hojas_de(c, out);
            }
        }
        ExprK::Match { brazos, .. } => brazos.iter().for_each(|b| hojas_de(&b.cuerpo, out)),
        ExprK::Block(b) => {
            if let Some(c) = &b.cola {
                hojas_de(c, out);
            }
        }
        _ => out.push(e),
    }
}
