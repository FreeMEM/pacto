//! Propiedad y préstamos: mover, prestar, asignar y bucles (E0401–E0403, E0501–E0505).

use crate::expr::elem;
use crate::tipos::*;
use crate::{Comprobador, Usos, Var};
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

    /// La constante de la que es parte un lugar.
    pub(crate) fn root_cte(e: &Expr) -> Option<&str> {
        match &e.k {
            ExprK::Field { base, .. } | ExprK::Index { base, .. } => Self::root_cte(base),
            ExprK::Cte { nombre, .. } => Some(nombre),
            _ => None,
        }
    }

    pub(crate) fn root_pos(e: &Expr) -> Pos {
        let mut e = e;
        while let ExprK::Field { base, .. } | ExprK::Index { base, .. } = &e.k {
            e = base;
        }
        e.pos
    }

    /// Comprueba un destino. Da lo que cambian o entregan sus índices, y su tipo.
    /// Con `a_medias`, los índices ya se miran en el valor, que es donde se calculan.
    pub(crate) fn assign_target(&mut self, target: &Expr, a_medias: bool, pos: Pos) -> (Vec<u64>, T) {
        let Some(rv) = Self::root_var(target) else {
            self.err("E0001", "sintaxis", "destino de asignación no válido", pos);
            return (vec![], None);
        };
        let rpos = Self::root_pos(target);
        let Some(v) = self.lookup(rv) else {
            self.err_con("E0101", "nombre_no_definido", format!("'{rv}' no está definido"), rpos, self.otro_valor(rv, rpos));
            return (vec![], None);
        };
        if !v.mutable {
            let arreglos = self.para_cambiar(&v);
            self.err_con("E0401", "asignacion_inmutable", format!("'{}' no es mutable", v.name), pos, arreglos);
        }
        self.check_not_iterated(&v, target, pos);
        let n = self.ctx().cambiadas.len();
        if !a_medias && !matches!(target.k, ExprK::Var(_)) {
            self.check_not_moved(&v, rpos);
        }
        let t = self.sitio(target, a_medias);
        (self.ctx().cambiadas.split_off(n), t)
    }

    /// El tipo de un destino. Sus índices se comprueban de dentro afuera.
    fn sitio(&mut self, e: &Expr, a_medias: bool) -> T {
        match &e.k {
            ExprK::Var(n) => self.lookup(n)?.ty,
            ExprK::Field { base, nombre } => {
                let t = self.sitio(base, a_medias);
                self.campo_de(&t, nombre, e.pos)
            }
            ExprK::Index { base, idx } => {
                let t = self.sitio(base, a_medias);
                if a_medias { elem(&self.base_of(&t)) } else { self.elemento_de(base, &t, idx, e.pos) }
            }
            _ => None,
        }
    }

    // --- el orden de una expresión ---
    //
    // Las partes de una expresión se calculan en orden, y lo que da una puede ser un sitio de una variable que se lee al
    // final: hasta entonces, las demás no pueden cambiar ni entregar esa variable.

    /// Las variables que mira el valor de una expresión ya comprobada. Ninguna, si es suyo.
    pub(crate) fn lo_que_mira(&self, e: &Expr) -> Vec<u64> {
        let miran = &self.ctx.as_ref().expect("función").miran;
        let cola = |b: &Bloque| b.cola.as_ref().and_then(|c| miran.get(&c.pos)).cloned().unwrap_or_default();
        match &e.k {
            ExprK::Var(n) => match self.lookup(n) {
                Some(v) => std::iter::once(v.uid).chain(v.origenes).collect(),
                None => vec![],
            },
            ExprK::Field { base, .. } | ExprK::Index { base, .. } => self.lo_que_mira(base),
            ExprK::Method { recv, nombre, .. } if crate::expr::VISTAS.contains(&nombre.as_str()) => self.lo_que_mira(recv),
            ExprK::Call { args, .. } if self.vista_de(e).is_some() => args.iter().flat_map(|a| self.lo_que_mira(&a.expr)).collect(),
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => cola(b),
            ExprK::If { then, els, .. } => cola(then).into_iter().chain(els.iter().flat_map(cola)).collect(),
            ExprK::Match { brazos, .. } => brazos.iter().filter_map(|b| miran.get(&b.cuerpo.pos)).flatten().copied().collect(),
            _ => vec![],
        }
    }

    /// Antes de cerrar un bloque o un brazo: lo que mira su valor, de lo que sigue viéndose fuera.
    pub(crate) fn apunta_lo_que_mira(&mut self, e: &Expr) {
        let mut mira = self.lo_que_mira(e);
        let c = self.ctx();
        let suyas: Vec<u64> = c.scopes.last().unwrap().values().map(|v| v.uid).collect();
        mira.retain(|u| !suyas.contains(u));
        if !mira.is_empty() {
            c.miran.insert(e.pos, mira);
        }
    }

    /// Una parte de una expresión ya está calculada: lo que mira no cambia hasta que se quite de `miradas`.
    pub(crate) fn mira(&mut self, e: &Expr) {
        let suyas = self.partes_que_mira(e);
        self.ctx().miradas.extend(suyas);
    }

    /// Lo que mira el valor de una expresión, con qué parte de cada variable.
    pub(crate) fn partes_que_mira(&self, e: &Expr) -> Vec<crate::Mirada> {
        let mut da = self.sitios_de(e);
        for uid in self.lo_que_mira(e) {
            if !da.iter().any(|m| m.uid == uid) {
                da.push(crate::Mirada { uid, pasos: vec![] });
            }
        }
        da
    }

    /// Lo mismo, de un valor de tipo `t`: el de uno que se copia solo ya está leído.
    pub(crate) fn mira_valor(&mut self, e: &Expr, t: &T) {
        if !self.is_copy(t) {
            self.mira(e);
        }
    }

    pub(crate) fn cambia_a_medias(&mut self, uid: u64, pos: Pos) {
        let Some(n) = self.ctx().scopes.iter().flat_map(|s| s.values()).find(|v| v.uid == uid).map(|v| v.name.clone()) else { return };
        self.err_con("E0505", "prestamo_solapado",
                     format!("'{n}' se usa en otra parte de esta misma expresión, que aún no ha acabado: no puede cambiar ni entregarse en medio"), pos,
                     vec![Arreglo::nuevo("separar", format!("guarda antes en una variable lo que cambia o entrega '{n}'"))]);
    }

    /// E0505: lo que un `for` recorre no cambia dentro del bucle, y el origen de una vista viva no cambia ni se
    /// entrega; tampoco lo que mira otra parte de la misma expresión.
    /// `lugar`: lo que cambia de `v`.
    pub(crate) fn check_not_iterated(&mut self, v: &Var, lugar: &Expr, pos: Pos) {
        let n = self.ctx().miradas.len();
        self.check_cambia(v, lugar, pos, n);
    }

    /// Lo mismo, sin mirar más que las primeras `n` miradas.
    fn check_cambia(&mut self, v: &Var, lugar: &Expr, pos: Pos, n: usize) {
        self.ctx().cambiadas.push(v.uid);
        if self.toca_prestada(lugar) {
            return;
        }
        if self.ctx().solo_mira.is_some_and(|u| v.uid <= u) {
            self.err_con("E0505", "prestamo_solapado", format!("la condición de un caso solo mira: no puede cambiar '{}'", v.name), pos,
                         vec![Arreglo::nuevo("cambiar_despues", "cámbialo en lo que hace el caso, o antes del match")]);
            return;
        }
        let suyos = Self::pasos(lugar);
        if self.ctx().recorridas.iter().any(|m| m.uid == v.uid && m.toca(&suyos)) {
            self.err_con("E0505", "prestamo_solapado", format!("'{}' se está recorriendo con for: no se puede cambiar dentro del bucle", v.name), pos,
                         vec![Arreglo::nuevo("cambiar_despues", "guarda los cambios en otra variable y aplícalos al salir del bucle")]);
        } else if !self.check_vista_viva(v, &suyos, pos) && self.ctx().miradas[..n].iter().any(|m| m.uid == v.uid && m.toca(&suyos)) {
            self.cambia_a_medias(v.uid, pos);
        }
    }

    /// E0505: lo que recorre un `for mut`, o el lugar de un `let v = mut lugar`, solo se toca por su variable, ni para
    /// leerlo. Otro campo del mismo registro, sí.
    pub(crate) fn toca_prestada(&mut self, e: &Expr) -> bool {
        if self.ctx().prestadas.is_empty() {
            return false;
        }
        let Some(v) = Self::root_var(e).and_then(|n| self.lookup(n)) else { return false };
        let suyos = Self::pasos(e);
        let c = self.ctx();
        let mira = |p: &&crate::Prestada| p.uid == v.uid && !Self::van_aparte(p.pasos.iter().map(|x| x.as_deref()), &suyos) && c.sigue(p);
        let Some((por, bucle)) = c.prestadas.iter().find(mira).map(|p| (p.por.clone(), p.suya == 0)) else {
            return false;
        };
        let pos = Self::root_pos(e);
        if !self.errores.iter().any(|d| d.codigo == "E0505" && d.pos == pos) {
            let (m, a) = if bucle {
                (format!("lo que recorre este 'for mut' solo se toca por '{por}' hasta que acabe, y aquí se llega por '{}'", v.name),
                 Arreglo::nuevo("guardar_antes", format!("usa '{por}', o guarda antes del bucle lo que haga falta de '{}'", v.name)))
            } else {
                (format!("esto es de '{por}' hasta la última vez que se usa: antes solo se toca por '{por}', y aquí se llega por '{}'", v.name),
                 Arreglo::nuevo("usar_la_variable", format!("usa '{por}', o haz esto cuando '{por}' ya no haga falta")))
            };
            self.err_con("E0505", "prestamo_solapado", m, pos, vec![a]);
        }
        true
    }

    /// Lo que va a recorrer un `for mut`, o el lugar de un `let v = mut lugar` o de un `match mut lugar`: algo que se puede
    /// cambiar, sin condiciones y que nadie más mira. `como`: cómo se escribe.
    pub(crate) fn se_presta_con_mut(&mut self, e: &Expr, como: &str) {
        let es_let = como == "let … = mut";
        let Some(v) = Self::root_var(e).and_then(|n| self.lookup(n)) else {
            self.err_con("E0403", "modo_de_paso", format!("'{como}' lleva una variable o una parte de ella"), e.pos,
                         vec![Arreglo::nuevo("guardar_en_variable", "guárdalo antes en una variable: let mut l = …;")]);
            return;
        };
        if !v.mutable {
            let arreglos = self.para_cambiar(&v);
            self.err_con("E0402", "prestamo_mut", format!("'{}' no es mutable: no vale con '{como}'", v.name), e.pos, arreglos);
        }
        self.check_not_iterated(&v, e, e.pos);
        // La condición de eso, o la de lo que lo lleva, se miraría a medio cambiar.
        // En un `let v = mut lugar`, la del lugar mismo se mira en cada cambio, como la de un parámetro.
        let mut x = e;
        loop {
            let t = self.sitio(x, true);
            if (!es_let || !std::ptr::eq(x, e)) && self.base_of(&t) != t {
                self.err_con("E0707", "tipos_incompatibles",
                             format!("'{como}' no entra en lo que tiene una condición, y '{}' es {}", pacto_sintaxis::formato::fmt_expr(x), rep(&t)), e.pos,
                             vec![Arreglo::nuevo("sitio_entero", "escribe el sitio entero cada vez: así se mira en cada cambio")]);
                return;
            }
            match &x.k {
                ExprK::Field { base, .. } | ExprK::Index { base, .. } => x = base,
                _ => return,
            }
        }
    }

    /// Lo que acaba de ligar un patrón en un `match mut lugar` es una parte de ese lugar.
    pub(crate) fn presta_dentro(&mut self, lugar: &Expr) {
        let mut son = vec![];
        for v in self.ctx().scopes.last_mut().unwrap().values_mut() {
            v.mutable = true;
            v.mode = Modo::Mut;
            son.push((v.uid, v.name.clone()));
        }
        son.sort();
        for (uid, nombre) in son {
            self.presta_a(lugar, &nombre, uid);
        }
    }

    pub(crate) fn presta_a(&mut self, e: &Expr, por: &str, suya: u64) {
        if let Some(v) = Self::root_var(e).and_then(|n| self.lookup(n)) {
            let pasos = Self::pasos(e).into_iter().map(|p| p.map(str::to_string)).collect();
            let hondo = self.ctx().scopes.len();
            self.ctx().prestadas.push(crate::Prestada { uid: v.uid, pasos, por: por.into(), suya, hondo });
        }
    }

    // --- hasta cuándo vive una vista ---
    //
    // Hasta lo último que la nombra: detrás, lo que mira puede cambiar. Si lo último es un `if` o un `match`, cada rama va por
    // su lado, y en la que no la nombra ya no está. En un bucle no: la puede nombrar la vuelta siguiente. Lo mismo, el `v` de
    // un `let v = mut lugar`.

    /// Empieza un bloque. De las de fuera, algunas puede que solo las nombre él.
    pub(crate) fn abre_usos(&mut self, b: &Bloque) -> Usos {
        let suyas = self.coge_acaban(std::ptr::from_ref(b) as usize);
        let mut usos = Usos { son: vec![], de_fuera: suyas.iter().map(|s| s.0).collect() };
        for (uid, nombre) in suyas {
            self.apunta_uso(&mut usos, b, 0, uid, nombre);
        }
        usos
    }

    /// Las que solo puede nombrar ya lo que está en ese sitio del árbol.
    pub(crate) fn coge_acaban(&mut self, donde: usize) -> Vec<(u64, String)> {
        let c = self.ctx();
        if c.acaban.0 == donde { std::mem::take(&mut c.acaban.1) } else { vec![] }
    }

    fn apunta_uso(&mut self, usos: &mut Usos, b: &Bloque, desde: usize, uid: u64, nombre: String) {
        let Some((k, pos)) = crate::modelo::ultima(&b.stmts[desde..], b.cola.as_deref(), &nombre) else {
            self.ctx().acabadas.insert(uid);
            return;
        };
        self.ctx().usadas.insert(uid, pos);
        usos.son.push((uid, nombre, desde + k));
    }

    /// Detrás de la sentencia `k`: si guarda una vista, hasta cuándo vive.
    pub(crate) fn estrena(&mut self, usos: &mut Usos, b: &Bloque, k: usize) {
        let (Stmt::Let { nombre, .. } | Stmt::Alias { nombre, .. }) = &b.stmts[k] else { return };
        let c = self.ctx();
        let suya = c.scopes.last().and_then(|s| s.get(nombre)).filter(|v| v.vista || c.prestadas.iter().any(|p| p.suya == v.uid)).map(|v| v.uid);
        if let Some(uid) = suya {
            self.apunta_uso(usos, b, k + 1, uid, nombre.clone());
        }
    }

    /// Antes de la sentencia `k`, o de lo que vale el bloque: se acaban las que ya no nombra nada desde ahí.
    pub(crate) fn llega_a(&mut self, usos: &mut Usos, b: &Bloque, k: usize) {
        if usos.son.is_empty() {
            return;
        }
        let c = self.ctx();
        usos.son.retain(|(uid, _, hasta)| *hasta >= k || !c.acabadas.insert(*uid));
        // Lo que se asigna se calcula antes que los índices del destino.
        let (e, luego) = match b.stmts.get(k) {
            Some(Stmt::Expr { expr: e, .. } | Stmt::Let { valor: e, .. } | Stmt::Return { valor: Some(e), .. }) => (e, None),
            Some(Stmt::Assign { destino, valor, .. }) => (valor, Some(destino)),
            Some(_) => return,
            None => match &b.cola {
                Some(c) => (&**c, None),
                None => return,
            },
        };
        let aqui = usos.son.iter().filter(|(_, n, hasta)| *hasta == k && !luego.is_some_and(|d| crate::modelo::nombra(&[], Some(d), n)));
        let suyas = aqui.map(|(uid, n, _)| (*uid, n.clone())).collect();
        c.acaban = (std::ptr::from_ref(e) as usize, suyas);
    }

    /// Antes de lo que hace un caso: se acaban las que no nombra, de las de fuera y de las que liga él.
    pub(crate) fn llega_al_caso(&mut self, acaban: &[(u64, String)], e: &Expr) {
        let c = self.ctx();
        let suyas = c.scopes.last().unwrap().values().filter(|v| v.vista || c.prestadas.iter().any(|p| p.suya == v.uid)).map(|v| (v.uid, v.name.clone()));
        let mut quedan: Vec<(u64, String)> = acaban.iter().cloned().chain(suyas).collect();
        quedan.retain(|(uid, n)| match crate::modelo::ultima(&[], Some(e), n) {
            Some((_, pos)) => {
                c.usadas.insert(*uid, pos);
                true
            }
            None => {
                c.acabadas.insert(*uid);
                false
            }
        });
        c.acaban = (std::ptr::from_ref(e) as usize, quedan);
    }

    /// Detrás de una rama: en las demás, las de fuera siguen.
    pub(crate) fn vuelven(&mut self, suyas: &[u64]) {
        let c = self.ctx();
        suyas.iter().for_each(|u| {
            c.acabadas.remove(u);
        });
    }

    /// E0505: lo que mira una vista que aún se usa no cambia ni se entrega. Si hay varias, lo dice la primera.
    /// `suyos`: los pasos hasta lo que cambia de `v`.
    pub(crate) fn check_vista_viva(&mut self, v: &Var, suyos: &[Option<&str>], pos: Pos) -> bool {
        let c = self.ctx();
        let mira = |w: &&Var| {
            let mut partes = w.sitios.iter().filter(|m| m.uid == v.uid).peekable();
            w.vista && w.origenes.contains(&v.uid) && !c.acabadas.contains(&w.uid) && (partes.peek().is_none() || partes.any(|m| m.toca(suyos)))
        };
        let vista = c.scopes.iter().flat_map(|s| s.values()).filter(mira).min_by_key(|w| w.uid)
            .map(|w| (w.name.clone(), c.usadas.get(&w.uid).map(|p| p.linea).filter(|l| *l > pos.linea)));
        if let Some((w, luego)) = vista {
            let n = &v.name;
            let como = match luego {
                Some(l) => format!("'{w}' es una vista de '{n}' y se usa después, en la línea {l}: '{n}' no puede cambiar ni entregarse antes"),
                None => format!("'{w}' es una vista de '{n}' y sigue viva: '{n}' no puede cambiar ni entregarse mientras tanto"),
            };
            self.err_con("E0505", "prestamo_solapado", como, pos,
                         vec![Arreglo::nuevo("copiar", format!("guarda '{w}' con .copy() si tiene que sobrevivir a '{}'", v.name))]);
            return true;
        }
        false
    }

    /// Si `e` es una vista (de `lines`, `split` o `trim`, o una variable que guarda una), las variables de las que
    /// cuelga. Un literal no cuelga de nada: está en memoria estática.
    pub(crate) fn vista_de(&self, e: &Expr) -> Option<Vec<u64>> {
        match &e.k {
            _ if e.es_fija() => Some(vec![]),
            ExprK::Method { recv, nombre, .. } if crate::expr::VISTAS.contains(&nombre.as_str()) => {
                if let Some(o) = self.vista_de(recv) {
                    return Some(o);
                }
                if matches!(recv.escrito().k, ExprK::Str(_)) {
                    return Some(vec![]);
                }
                let v = self.lookup(Self::root_var(recv)?)?;
                let mut o = vec![v.uid];
                o.extend(v.origenes.iter().copied());
                Some(o)
            }
            // De la que se puede sacar de un `match` también se cuelga: no se entrega mientras la miren.
            ExprK::Var(n) => self.lookup(n).filter(|v| v.vista).map(|v| if v.saca.is_some() { std::iter::once(v.uid).chain(v.origenes).collect() } else { v.origenes }),
            ExprK::Ref(x) => Some(self.origenes_de(x)),
            // Una función que devuelve con región: lo devuelto cuelga de los argumentos de esa región.
            ExprK::Call { .. } => Some(self.args_de_la_region(e)?.into_iter().flat_map(|a| self.origenes_de(a)).collect()),
            _ => None,
        }
    }

    /// Los argumentos de los que cuelga lo que da una llamada, si devuelve con región.
    fn args_de_la_region<'x>(&self, e: &'x Expr) -> Option<Vec<&'x Expr>> {
        let ExprK::Call { callee, args } = &e.k else { return None };
        let ExprK::Var(n) = &callee.k else { return None };
        let f = self.fns.get(n)?;
        let r = f.ret_region.as_ref()?;
        Some(f.params.iter().zip(args).filter(|(p, _)| p.region.as_ref() == Some(r)).map(|(_, a)| &a.expr).collect())
    }

    /// Qué parte mira un lugar o una vista de cada variable de la que cuelga. De las que faltan, toda.
    pub(crate) fn sitios_de(&self, e: &Expr) -> Vec<crate::Mirada> {
        match &e.k {
            ExprK::Ref(x) => self.sitios_de(x),
            ExprK::Method { recv, nombre, .. } if crate::expr::VISTAS.contains(&nombre.as_str()) => self.sitios_de(recv),
            ExprK::Call { .. } => self.args_de_la_region(e).into_iter().flatten().flat_map(|a| self.partes_que_mira(a)).collect(),
            ExprK::Field { base, .. } | ExprK::Index { base, .. } if Self::root_var(e).is_none() => self.sitios_de(base),
            _ => {
                let Some(v) = Self::root_var(e).and_then(|n| self.lookup(n)) else { return vec![] };
                let mut da = vec![Self::mirada(&v, e)];
                da.extend(v.sitios);
                da
            }
        }
    }

    /// El lugar `e`, que empieza en `v`.
    pub(crate) fn mirada(v: &Var, e: &Expr) -> crate::Mirada {
        crate::Mirada { uid: v.uid, pasos: Self::pasos(e).into_iter().map(|p| p.map(str::to_string)).collect() }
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
        self.por_partes(b, |c, x| c.devolver_prestado(x))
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
            } else if x.es_fija() {
                self.copia_escondida(e, "una constante no se entrega");
            }
            return;
        };
        let Some(v) = self.lookup(n) else { return };
        if indice {
            self.copia_escondida(e, "de una lista no se saca nada");
        } else if v.mode != Modo::Own || (v.vista && v.saca.is_none()) {
            self.copia_escondida(e, &format!("'{}' es un préstamo: lo que tiene dentro no es tuyo", v.name));
        } else {
            self.mover(&v, e.pos, false);
        }
    }

    /// E0506 de un campo o un elemento que se copiaría sin decirlo: se presta con `ref` o se copia con `.copy()`.
    pub(crate) fn copia_escondida(&mut self, e: &Expr, porque: &str) {
        let l = pacto_sintaxis::formato::fmt_expr(e);
        self.err_con("E0506", "copia_escondida", format!("leer '{l}' aquí lo copiaría sin decirlo: {porque}"), e.pos,
                     vec![Arreglo::nuevo("prestar", format!("guárdalo prestado con 'let x = ref {l};' si solo hay que leerlo")),
                          Arreglo::nuevo("copiar", format!("escribe '{l}.copy()' si hace falta una copia propia"))]);
    }

    /// E0506: una vista no se guarda (en un campo, una lista, un parámetro propio o un retorno) sin copiarla.
    pub(crate) fn vista_guardada(&mut self, pos: Pos) {
        self.vista_guardada_con(pos, None);
    }

    fn vista_guardada_con(&mut self, pos: Pos, otro: Option<Arreglo>) {
        self.err_con("E0506", "copia_escondida",
                     "esto es una vista o un préstamo de otra cosa (sin copia): para guardarlo hace falta una copia propia", pos,
                     std::iter::once(Arreglo::nuevo("copiar", "escribe .copy() detrás para guardar una copia propia")).chain(otro).collect());
    }

    // --- sacar lo que lleva dentro una variable ---
    //
    // En un `match t`, lo que liga un brazo mira dentro de `t`. Si `t` es propia y el brazo entrega algo de lo que liga, el brazo
    // se queda `t` al empezar: lo que liga pasa a ser suyo, y lo demás se suelta. Por eso el brazo no puede nombrarla, y detrás
    // está entregada. Los otros brazos siguen mirando.

    /// La variable que se quedaría un brazo de un `match` sobre `e`: una propia, o la de la que `e` es un campo. También una que se
    /// puede sacar de otro `match`.
    pub(crate) fn se_puede_sacar(&mut self, e: &Expr) -> Option<Var> {
        let mut x = e;
        while let ExprK::Field { base, .. } = &x.k {
            x = base;
        }
        let ExprK::Var(n) = &x.k else { return None };
        if self.ctx().in_contract {
            return None;
        }
        self.lookup(n).filter(|v| v.mode == Modo::Own && (!v.vista || v.saca.is_some()))
    }

    pub(crate) fn abre_brazo(&mut self) -> usize {
        let c = self.ctx();
        let (salen, siguen) = c.bucles.last().map_or((0, 0), |b| (b.salen.len(), b.siguen.len()));
        c.abiertos.push(crate::Abierto { tomado: None, salen, siguen });
        c.abiertos.len() - 1
    }

    /// Detrás de un brazo: si ha entregado algo de lo que liga, `v` está entregada desde que empezó.
    pub(crate) fn cierra_brazo(&mut self, v: &Var, b: &Brazo) {
        let suyo = self.ctx().abiertos.pop().expect("brazo abierto");
        let Some(pos) = suyo.tomado else { return };
        let nombra = match &b.cuerpo.k {
            ExprK::Block(x) => crate::modelo::nombra(&x.stmts, x.cola.as_deref(), &v.name),
            _ => crate::modelo::nombra(&[], Some(&b.cuerpo), &v.name),
        };
        if nombra && !b.patron.liga(&v.name) {
            let n = &v.name;
            self.vista_guardada_con(pos, Some(Arreglo::nuevo("sacar", format!("o no nombres '{n}' en este caso: así sale de '{n}' sin copiarlo"))));
            return;
        }
        self.mover(v, pos, false);
        self.ctx().sacadas.insert(v.uid);
        // De un `break` o un `continue` del brazo se sale con ella ya entregada.
        if let Some(b) = self.ctx().bucles.last_mut() {
            b.salen[suyo.salen..].iter_mut().chain(&mut b.siguen[suyo.siguen..]).for_each(|s| {
                s.insert(v.uid);
            });
        }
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
    pub(crate) fn separados(a: &Expr, b: &Expr) -> bool {
        Self::van_aparte(Self::pasos(a).into_iter(), &Self::pasos(b))
    }

    pub(crate) fn van_aparte<'x>(a: impl Iterator<Item = Option<&'x str>>, b: &[Option<&str>]) -> bool {
        a.zip(b).any(|(x, y)| matches!((x, y), (Some(x), Some(y)) if x != *y))
    }

    /// E0505: lo prestado con `mut` no va en ningún otro argumento de la misma llamada (ni entero ni una parte), salvo si ese
    /// otro se copia solo: ya está leído cuando empieza la llamada. `tipos`: los de los argumentos.
    pub(crate) fn check_disjoint(&mut self, name: &str, args: &[Arg], tipos: &[T]) {
        let roots: Vec<Option<&str>> = args.iter().map(|a| Self::root_var(&a.expr)).collect();
        for (j, a) in args.iter().enumerate() {
            let Some(rj) = roots[j] else {
                self.check_mira_lo_que_cambia(name, args, j);
                continue;
            };
            if self.ya_leido(a, tipos.get(j)) {
                continue;
            }
            // Lo que se entrega ya se ha dicho al entregarlo.
            if a.modo == Modo::Own && self.errores.iter().any(|d| d.codigo == "E0505" && d.pos == a.expr.pos) {
                continue;
            }
            if (0..j).any(|i| roots[i] == Some(rj) && !self.ya_leido(&args[i], tipos.get(i)) && (args[i].modo == Modo::Mut || a.modo == Modo::Mut) && !Self::separados(&args[i].expr, &a.expr)) {
                self.err_con("E0505", "prestamo_solapado",
                             format!("'{rj}' se presta con 'mut' y va también en otro argumento: '{name}' vería cambiar lo que lee"), a.pos,
                             vec![Arreglo::nuevo("separar_argumentos", format!("pasa en otra variable lo que '{name}' necesite leer de '{rj}'"))]);
            }
        }
    }

    /// Lo mismo, si el argumento `j` no es una variable pero mira dentro de una: `f(mut t, ref t.trim())`.
    fn check_mira_lo_que_cambia(&mut self, name: &str, args: &[Arg], j: usize) {
        if args[j].modo != Modo::Ref {
            return;
        }
        let mira = self.partes_que_mira(&args[j].expr);
        let cambia = args.iter().filter(|a| a.modo == Modo::Mut).filter_map(|a| Some((self.lookup(Self::root_var(&a.expr)?)?, Self::pasos(&a.expr))))
            .find(|(v, suyos)| mira.iter().any(|m| m.uid == v.uid && m.toca(suyos)));
        if let Some((v, _)) = cambia {
            let n = &v.name;
            self.err_con("E0505", "prestamo_solapado",
                         format!("'{n}' se presta con 'mut' y va también en otro argumento: '{name}' vería cambiar lo que lee"), args[j].pos,
                         vec![Arreglo::nuevo("separar_argumentos", format!("pasa en otra variable lo que '{name}' necesite leer de '{n}'"))]);
        }
    }

    /// ¿Se pasa por su valor, y es de los que se copian solos? Si no se sabe qué es, ya se ha dicho otro error.
    fn ya_leido(&self, a: &Arg, t: Option<&T>) -> bool {
        a.modo == Modo::Own && t.is_none_or(|t| self.is_copy(t))
    }

    pub(crate) fn check_not_moved(&mut self, v: &Var, pos: Pos) {
        if self.ctx().moved.contains(&v.uid) {
            let arreglos = if self.ctx().sacadas.contains(&v.uid) {
                let copia = Arreglo::nuevo("copiar_al_sacar", "un caso de un match se la quedó al entregar algo de lo que lleva dentro: con .copy() ahí, seguiría aquí");
                let cambia = v.mutable.then(|| Arreglo::nuevo("cambiar_en_su_sitio", "si ese caso solo la cambia, pon 'mut' delante de lo que mira el patrón: 'match mut …', 'if let … = mut …'"));
                std::iter::once(copia).chain(cambia).collect()
            } else {
                vec![Arreglo::nuevo("prestar", format!("pasa 'ref {}' en la llamada anterior si solo había que leerlo", v.name))]
            };
            self.err_con("E0501", "uso_tras_mover", format!("'{}' ya se entregó (se movió) antes y no se puede volver a usar", v.name), pos, arreglos);
        }
    }

    pub(crate) fn mover(&mut self, v: &Var, pos: Pos, returning: bool) {
        if self.is_copy(&v.ty) {
            return;
        }
        if let Some((_, que)) = self.ctx().en_condicion.filter(|(u, _)| v.uid <= *u) {
            let n = &v.name;
            self.err_con("E0506", "copia_escondida", format!("{que} no puede entregar '{n}'"), pos,
                         vec![Arreglo::nuevo("copiar", format!("pásalo con 'ref {n}', o entrega una copia: {n}.copy()"))]);
            return;
        }
        if v.vista {
            let Some(k) = v.saca else {
                self.vista_guardada(pos);
                return;
            };
            self.ctx().abiertos[k].tomado.get_or_insert(pos);
        }
        if self.check_vista_viva(v, &[], pos) {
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
        if self.ctx().recorridas.iter().any(|m| m.uid == v.uid) {
            self.en_cada_vuelta(v, pos);
        } else if let Some(b) = self.ctx().bucles.last_mut()
            && b.fuera.contains(&v.uid) {
                b.entregadas.push((v.clone(), pos));
            }
        let c = self.ctx();
        c.entrega.insert(v.uid);
        c.sacadas.remove(&v.uid);
        c.cambiadas.push(v.uid);
        if c.moved.insert(v.uid) && c.miradas.iter().any(|m| m.uid == v.uid) {
            self.cambia_a_medias(v.uid, pos);
        }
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

    /// `n`: cuántas miradas había antes de la llamada; las de sus argumentos las compara `check_disjoint`.
    /// `sale`: si la función devuelve algo que mira dentro de este argumento.
    pub(crate) fn check_arg(&mut self, a: &Arg, pmode: Modo, ptype: &T, what: &str, n: usize, sale: bool) -> T {
        if a.modo != pmode {
            let want = match pmode {
                Modo::Own => "sin ref ni mut",
                Modo::Ref => "con 'ref'",
                Modo::Mut => "con 'mut'",
            };
            self.err_con("E0403", "modo_de_paso", format!("{what} se pasa {want}: la llamada debe decir lo mismo que la firma"), a.pos,
                         vec![Arreglo::nuevo("ajustar_llamada", format!("escribe el argumento {want}"))]);
        }
        self.se_espera(&a.expr, ptype);
        let t;
        if a.modo != Modo::Own {
            // `None` y `Arbol.Vacio` no son variables: se hacen ahí.
            match Self::root_var(&a.expr).filter(|n| a.modo == Modo::Mut || self.lookup(n).is_some()) {
                // Un literal de texto se presta para leer: está en memoria estática y no es de nadie.
                None if a.modo == Modo::Ref && matches!(a.expr.escrito().k, ExprK::Str(_)) => {
                    t = self.expr(&a.expr, false, false);
                }
                // Algo recién hecho se presta como si antes se guardara en una variable, que muere al acabar la sentencia.
                None if a.modo == Modo::Ref => {
                    let vista = self.vista_de(&a.expr).is_some();
                    let trozo = matches!(a.expr.k, ExprK::Field { .. } | ExprK::Index { .. });
                    t = self.expr(&a.expr, !vista && !trozo, false);
                    if sale && !vista && t.is_some() {
                        self.err_con("E0507", "vista_de_temporal", format!("lo que devuelve la llamada mira dentro de {what}, y esto se libera al acabar la sentencia"), a.pos,
                                     vec![Arreglo::nuevo("guardar_en_variable", "guárdalo antes en una variable: let t = …;")]);
                    }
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
                                let arreglos = self.para_cambiar(&v);
                                self.err_con("E0402", "prestamo_mut", format!("'{}' no es mutable: no se puede prestar con 'mut'", v.name), a.pos, arreglos);
                            }
                            self.check_cambia(&v, &a.expr, a.pos, n);
                        }
                }
            }
        } else {
            t = self.expr(&a.expr, pmode == Modo::Own, false);
        }
        // Lo que se presta para cambiarlo no puede ser otra cosa hecha con ello.
        if a.modo == Modo::Mut && !self.compatible(ptype, &t) {
            self.otro_tipo_llega(ptype, &t, a.pos, what, vec![]);
        } else {
            self.expect_type(ptype, &t, a.pos, what);
        }
        self.literales(&a.expr, ptype, false);
        if a.modo == Modo::Own {
            self.mira_valor(&a.expr, &t);
        } else {
            self.mira(&a.expr);
        }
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
