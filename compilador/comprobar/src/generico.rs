//! Genéricos de usuario (F8): `type Par[A, B]`, `enum Arbol[T]` y `fn f[T](...)`.
//!
//! El cuerpo de una función genérica se comprueba una vez, con `T` como un tipo del que no se sabe nada: se mueve, se
//! presta y se guarda, y no se copia. Lo que es `T` en cada uso se deduce de los argumentos (`casar`), y lo que no se
//! deduce queda sin saber, como en `None`: lo fija el tipo que se espera o es E0901 al compilar.
//!
//! - E1401: un parámetro de tipo repetido, que no se usa o que se llama como otro tipo.
//! - E1402: una operación que no vale para cualquier tipo.
//! - E1404: un tipo que no se copia donde la función pide `T: Copy`.
//! - E1405: un tipo que no se ordena donde pide `T: Ord`.
//! - E1406: un tipo que no es un número donde pide `T: Num`.

use crate::tipos::*;
use crate::Comprobador;
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{Arreglo, Pos};
use std::collections::HashMap;

/// Lo que se sabe de cada parámetro de tipo. Sin entrada, o `None`: todavía nada.
pub(crate) type Solucion = HashMap<String, T>;

pub(crate) fn es_lit(t: &Ty) -> bool {
    t.args.is_empty() && (t.name == "IntLit" || t.name == "FloatLit")
}

/// Si es de algo escrito que aún no dice todo su tipo: lleva un número escrito, o algo que no se sabe (`[]`, `None`).
pub(crate) fn sin_fijar(t: &T) -> bool {
    es_intlit(t) || abierto(t)
}

/// Junta lo que se sabe de un mismo tipo por dos sitios: `Option[?]` y `Option[U64]` son `Option[U64]`.
pub(crate) fn fundir(a: &T, b: &T) -> T {
    let (Some(x), Some(y)) = (a, b) else { return a.clone().or_else(|| b.clone()) };
    if es_lit(x) {
        return b.clone();
    }
    if x.name == y.name && x.args.len() == y.args.len() {
        return Some(ty_args(&x.name, x.args.iter().zip(&y.args).map(|(p, q)| fundir(p, q)).collect()));
    }
    a.clone()
}

/// Los números sin tipo de dentro de un genérico toman el de por defecto, como en `let x = 3;`.
pub(crate) fn fijar(t: T) -> T {
    let t = t?;
    Some(match t.name.as_str() {
        "IntLit" => ty("I64"),
        "FloatLit" => ty("F64"),
        _ => ty_args(&t.name.clone(), t.args.into_iter().map(fijar).collect()),
    })
}

/// Como `fijar`, pero deja un número suelto como está: `[0.5]` es `List[F64]` y `0.5` sigue sin tipo.
pub(crate) fn fijar_dentro(t: T) -> T {
    if t.as_ref().is_some_and(es_lit) { t } else { fijar(t) }
}

/// ¿Le falta algo a este tipo, también dentro: un decimal que aún no es F32 ni F64, o lo que lleva un `None` o un `[]`?
pub(crate) fn abierto(t: &T) -> bool {
    t.as_ref().is_some_and(|x| x.name == "FloatLit" || x.args.iter().any(|a| a.is_none() || sin_fijar(a)))
}

/// Pone en `t` lo que se sabe de cada parámetro; lo que no se sabe queda como desconocido.
pub(crate) fn sustituir(t: &T, params: &[(String, Pos)], sol: &Solucion) -> T {
    let x = t.as_ref()?;
    if x.args.is_empty() {
        return if params.iter().any(|p| p.0 == x.name) { sol.get(&x.name).cloned().flatten() } else { t.clone() };
    }
    Some(ty_args(&x.name, x.args.iter().map(|a| sustituir(a, params, sol)).collect()))
}

fn nombra(t: &Tipo, n: &str) -> bool {
    (t.nombre == n && t.args.is_empty()) || t.args.iter().any(|a| nombra(a, n))
}

fn nombra_ty(t: &Ty, n: &str) -> bool {
    (t.name == n && t.args.is_empty()) || t.args.iter().flatten().any(|a| nombra_ty(a, n))
}

impl<'a> Comprobador<'a> {
    /// Los parámetros de un registro o una enumeración (vacío si no es genérico).
    pub(crate) fn params_de(&self, n: &str) -> &'a [(String, Pos)] {
        self.genericos.get(n).copied().unwrap_or(&[])
    }

    /// La solución que dice un tipo ya concreto: `Par[U64, Text]` → A es U64 y B es Text.
    pub(crate) fn solucion_de(&self, t: &T) -> Solucion {
        let Some(x) = t else { return Solucion::new() };
        self.params_de(&x.name).iter().map(|p| p.0.clone()).zip(x.args.iter().cloned()).collect()
    }

    /// E1401, al declarar.
    pub(crate) fn check_params_tipo(&mut self, it: &'a Item) {
        let mut vistos: Vec<&str> = Vec::new();
        for (n, pos) in it.tipos() {
            let tipo_que_ya_esta = es_nombre_reservado(n) || n == "Array" || self.records.contains_key(n) || self.enums.contains_key(n)
                || self.refined.contains_key(n) || self.recursos.contains(n);
            let usado = match it {
                // Un tamaño, de un parámetro Array: de ahí sale su valor en cada llamada.
                Item::Fn(f) if f.tamanos.contains(n) => f.params.iter().any(|p| p.tipo.nombre == "Array" && p.tipo.args.get(1).is_some_and(|a| a.nombre == *n)),
                Item::Fn(f) => f.params.iter().map(|p| &p.tipo).chain([&f.ret]).any(|t| nombra(t, n)),
                Item::Registro(r) => r.campos.iter().any(|c| nombra(&c.tipo, n)),
                Item::Enum(e) => e.variantes.iter().flat_map(|v| &v.campos).any(|c| nombra(&c.tipo, n)),
                _ => true,
            };
            if vistos.contains(&n.as_str()) {
                self.err("E1401", "parametro_de_tipo", format!("el parámetro de tipo '{n}' está repetido"), *pos);
            } else if tipo_que_ya_esta {
                self.err_con("E1401", "parametro_de_tipo", format!("'{n}' ya es un tipo: el parámetro necesita otro nombre"), *pos,
                             vec![Arreglo::nuevo("renombrar", "usa una letra, como T")]);
            } else if !usado && matches!(it, Item::Fn(f) if f.tamanos.contains(n)) {
                self.err_con("E1401", "parametro_de_tipo", format!("el tamaño '{n}' no es el de ningún parámetro Array de '{}': no se sabría cuánto vale", it.nombre()), *pos,
                             vec![Arreglo::nuevo("recibir_array", format!("recibe un Array con ese tamaño: a: ref Array[U8, {n}]"))]);
            } else if !usado {
                let donde = if matches!(it, Item::Fn(_)) { "la firma" } else { "ningún campo" };
                self.err_con("E1401", "parametro_de_tipo", format!("el parámetro de tipo '{n}' no se usa en {donde} de '{}'", it.nombre()), *pos,
                             vec![Arreglo::nuevo("quitar", format!("borra '{n}'"))]);
            }
            vistos.push(n);
        }
    }

    pub(crate) fn es_param(&self, t: &T) -> bool {
        t.as_ref().is_some_and(|x| x.args.is_empty() && self.tipos.iter().any(|p| p.0 == x.name) && !self.tamanos.contains(&x.name))
    }

    /// ¿Lleva dentro un parámetro de tipo de la función que se comprueba?
    pub(crate) fn tiene_param(&self, t: &T) -> bool {
        !self.tipos.is_empty() && (self.es_param(t) || t.as_ref().is_some_and(|x| x.args.iter().any(|a| self.tiene_param(a))))
    }

    /// ¿Lleva dentro un parámetro del que no se sabe que se copie?
    pub(crate) fn tiene_param_sin_copia(&self, t: &T) -> bool {
        (self.es_param(t) && !self.is_copy(t)) || t.as_ref().is_some_and(|x| x.args.iter().any(|a| self.tiene_param_sin_copia(a)))
    }

    /// E1404, en la llamada: `fn f[T: Copy]` solo recibe tipos que se copian solos.
    pub(crate) fn check_se_copian(&mut self, f: &Funcion, sol: &Solucion, pos: Pos) {
        for n in &f.se_copian {
            let t = sol.get(n).cloned().flatten();
            if self.is_copy(&t) || f.numeros.contains(n) {
                continue;
            }
            let arreglo = if self.es_param(&t) {
                Arreglo::nuevo("pedir_copia", format!("escribe '{}: Copy' en la firma de la función que llama", rep(&t)))
            } else {
                Arreglo::nuevo("otro_tipo", "dale un número, un Bool o una enumeración sin datos")
            };
            self.err_con("E1404", "tipo_que_no_se_copia", format!("'{}' pide un {n} que se copie solo, y {} no se copia", f.nombre, rep(&t)), pos, vec![arreglo]);
        }
    }

    pub(crate) fn es_num(&self, t: &T) -> bool {
        t.as_ref().is_some_and(|x| x.args.is_empty() && self.numeros.contains(&x.name))
    }

    /// E1406, en la llamada: `fn f[T: Num]` solo recibe números. Un refinado no vale: una suma se saldría de su condición.
    pub(crate) fn check_numeros(&mut self, f: &Funcion, sol: &Solucion, pos: Pos) {
        for n in &f.numeros {
            let t = sol.get(n).cloned().flatten();
            if t.as_ref().is_none_or(|x| es_numero(&x.name) || es_lit(x)) || self.es_num(&t) {
                continue;
            }
            let arreglo = if self.es_param(&t) {
                Arreglo::nuevo("pedir_numero", format!("escribe '{}: Num' en la firma de la función que llama", rep(&t)))
            } else if let Some(b) = self.base_of(&t).filter(|b| es_numero(&b.name)) {
                Arreglo::nuevo("usar_base", format!("dale un {b}: al operar con un {} el resultado podría no cumplir su condición", rep(&t)))
            } else {
                Arreglo::nuevo("otro_tipo", "dale un número")
            };
            self.err_con("E1406", "tipo_que_no_es_numero", format!("'{}' pide un {n} que sea un número, y {} no vale", f.nombre, rep(&t)), pos, vec![arreglo]);
        }
    }

    /// Una cuenta o una comparación con un `T: Num`: el otro lado es el mismo `T` o un literal que cabe en todos.
    pub(crate) fn x_bin_num(&mut self, op: &str, (izq, lt): (&Expr, &T), (der, rt): (&Expr, &T), pos: Pos) -> T {
        let compara = ["==", "!=", "<", "<=", ">", ">="].contains(&op);
        let num = if self.es_num(lt) { lt.clone() } else { rt.clone() };
        let sale = if compara { crate::expr::bool_t() } else { num.clone() };
        if !compara && !["+", "-", "*", "/", "min", "max"].contains(&op) {
            self.err_con("E1402", "operacion_de_parametro", format!("'{op}' no vale para todos los números, y aquí llega {}", rep(&num)), pos,
                         vec![Arreglo::nuevo("tipo_concreto", "escribe la función para un tipo de entero concreto")]);
            return sale;
        }
        if lt.is_some() && rt.is_some() && !self.mismo(lt, rt) {
            self.err("E0707", "tipos_incompatibles", format!("'{op}' entre {} y {}: dentro de una genérica no se convierte nada", rep(lt), rep(rt)), pos);
            return sale;
        }
        self.literal_num(izq);
        self.literal_num(der);
        sale
    }

    /// Los literales enteros que acaban siendo un `T: Num` caben en cualquier número: de 0 a 127.
    fn literal_num(&mut self, e: &Expr) {
        let valor = match &e.k {
            ExprK::Int(v) => *v,
            ExprK::Unary { op: "-", expr } => if let ExprK::Int(v) = expr.k { -v } else { return },
            ExprK::Bin { izq, der, .. } => {
                self.literal_num(izq);
                return self.literal_num(der);
            }
            ExprK::If { then, els, .. } => {
                for c in then.cola.iter().chain(els.iter().flat_map(|b| &b.cola)) {
                    self.literal_num(c);
                }
                return;
            }
            ExprK::Match { brazos, .. } => {
                for b in brazos {
                    self.literal_num(&b.cuerpo);
                }
                return;
            }
            ExprK::Block(b) => {
                if let Some(c) = &b.cola {
                    self.literal_num(c);
                }
                return;
            }
            _ => return,
        };
        if !(0..=127).contains(&valor) && !self.errores.iter().any(|d| d.pos == e.pos) {
            self.err_con("E0707", "tipos_incompatibles", format!("{valor} no cabe en todos los números: aquí solo valen los literales de 0 a 127"), e.pos,
                         vec![Arreglo::nuevo("parametro", "recíbelo como un parámetro de tipo T")]);
        }
    }

    /// ¿Se compara con `<`? Los números, los textos y los `T: Ord`.
    pub(crate) fn es_ordenable(&self, t: &T) -> bool {
        self.base_of(t).is_none_or(|b| es_numero(&b.name) || es_lit(&b) || b.name == "Text" || (b.args.is_empty() && self.se_ordenan.contains(&b.name)))
    }

    /// ¿Se sabe cuál de dos valores va antes? Lo que se ordena, `Bool` y las listas y los `Array` de eso.
    pub(crate) fn tiene_orden(&self, t: &T) -> bool {
        self.es_ordenable(t) || self.base_of(t).is_some_and(|b| match b.name.as_str() {
            "Bool" => true,
            "List" | "Array" => b.args.first().is_none_or(|a| self.tiene_orden(a)),
            _ => false,
        })
    }

    /// E1405, en la llamada: `fn f[T: Ord]` solo recibe tipos que se ordenan.
    pub(crate) fn check_se_ordenan(&mut self, f: &Funcion, sol: &Solucion, pos: Pos) {
        for n in &f.se_ordenan {
            let t = sol.get(n).cloned().flatten();
            if self.es_ordenable(&t) || f.numeros.contains(n) {
                continue;
            }
            let arreglo = if self.es_param(&t) {
                Arreglo::nuevo("pedir_orden", format!("escribe '{}: Ord' en la firma de la función que llama", rep(&t)))
            } else {
                Arreglo::nuevo("otro_tipo", "dale un número o un Text")
            };
            self.err_con("E1405", "tipo_que_no_se_ordena", format!("'{}' pide un {n} que se ordene, y {} no se ordena", f.nombre, rep(&t)), pos, vec![arreglo]);
        }
    }

    /// E1402: de un `T` solo se sabe que se mueve, se presta y se guarda. Devuelve si dio el error.
    pub(crate) fn pide_param(&mut self, t: &T, que: &str, pos: Pos) -> bool {
        if !self.tiene_param(t) {
            return false;
        }
        self.err_con("E1402", "operacion_de_parametro",
                     format!("{que} no vale para cualquier tipo, y aquí llega {}: un parámetro de tipo solo se mueve, se presta y se guarda", rep(t)), pos,
                     vec![Arreglo::nuevo("sacar_fuera", "haz esa operación fuera de la función genérica, donde se sabe el tipo")]);
        true
    }

    /// Apunta en `sol` lo que dice de los parámetros un valor de tipo `act` donde se pide `pat`.
    pub(crate) fn casar(&self, pat: &T, act: &T, params: &[(String, Pos)], sol: &mut Solucion) {
        let (Some(p), Some(a)) = (pat, act) else { return };
        if p.args.is_empty() {
            if params.iter().any(|x| x.0 == p.name) {
                let antes = sol.get(&p.name).cloned().flatten();
                sol.insert(p.name.clone(), fundir(&antes, act));
            }
            return;
        }
        let base = if a.name == p.name { act.clone() } else { self.base_of(act) };
        if let Some(b) = base.filter(|b| b.name == p.name) {
            for (x, y) in p.args.iter().zip(&b.args) {
                self.casar(x, y, params, sol);
            }
        }
    }

    /// ¿El mismo tipo? Dentro de un genérico no se convierte nada: `Par[U8, Text]` no es `Par[U64, Text]`. Un número
    /// sin tipo vale por cualquier entero (si cabe: `literales`), y uno con decimales solo por `F64`: ya se ha guardado
    /// con 64 bits, y el intérprete no sabría redondearlo.
    pub(crate) fn mismo(&self, a: &T, b: &T) -> bool {
        let (Some(x), Some(y)) = (a, b) else { return true };
        for (l, o) in [(x, y), (y, x)] {
            if es_lit(l) {
                if o.name == l.name || (l.name == "IntLit" && self.numeros.contains(&o.name)) {
                    return true;
                }
                return self.base_of(&Some(o.clone())).is_some_and(|b| if l.name == "IntLit" { es_entero(&b.name) } else { es_flotante(&b.name) });
            }
            // Lo escrito también toma un tipo con condición: `[1, 2]` donde va un `Cortos`.
            let escrito = Some(l.clone());
            if o.name != l.name && self.debajo(&o.name).is_some() && sin_fijar(&escrito) {
                return self.mismo(&self.base_of(&Some(o.clone())), &escrito);
            }
        }
        x.name == y.name && x.args.len() == y.args.len() && x.args.iter().zip(&y.args).all(|(p, q)| self.mismo(p, q))
    }

    /// Los literales de dentro de un genérico recién hecho caben en su tipo; los de fuera los mira `tipado`. `dentro`: `e`
    /// es ya un valor de tipo `T`.
    pub(crate) fn literales(&mut self, e: &Expr, t: &T, dentro: bool) {
        let Some(x) = t else { return };
        if self.es_num(t) {
            return self.literal_num(e);
        }
        let valor = match &e.k {
            ExprK::Int(v) => Some(*v),
            ExprK::Unary { op: "-", expr } => if let ExprK::Int(v) = expr.k { Some(-v) } else { None },
            _ => None,
        };
        if let Some(v) = valor {
            if dentro && let Some((lo, hi)) = rango(&x.name) && !(lo <= v && v <= hi) {
                self.err("E0707", "tipos_incompatibles", no_cabe_en(v, &x.name), e.pos);
            }
            return;
        }
        for (e, t, es_t) in self.partes(e, t) {
            self.literales(e, &t, es_t.unwrap_or(dentro));
        }
    }

    /// Apunta qué listas escritas dentro de `e` van donde se espera un `Array`: no son una `List`, y no reservan memoria.
    /// Se llama antes de comprobar `e`, con el tipo del sitio al que va.
    pub(crate) fn se_espera(&mut self, e: &Expr, t: &T) {
        if matches!(e.k, ExprK::Var(_)) {
            // Lo último de un bloque se espera antes de llegar a los `let` que lleva.
            self.ctx().esperan.insert(std::ptr::from_ref(e) as usize, t.clone());
            return;
        }
        let Some(x) = self.base_of(t) else { return };
        match &e.k {
            ExprK::Method { nombre, .. } if x.name == "Array" && nombre == LLENA => {
                self.ctx().arrays.insert(std::ptr::from_ref(e) as usize, x);
            }
            ExprK::List(_) if x.name == "Array" => {
                self.ctx().arrays.insert(std::ptr::from_ref(e) as usize, x);
            }
            ExprK::If { then, els: Some(els), .. } => {
                for c in [then, els].into_iter().filter_map(|b| b.cola.as_deref()) {
                    self.se_espera(c, t);
                }
            }
            ExprK::Match { brazos, .. } => brazos.iter().for_each(|b| self.se_espera(&b.cuerpo, t)),
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } if b.lleva().is_none() => {
                if let Some(c) = &b.cola {
                    self.se_espera(c, t);
                }
            }
            _ => for (e, t, _) in self.partes(e, t) {
                self.se_espera(e, &t);
            }
        }
    }

    /// Lo mismo en un sitio de un genérico, salvo si su tipo lleva un parámetro: aún no se sabe cuál es.
    pub(crate) fn espera_sin(&mut self, e: &Expr, t: &T, params: &[(String, Pos)]) {
        if !t.as_ref().is_some_and(|x| params.iter().any(|q| nombra_ty(x, &q.0))) {
            self.se_espera(e, t);
        }
    }

    /// Cada parte de lo escrito en `e`, con el tipo que le toca si `e` es un `t`, y si ese tipo es el que se dio a un
    /// parámetro (`None`: lo que fuera `e`).
    fn partes<'e>(&self, e: &'e Expr, t: &T) -> Vec<(&'e Expr, T, Option<bool>)> {
        let debajo = self.base_of(t);
        let Some(x) = &debajo else { return vec![] };
        // Con el tipo que se escribió en su sitio y los parámetros que lleva.
        let mut partes: Vec<(&'e Expr, T)> = Vec::new();
        let mut params = self.params_de(&x.name);
        let mut sol = self.solucion_de(&debajo);
        let variantes = |c: &Self, en: &Expr, v: &str, args: &'_ [Arg]| -> Vec<T> {
            let ExprK::Var(en) = &en.k else { return vec![] };
            let vs = if *en == x.name { c.enums.get(en) } else { None };
            vs.and_then(|vs| vs.iter().find(|w| w.0 == v)).map(|w| w.1.iter().take(args.len()).map(|f| f.1.clone()).collect()).unwrap_or_default()
        };
        match &e.k {
            ExprK::RecordLit { nombre, campos } if *nombre == x.name => {
                let Some(r) = self.records.get(nombre) else { return vec![] };
                for (n, fe, _) in campos {
                    partes.extend(r.campos.iter().find(|c| &c.nombre == n).map(|c| (fe, Some(from_node(&c.tipo)))));
                }
            }
            ExprK::Method { recv, nombre, .. } if nombre == LLENA => return vec![(recv, x.args.first().cloned().flatten(), None)],
            ExprK::Method { recv, nombre, args } => partes.extend(args.iter().map(|a| &a.expr).zip(variantes(self, recv, nombre, args))),
            ExprK::Call { callee, args } => match &callee.k {
                ExprK::Field { base, nombre } => partes.extend(args.iter().map(|a| &a.expr).zip(variantes(self, base, nombre, args))),
                ExprK::Var(n) if n == "Some" || n == "Ok" || n == "Err" => {
                    let i = usize::from(n == "Err");
                    return args.first().zip(x.args.get(i)).map(|(a, ta)| (&a.expr, ta.clone(), None)).into_iter().collect();
                }
                ExprK::Var(n) => {
                    let Some(f) = self.fns.get(n).copied().filter(|f| !f.tipos.is_empty()) else { return vec![] };
                    params = &f.tipos;
                    sol = Solucion::new();
                    self.casar(&Some(from_node(&f.ret)), t, params, &mut sol);
                    partes.extend(args.iter().map(|a| &a.expr).zip(f.params.iter().map(|p| Some(from_node(&p.tipo)))));
                }
                _ => return vec![],
            },
            ExprK::List(v) => {
                let el = x.args.first().cloned().flatten();
                return v.iter().map(|i| (i, el.clone(), None)).collect();
            }
            ExprK::Block(b) => return b.lleva().map(|c| (c.valor, x.args.first().cloned().flatten(), None)).into_iter().collect(),
            _ => return vec![],
        }
        partes.into_iter().map(|(e, pat)| {
            let es_t = pat.as_ref().is_some_and(|p| params.iter().any(|q| nombra_ty(p, &q.0)));
            (e, sustituir(&pat, params, &sol), Some(es_t))
        }).collect()
    }

    fn encaja(&self, pat: &T, act: &T, params: &[(String, Pos)], sol: &Solucion) -> bool {
        let (Some(p), Some(_)) = (pat, act) else { return true };
        if p.args.is_empty() {
            return if params.iter().any(|x| x.0 == p.name) {
                self.mismo(&sol.get(&p.name).cloned().flatten(), act)
            } else {
                self.compatible(pat, act)
            };
        }
        let Some(b) = self.base_of(act) else { return true };
        b.name == p.name && p.args.iter().zip(&b.args).all(|(x, y)| self.encaja(x, y, params, sol))
    }

    /// Lo que llega a cada sitio de un genérico (un argumento o un campo), con la solución ya completa.
    pub(crate) fn expect_generico(&mut self, pat: &T, act: &T, e: &Expr, params: &[(String, Pos)], sol: &Solucion, pos: Pos, what: &str) {
        let quiere = sustituir(pat, params, sol);
        self.aprende(e, &quiere, false);
        if self.encaja(pat, act, params, sol) {
            let es_t = pat.as_ref().is_some_and(|p| params.iter().any(|q| nombra_ty(p, &q.0)));
            self.literales(e, &quiere, es_t);
        } else {
            let como = if es_floatlit(act) && self.base_of(&quiere).is_some_and(|q| es_flotante(&q.name)) {
                vec![Arreglo::nuevo("convertir", "añade .to_f32() al número")]
            } else {
                self.otra_forma(&quiere, act)
            };
            self.otro_tipo_llega(&quiere, act, pos, what, como);
        }
    }

    /// `c.valor = v` y `l[i] = v` donde el sitio lleva un `T`, dentro o en lo que declara el genérico del que es: tiene que ser justo su
    /// tipo. El campo `List[U32]` de un genérico es como el de cualquier registro.
    /// Si no es de esos, `false`, y no mira nada.
    pub(crate) fn check_destino_generico(&mut self, destino: &Expr, valor: &Expr, act: &T) -> bool {
        /// El tipo de un lugar, y si es de un campo que un registro genérico declara con un `T`.
        fn lugar(c: &Comprobador, e: &Expr) -> Option<(T, bool)> {
            match &e.k {
                ExprK::Var(n) => Some((c.lookup(n)?.ty, false)),
                ExprK::Index { base, .. } => {
                    let (t, g) = lugar(c, base)?;
                    Some((c.base_of(&t)?.args.first().cloned().flatten(), g))
                }
                ExprK::Field { base, nombre } => {
                    let t = c.base_of(&lugar(c, base)?.0);
                    let n = t.as_ref()?.name.clone();
                    let campo = c.records.get(&n)?.campos.iter().find(|x| &x.nombre == nombre)?;
                    let params = c.params_de(&n);
                    let suyo = from_node(&campo.tipo);
                    let lleva_t = params.iter().any(|p| nombra_ty(&suyo, &p.0));
                    Some((sustituir(&Some(suyo), params, &c.solucion_de(&t)), lleva_t))
                }
                _ => None,
            }
        }
        let Some((t, generico)) = lugar(self, destino) else { return false };
        if !generico && !self.tiene_param(&t) {
            return false;
        }
        if self.mismo(&t, act) {
            self.literales(valor, &t, true);
        } else {
            self.otro_tipo_llega(&t, act, valor.pos, &format!("'{}'", pacto_sintaxis::fmt_expr(destino)), self.otra_forma(&t, act));
        }
        true
    }

    /// Lo que no puede ser `T`: una llave (se guardaría) ni un puntero crudo de C (se escaparía).
    pub(crate) fn check_solucion(&mut self, params: &[(String, Pos)], sol: &Solucion, pos: Pos) {
        fn lleva_cptr(t: &T) -> bool {
            t.as_ref().is_some_and(|x| x.name == "CPtr" || x.args.iter().any(lleva_cptr))
        }
        for (n, _) in params {
            let t = sol.get(n).cloned().flatten();
            if Self::has_key(&t) {
                self.key_hidden(pos);
            }
            if lleva_cptr(&t) {
                self.cptr_escapa("un CPtr no se guarda en un tipo genérico ni se da a una función genérica", pos);
            }
        }
    }

    /// Una función genérica que se queda con un `T` puede tirarlo: si `T` lleva un recurso de fuera, eso llama a C y
    /// las dos funciones tienen que decirlo.
    pub(crate) fn check_cierre_generico(&mut self, f: &Funcion, sol: &Solucion, pos: Pos) {
        for (n, _) in &f.tipos {
            let t = sol.get(n).cloned().flatten();
            if self.tiene_recurso(&t) && f.params.iter().any(|p| p.modo != Modo::Ref && nombra(&p.tipo, n)) {
                self.need_effect("extern", pos, &format!("dar {} a '{}', que puede cerrarlo,", rep(&t), f.nombre));
                if !f.efectos.iter().any(|e| e.0 == "extern") {
                    self.err_con("E0201", "efecto_no_declarado",
                                 format!("'{}' recibe {} y puede cerrarlo, que es llamar a código de fuera, y no declara 'extern'", f.nombre, rep(&t)), pos,
                                 vec![Arreglo::con_riesgo("declarar_efecto", format!("añade extern a los effects de '{}'", f.nombre), "pide_revision")]);
                }
            }
        }
    }
}
