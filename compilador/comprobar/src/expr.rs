//! Comprobación de expresiones: tipos, efectos, llaves y movimientos (`x_*` del prototipo).

use crate::generico::{abierto, fijar_dentro, fundir, sin_fijar, sustituir, Solucion};
use crate::tipos::*;
use crate::{Comprobador, Viene};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::medidas::{self, Cuanto};
use pacto_sintaxis::parecidos::quiere_decir;
use pacto_sintaxis::{Arreglo, Pos};

pub(crate) fn elem(t: &T) -> T {
    t.as_ref().and_then(|x| x.args.first().cloned()).flatten()
}

pub(crate) fn bool_t() -> T {
    Some(ty("Bool"))
}

fn text_t() -> T {
    Some(ty("Text"))
}

fn unit_t() -> T {
    Some(ty("()"))
}

/// Métodos de los valores: (tipos de receptor o None si vale cualquiera, aridad, muta el receptor).
pub(crate) fn metodo_valor(n: &str) -> Option<(Option<&'static [&'static str]>, usize, bool)> {
    const LA: &[&str] = &["List", "Array"];
    const LTA: &[&str] = &["List", "Text", "Array"];
    const NUM: &[&str] = &["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "IntLit", "F32", "F64", "FloatLit"];
    const NT: &[&str] = &["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "IntLit", "F32", "F64", "FloatLit", "Text"];
    Some(match n {
        "len" | "is_empty" => (Some(LTA), 0, false),
        "push" => (Some(&["List"]), 1, true),
        "pop" => (Some(&["List"]), 0, true),
        "insert" => (Some(&["List"]), 2, true),
        // Cambia de sitio dos elementos, sin copiarlos.
        "swap" => (Some(LA), 2, true),
        "remove" | "truncate" => (Some(&["List"]), 1, true),
        // Saca lo que hay y deja None.
        "take" => (Some(&["Option"]), 0, true),
        "get" => (Some(LA), 1, false),
        "contains" => (Some(LTA), 1, false),
        "split" => (Some(&["Text"]), 1, false),
        "lines" | "trim" | "to_upper" | "to_lower" | "parse_float" => (Some(&["Text"]), 0, false),
        "starts_with" | "ends_with" => (Some(&["Text"]), 1, false),
        // De `List[Text]`: un solo texto, con otro entre cada dos.
        "join" => (Some(&["List"]), 1, false),
        "to_text" | "copy" | EN_TEXTO | COMO => (None, 0, false),
        // `len` cuenta caracteres; esto, los bytes en UTF-8.
        "byte_len" => (Some(&["Text"]), 0, false),
        // Un texto en sus bytes de UTF-8, y al revés (None si no lo son).
        "bytes" => (Some(&["Text"]), 0, false),
        "utf8" => (Some(&["List"]), 0, false),
        // Para hablar con C (F7).
        "con_cero" => (Some(&["Text"]), 0, false),
        "es_nulo" => (Some(&["CPtr"]), 0, false),
        "is_some" | "is_none" => (Some(&["Option"]), 0, false),
        "unwrap_or" => (Some(&["Option"]), 1, false),
        "is_ok" | "is_err" => (Some(&["Result"]), 0, false),
        "to_f64" | "to_f32" => (Some(NUM), 0, false),
        // Un número que resume lo que vale, para buscarlo en una tabla.
        "hash" => (Some(NT), 0, false),
        "to_i64" | "sqrt" => (Some(&["F32", "F64", "FloatLit"]), 0, false),
        "abs" => (Some(&["I8", "I16", "I32", "I64", "F32", "F64", "FloatLit"]), 0, false),
        _ if lee_entero(n).is_some() => (Some(&["Text"]), 0, false),
        _ if envuelve(n).is_some() => (Some(&["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "IntLit"]), 0, false),
        _ => return None,
    })
}

/// Los métodos que dan vistas del texto en lugar de copias.
pub(crate) const VISTAS: &[&str] = &["lines", "split", "trim"];

fn ret_metodo(n: &str, r: &T, a: &[T]) -> T {
    match n {
        "len" | "byte_len" | "hash" => Some(ty("U64")),
        "bytes" => Some(ty_args("List", vec![Some(ty("U8"))])),
        "con_cero" | "utf8" => Some(ty_args("Option", vec![text_t()])),
        "is_empty" | "es_nulo" | "contains" | "starts_with" | "ends_with" | "is_some" | "is_none" | "is_ok" | "is_err" => bool_t(),
        "push" | "insert" | "truncate" | "swap" => Some(ty("()")),
        "remove" => elem(r),
        "pop" | "get" => Some(ty_args("Option", vec![elem(r)])),
        "split" | "lines" => Some(ty_args("List", vec![text_t()])),
        "trim" | "to_upper" | "to_lower" | "join" | "to_text" | EN_TEXTO | COMO => text_t(),
        "copy" | "take" => r.clone(),
        "parse_float" => Some(ty_args("Option", vec![Some(ty("F64"))])),
        "to_f64" => Some(ty("F64")),
        "to_f32" => Some(ty("F32")),
        "to_i64" => Some(ty("I64")),
        "sqrt" | "abs" => if es_floatlit(r) { Some(ty("F64")) } else { r.clone() },
        "unwrap_or" => elem(r).or_else(|| a.first().cloned().flatten()),
        _ if let Some(t) = lee_entero(n) => Some(ty_args("Option", vec![Some(ty(t))])),
        _ => envuelve(n).map(ty),
    }
}

/// Cómo se recorre una lista aquí, para quien lo pide como en otro lenguaje.
fn otro_orden(nombre: &str) -> Vec<Arreglo> {
    match nombre {
        "reversed" | "reverse" | "rev" => vec![Arreglo::nuevo("del_reves", "para ir del último al primero: for x in lista reversed")],
        "enumerate" => vec![Arreglo::nuevo("con_indice", "para saber por cuál va: for i, x in lista")],
        _ => vec![],
    }
}

/// Qué escribir en lugar de `x.to_i16()` o `x.as_i16()`, que ni un entero ni un texto tienen. `b`: su tipo.
pub(crate) fn otra_anchura(b: &T, nombre: &str) -> Vec<Arreglo> {
    if b.as_ref().is_some_and(|b| b.name == "List" || b.name == "Array") {
        return otro_orden(nombre);
    }
    let texto = b.as_ref().is_some_and(|b| b.name == "Text");
    if !texto && !b.as_ref().is_some_and(|b| b.name == "IntLit" || es_entero(&b.name)) {
        return vec![];
    }
    if nombre == "step_by" && !texto {
        return vec![Arreglo::nuevo("con_paso", "para ir de dos en dos: for i in 0..n step 2")];
    }
    if let ("abs", Some(b)) = (nombre, b) && !texto && b.name != "IntLit" {
        return vec![Arreglo::nuevo("sin_signo", format!("quítalo: un {} nunca es negativo", b.name))];
    }
    let Some(t) = pide_entero(nombre, "to_").or_else(|| pide_entero(nombre, "as_")) else { return vec![] };
    let m = t.to_lowercase();
    if texto {
        return vec![Arreglo::nuevo("leer_numero", format!("para leer el número que lleva escrito, x.parse_{m}(), que da un Option[{t}]"))];
    }
    vec![Arreglo::nuevo("convertir", format!("si cabe siempre, let y: {t} = x; para quedarte con los bits que caben, x.wrap_{m}()"))]
}

fn es_lista(t: &T) -> bool {
    t.as_ref().is_some_and(|x| x.name == "List")
}

impl<'a> Comprobador<'a> {
    pub(crate) fn expr(&mut self, e: &Expr, consume: bool, returning: bool) -> T {
        // Una vista que se consume (va a un campo, a una lista, a un parámetro propio o se devuelve) se guardaría
        // colgando de otro texto. Las variables lo miran en `mover`.
        if consume && !matches!(e.k, ExprK::Var(_)) && !e.es_fija() && self.vista_de(e).is_some() {
            self.vista_guardada(e.pos);
        }
        let trozo = matches!(e.k, ExprK::Field { .. } | ExprK::Index { .. });
        if !std::mem::replace(&mut self.ctx().en_lugar, trozo) {
            self.toca_prestada(e);
        }
        let t = self.expr_k(e, consume, returning);
        self.ctx().en_lugar = false;
        // Leer un campo o un elemento que no se copia, donde se consume: se mueve o es una copia escondida.
        if consume && matches!(e.k, ExprK::Field { .. } | ExprK::Index { .. }) && t.is_some() && !self.is_copy(&t) {
            self.consumir_lugar(e);
        }
        t
    }

    fn expr_k(&mut self, e: &Expr, consume: bool, returning: bool) -> T {
        match &e.k {
            // El que no cabe en I64 ya dice su tipo.
            ExprK::Int(n) => Some(if *n > i64::MAX as i128 { ty("U64") } else { intlit() }),
            ExprK::Float(_) => Some(floatlit()),
            ExprK::Str(_) => text_t(),
            ExprK::Bool(_) => bool_t(),
            ExprK::Unit => Some(ty("()")),
            ExprK::Extremo => Some(ty("U64")),
            ExprK::Var(n) => {
                if let Some(t) = self.ctx().esperan.remove(&(std::ptr::from_ref(e) as usize)) {
                    self.aprende(e, &t, true);
                }
                self.x_var(n, e.pos, consume, returning)
            }
            ExprK::Cte { tipo, .. } => {
                let t = Some(from_node(tipo));
                if consume && e.es_fija() && !e.es_sin_datos() && !self.ctx().constante && !self.is_copy(&t) {
                    self.copia_escondida(e, "una constante no se entrega");
                }
                t
            }
            ExprK::Ref(x) => {
                if !self.ctx().ref_ok {
                    self.err("E0403", "modo_de_paso", "'ref' solo va en un let (let x = ref lugar) o al devolver un préstamo con región", e.pos);
                } else if Self::root_var(x).is_none() && !x.es_fija() {
                    self.err("E0403", "modo_de_paso", "solo se presta una variable o una parte de ella", x.pos);
                }
                self.expr(x, false, false)
            }
            ExprK::Old { expr, .. } => {
                if !self.ctx().in_contract {
                    self.err("E0204", "old_fuera_de_contrato", "old(...) solo se usa en ensures", e.pos);
                }
                let al_salir = std::mem::take(&mut self.ctx().al_salir);
                let t = self.expr(expr, false, false);
                self.ctx().al_salir = al_salir;
                if self.tiene_param_sin_copia(&t) {
                    self.pide_param(&t, "old(...)", e.pos);
                }
                // Guardar al entrar algo que no se copia solo es copiarlo entero: reserva memoria.
                if t.is_some() && !self.is_copy(&t) {
                    self.need_effect("alloc", e.pos, "old(...) de algo que no se copia solo (usa old(x.len()) o un campo que se copie)");
                }
                t
            }
            // Un Array se escribe con una lista de exactamente N elementos: vive en la pila, sin alloc.
            ExprK::List(items) if let Some(a) = self.ctx().arrays.get(&(std::ptr::from_ref(e) as usize)).cloned() => self.literal_array(items, &a, e.pos),
            ExprK::List(items) => {
                if !items.is_empty() {
                    self.need_effect("alloc", e.pos, "una lista con elementos");
                }
                let n = self.ctx().miradas.len();
                let ts: Vec<T> = items.iter().map(|i| {
                    let t = self.expr(i, true, false);
                    self.mira_valor(i, &t);
                    t
                }).collect();
                self.ctx().miradas.truncate(n);
                for (i, t) in items.iter().zip(&ts) {
                    if Self::has_key(t) {
                        self.key_hidden(i.pos);
                    }
                }
                // El primero dice el tipo; lo que calle (`None`, `0.5`) lo dice otro o el sitio al que va la lista.
                let mut el = ts.iter().find(|t| t.is_some()).cloned().flatten();
                for t in &ts {
                    if abierto(&el) && self.compatible(t, &el) {
                        el = fundir(&el, t);
                    }
                }
                for (i, t) in items.iter().zip(&ts) {
                    if !self.compatible(&el, t) && !self.compatible(t, &el) && !self.mismo(&el, t) {
                        self.err_con("E0707", "tipos_incompatibles",
                                     format!("los elementos de una lista son del mismo tipo, y aquí hay {} y {}", rep(&el), rep(t)), i.pos, self.los_dos(&el, t));
                    }
                }
                // `[4, n]`: un número escrito toma el tipo del primero que lo dice.
                if es_intlit(&el) && let Some(otro) = ts.iter().find(|t| t.is_some() && !es_intlit(t)) {
                    el = otro.clone();
                }
                el = ts.iter().fold(el, |a, t| juntos(&a, t));
                Some(ty_args("List", vec![el]))
            }
            ExprK::Method { recv, nombre, args } if nombre == LLENA && let Some(a) = self.ctx().arrays.get(&(std::ptr::from_ref(e) as usize)).cloned() => {
                self.llena(recv, args, e.pos);
                self.err_con("E0707", "tipos_incompatibles", format!("[v; n] es una lista, y aquí va {}", rep(&Some(a.clone()))), e.pos,
                             vec![Arreglo::nuevo("array_lleno", "escribe Array.fill(v)")]);
                Some(a)
            }
            ExprK::Block(b) => {
                let acaban = self.coge_acaban(std::ptr::from_ref(e) as usize);
                self.ctx().acaban = (std::ptr::from_ref(b) as usize, acaban);
                self.block(b, consume, returning).0
            }
            ExprK::Unsafe { cuerpo, .. } => {
                let acaban = self.coge_acaban(std::ptr::from_ref(e) as usize);
                self.ctx().acaban = (std::ptr::from_ref(cuerpo) as usize, acaban);
                self.unsafe_fuera(e.pos);
                let antes = std::mem::replace(&mut self.ctx().en_unsafe, true);
                let t = self.block(cuerpo, consume, returning).0;
                self.ctx().en_unsafe = antes;
                t
            }
            ExprK::Unary { op: "-", expr } if es_el_menor(expr) => Some(intlit()),
            ExprK::Unary { op, expr } => {
                let t = self.expr(expr, false, false);
                if self.pide_param(&t, &format!("'{op}'"), expr.pos) {
                    return None;
                }
                if *op == "not" {
                    if !self.compatible(&bool_t(), &t) {
                        self.otro_tipo_llega(&bool_t(), &t, expr.pos, "'not'", self.lo_contrario(&t));
                        return None;
                    }
                    return bool_t();
                }
                if *op == "~" {
                    let b = self.base_of(&t);
                    if let Some(x) = &b && !es_entero(&x.name) && x.name != "IntLit" {
                        self.err("E0707", "tipos_incompatibles", format!("'~' necesita un entero y llega {x}"), expr.pos);
                    }
                    return b;
                }
                if let Some(x) = self.base_of(&t) && !es_numero(&x.name) {
                    self.err_con("E0707", "tipos_incompatibles", format!("'-' necesita un número y llega {x}"), expr.pos, self.en_una_cuenta(&t, &None));
                    return None;
                }
                // Sin signo, el menos solo valdría para el cero: el tipo del resultado es el de lo que se niega.
                if let Some(x) = self.base_of(&t) && x.name.starts_with('U') && es_entero(&x.name) {
                    let ancho = &x.name[1..];
                    let con = match ancho { "8" => "I16", "16" => "I32", _ => "I64" };
                    self.err_con("E0709", "negar_sin_signo", format!("un {} no tiene negativos: cambiarle el signo falla siempre, salvo si es cero", x.name), e.pos,
                                 vec![Arreglo::nuevo("con_signo", &format!("guárdalo antes en un tipo con signo: let x: {con} = ...;"))]);
                }
                t
            }
            ExprK::Bin { op, izq, der } => self.x_bin(op, izq, der, e.pos, false),
            ExprK::Field { base, nombre } => self.x_field(base, nombre, e.pos),
            ExprK::Index { base, idx } => {
                let bt = fijar_dentro(self.expr(base, false, false));
                self.elemento_de(base, &bt, idx, e.pos)
            }
            ExprK::Try(x) => {
                let ret = self.ctx().ret.name.clone();
                let es_or = |n: &str| n == "Option" || n == "Result";
                if !es_or(&ret) {
                    self.err_con("E0705", "interrogacion", "'?' solo se usa en funciones que devuelven Option o Result", e.pos,
                                 vec![Arreglo::nuevo("recoger_aqui", "recógelo aquí: let Some(x) = … else { … };, o let Ok(x) si es un Result")]);
                }
                let t = fijar_dentro(self.expr(x, true, false));
                match &self.base_of(&t) {
                    Some(tt) if es_or(&tt.name) => {
                        if tt.name != ret && es_or(&ret) {
                            let como = if tt.name == "Option" { "let Some(x) = … else { return Err(…); };" } else { "let Ok(x) = … else { return None; };" };
                            self.err_con("E0705", "interrogacion", format!("'?' sobre {} dentro de una función que devuelve {ret}", tt.name), e.pos,
                                         vec![Arreglo::nuevo("recoger_aqui", como)]);
                        }
                        // El error se devuelve tal cual: tiene que ser del mismo tipo.
                        let suyo = self.ctx().ret.args.get(1).cloned().flatten();
                        let llega = tt.args.get(1).cloned().flatten();
                        if tt.name == ret && suyo.is_some() && llega.is_some() && !abierto(&llega) && suyo != llega {
                            self.err("E0705", "interrogacion", format!("'?' devuelve un error {}, y los de esta función son {}", rep(&llega), rep(&suyo)), e.pos);
                        }
                        tt.args.first().cloned().flatten()
                    }
                    _ => None,
                }
            }
            ExprK::RecordLit { nombre, campos } => self.x_recordlit(nombre, campos, e.pos),
            ExprK::Call { callee, args } => self.x_call(callee, args, e.pos),
            ExprK::Method { recv, nombre, args } => self.x_method(recv, nombre, args, e.pos),
            ExprK::If { cond, then, els } => {
                let acaban = self.coge_acaban(std::ptr::from_ref(e) as usize);
                let ct = self.expr(cond, false, false);
                // El `if` de un `while a and let …`, que da una vuelta mientras todo se cumpla.
                let de_while = els.as_ref().is_some_and(|b| matches!(b.stmts[..], [Stmt::Sale { a: Salto::Rompe, pos }] if pos == e.pos));
                let suya = if de_while { "la condición de while" } else { "la condición de if" };
                let que = e.pregunta().map_or(suya.into(), |n| format!("lo que mira {n}"));
                self.expect_type(&bool_t(), &ct, cond.pos, &que);
                let start = self.ctx().moved.clone();
                self.ctx().acaban = (std::ptr::from_ref(then) as usize, acaban.clone());
                let (t1, d1) = self.block(then, consume, returning);
                let after_then = std::mem::replace(&mut self.ctx().moved, start);
                let (mut t2, mut d2) = (None, false);
                if let Some(b) = els {
                    self.ctx().acaban = (std::ptr::from_ref(b) as usize, acaban);
                    (t2, d2) = self.block(b, consume, returning);
                }
                let after_else = self.ctx().moved.clone();
                self.ctx().moved = if d1 && !d2 {
                    after_else
                } else if d2 && !d1 {
                    after_then
                } else {
                    after_then.union(&after_else).copied().collect()
                };
                if let Some(b) = els
                    && !d1 && !d2 && !self.descartados.contains(&e.pos) {
                        let pos = b.cola.as_ref().map_or(b.pos, |c| c.pos);
                        self.check_rama(&t1, &t2, pos);
                    }
                if els.is_none() {
                    return self.sin_else(e, then, t1, d1);
                }
                if sin_fijar(&t1) { fundir(&t1, &t2) } else if t1.is_some() { juntos(&t1, &t2) } else { t2 }
            }
            ExprK::While { cond, cuerpo } => {
                self.abre_bucle();
                let ct = self.expr(cond, false, false);
                self.expect_type(&bool_t(), &ct, cond.pos, "la condición de while");
                self.loop_body(cuerpo);
                Some(ty("()"))
            }
            ExprK::For { cual, cambia, var, inicio, fin, paso, cuerpo, par, .. } => {
                if let Some(con) = par {
                    self.need_effect("par", e.pos, "par for");
                    for (n, npos) in con {
                        match self.lookup(n) {
                            None => self.err_con("E0101", "nombre_no_definido", format!("'{n}' no está definido"), *npos, self.otro_valor(n, *npos)),
                            Some(v) if !matches!(self.base_of(&v.ty), Some(x) if x.name == "List" || x.name == "Array") => {
                                self.err("E0707", "tipos_incompatibles", format!("with mut lleva listas, y '{n}' es {}", rep(&v.ty)), *npos);
                            }
                            // Su condición se miraría a medio llenar, y desde varios hilos.
                            Some(v) if self.base_of(&v.ty) != v.ty => {
                                self.err_con("E0707", "tipos_incompatibles", format!("with mut lleva listas sin condición, y '{n}' es {}", rep(&v.ty)), *npos,
                                             vec![Arreglo::nuevo("condicion_al_final", format!("llena una variable de tipo {} y dale la condición después: {}(variable)", rep(&self.base_of(&v.ty)), rep(&v.ty)))]);
                            }
                            Some(_) => {}
                        }
                    }
                    self.reglas_par(var, con, fin.is_some(), cuerpo, e.pos);
                }
                let st = fijar_dentro(self.expr(inicio, false, false));
                let el;
                if let Some(f) = fin {
                    let et = self.expr(f, false, false);
                    for (side, t) in [(inicio.pos, &st), (f.pos, &et)] {
                        let n = self.base_of(t).map(|x| x.name).unwrap_or_default();
                        if es_floatlit(t) || es_flotante(&n) {
                            self.err_con("E0707", "tipos_incompatibles", "un rango a..b necesita enteros, no números con decimales", side, self.en_un_rango(t));
                            break;
                        }
                        if t.is_some() && !es_intlit(t) && !es_entero(&self.base_of(t).unwrap().name) {
                            self.err_con("E0707", "tipos_incompatibles", "un rango a..b necesita números", side, self.en_un_rango(t));
                        }
                    }
                    el = if st.is_some() && !es_intlit(&st) {
                        juntos(&self.base_of(&st), &self.base_of(&et))
                    } else if et.is_some() && !es_intlit(&et) {
                        et.clone()
                    } else {
                        Some(ty("I64"))
                    };
                } else {
                    let b = self.base_of(&st);
                    if matches!(&b, Some(x) if x.name != "List" && x.name != "Array") {
                        self.err_con("E0707", "tipos_incompatibles",
                                     format!("for recorre una lista o un rango a..b, y esto es {}", rep(&st)), inicio.pos, self.al_recorrer(&st));
                    }
                    el = elem(&b);
                }
                if let Some(p) = paso {
                    self.paso(p);
                }
                if *cambia && fin.is_some() {
                    self.err_con("E0707", "tipos_incompatibles", "'for mut' cambia los elementos de una lista, y esto es un rango a..b", inicio.pos,
                                 vec![Arreglo::nuevo("sin_mut", format!("quita el mut: for {var} in a..b"))]);
                } else if *cambia && st.is_some() {
                    self.se_presta_con_mut(inicio, "for mut");
                }
                let suelta = Self::root_var(inicio).is_none() && self.vista_de(inicio).is_none();
                let recorridas = if fin.is_some() || *cambia {
                    vec![]
                } else if suelta {
                    self.partes_que_mira(inicio)
                } else {
                    Self::root_var(inicio).and_then(|n| self.lookup(n)).map(|v| Self::mirada(&v, inicio)).into_iter().collect::<Vec<_>>()
                };
                // La variable de un `for` sobre una lista es un préstamo de cada elemento (si no se copia solo).
                let vista = if fin.is_some() || *cambia || self.is_copy(&el) {
                    None
                } else if suelta {
                    Some((self.lo_que_mira(inicio), recorridas.clone()))
                } else {
                    Some((self.origenes_de(inicio), self.sitios_de(inicio)))
                };
                if cual.is_some() && fin.is_some() {
                    self.err_con("E0707", "tipos_incompatibles", "'for i, x in' recorre una lista, y esto es un rango a..b", inicio.pos,
                                 vec![Arreglo::nuevo("una_variable", format!("deja solo una: for {var} in a..b"))]);
                }
                if cual.as_ref() == Some(var) {
                    self.err("E0102", "nombre_duplicado", format!("'{var}' está dos veces en el mismo for"), e.pos);
                }
                let prestadas = self.ctx().prestadas.len();
                if *cambia {
                    self.presta_a(inicio, var, 0);
                }
                self.push();
                if let Some(c) = cual {
                    let mut v = self.nueva_var(c, false, Modo::Own, Some(ty("U64")));
                    v.viene = Viene::Cuenta;
                    self.declare(v);
                }
                let mut v = self.nueva_var(var, *cambia, if *cambia { Modo::Mut } else { Modo::Own }, el);
                v.viene = if fin.is_some() { Viene::Cuenta } else { Viene::Vuelta };
                if let Some((o, s)) = vista {
                    v.vista = true;
                    v.puntero = true;
                    v.origenes = o;
                    v.sitios = s;
                }
                self.declare(v);
                let n = self.ctx().recorridas.len();
                self.ctx().recorridas.extend(recorridas);
                let antes = self.ctx().par;
                self.ctx().par = antes || par.is_some();
                self.abre_bucle();
                self.loop_body(cuerpo);
                self.ctx().par = antes;
                self.ctx().recorridas.truncate(n);
                self.ctx().prestadas.truncate(prestadas);
                self.pop();
                Some(ty("()"))
            }
            ExprK::Match { subj, brazos } => {
                let acaban = self.coge_acaban(std::ptr::from_ref(e) as usize);
                let de_fuera: Vec<u64> = acaban.iter().map(|a| a.0).collect();
                // El valor de un `unsafe` es de quien lo mira, como el de una llamada.
                let lugar = subj.con_mut();
                let antes = self.ctx().en_condicion;
                if e.es_seguido() {
                    self.ctx().en_condicion = Some((self.uids, "lo que mira un 'let' de detrás de otra condición"));
                }
                let st = self.expr(lugar.unwrap_or(subj), matches!(subj.k, ExprK::Unsafe { .. }), false);
                self.ctx().en_condicion = antes;
                if e.es_in() {
                    self.niega_la_cuenta(subj, "in");
                }
                if let (Some(l), Some(_)) = (lugar, &st) {
                    self.se_presta_con_mut(l, "mut");
                }
                let st = fijar_dentro(st);
                let subj_origenes = (Self::root_var(subj).is_some() || self.vista_de(subj).is_some()).then(|| (self.origenes_de(subj), self.sitios_de(subj)))
                    .or_else(|| Some((self.lo_que_mira(subj), self.sitios_de(subj))).filter(|(o, _)| !o.is_empty() && !matches!(subj.k, ExprK::Unsafe { .. })))
                    .filter(|_| lugar.is_none());
                let propia = if lugar.is_none() { self.se_puede_sacar(subj) } else { None };
                let start = self.ctx().moved.clone();
                let mut results = Vec::new();
                let mut t_out = None;
                for (k, b) in brazos.iter().enumerate() {
                    self.ctx().moved = start.clone();
                    let brazo = propia.is_some().then(|| self.abre_brazo());
                    self.push();
                    self.pattern(&b.patron, &st);
                    if let Some(l) = lugar {
                        self.presta_dentro(l);
                    }
                    let en_lugar = Self::root_var(subj).is_some();
                    self.ctx().scopes.last_mut().unwrap().values_mut().for_each(|v| v.dentro = en_lugar);
                    // Lo ligado de un lugar es un préstamo de ese lugar; lo de un temporal se mueve.
                    if let Some((o, s)) = &subj_origenes {
                        let copia: Vec<bool> = self.ctx().scopes.last().unwrap().values().map(|v| v.ty.clone()).collect::<Vec<_>>()
                            .iter().map(|t| self.is_copy(t)).collect();
                        for (v, c) in self.ctx().scopes.last_mut().unwrap().values_mut().zip(copia) {
                            if !c {
                                v.vista = true;
                                v.puntero = true;
                                v.origenes = o.clone();
                                v.sitios = s.clone();
                                v.saca = brazo;
                            }
                        }
                    }
                    if let Some(c) = &b.si {
                        let hasta = Some(self.uids);
                        let suya = hasta.map(|u| (u, "la condición de detrás de un patrón"));
                        let antes = (std::mem::replace(&mut self.ctx().en_condicion, suya), self.ctx().solo_mira);
                        // Con `_` detrás, lo que cambie ya no lo mira ningún otro caso.
                        if brazos[k + 1..].iter().any(|b| b.si.is_some() || !matches!(b.patron.k, PatronK::Wild)) {
                            self.ctx().solo_mira = hasta;
                        }
                        let ct = self.expr(c, false, false);
                        (self.ctx().en_condicion, self.ctx().solo_mira) = antes;
                        self.expect_type(&bool_t(), &ct, c.pos, "la condición de detrás de un patrón");
                    }
                    self.llega_al_caso(&acaban, &b.cuerpo);
                    let t = self.expr(&b.cuerpo, consume, returning);
                    self.apunta_lo_que_mira(&b.cuerpo);
                    self.pop();
                    // Las que nombra el caso se usan después de que se quede lo que mira.
                    if let Some(v) = &propia {
                        self.cierra_brazo(v, b);
                    }
                    self.vuelven(&de_fuera);
                    if t_out.is_none() {
                        t_out = t.clone();
                    } else if let (true, ExprK::Block(then)) = (b.pos == e.pos, &brazos[0].cuerpo.k) {
                        // El otro caso de un `if let` sin `else` está en el sitio del `let`.
                        t_out = self.sin_else(e, then, t_out, false);
                    } else if !self.descartados.contains(&e.pos) {
                        self.check_rama(&t_out, &t, b.cuerpo.pos);
                    }
                    t_out = if sin_fijar(&t_out) { fundir(&t_out, &t) } else { juntos(&t_out, &t) };
                    // De un brazo que sale con `return`, `break` o `continue` no se llega a lo de detrás.
                    if !b.cuerpo.sale() || e.sale() {
                        results.push(self.ctx().moved.clone());
                    }
                }
                self.ctx().moved = if results.is_empty() { start } else { results.into_iter().flatten().collect() };
                self.exhaustive(brazos, &st, e.pos);
                t_out
            }
        }
    }

    fn x_var(&mut self, n: &str, pos: Pos, consume: bool, returning: bool) -> T {
        if n == "Key" || es_llave_kind(n) {
            self.err_con("E0301", "llave_fabricada", "las llaves no se fabrican: solo existen las que el sistema entrega a main", pos,
                         vec![Arreglo::nuevo("recibir_llave", "añade un parámetro Key[...] a main y pásala hasta aquí")]);
            return None;
        }
        if n == "None" {
            return Some(ty_args("Option", vec![None]));
        }
        let Some(v) = self.lookup(n) else {
            if n == "result" {
                self.err("E0101", "nombre_no_definido", "'result' solo existe dentro de ensures", pos);
            } else if self.fns.contains_key(n) {
                self.err("E0101", "nombre_no_definido", format!("'{n}' es una función: llámala con ()"), pos);
            } else {
                self.err_con("E0101", "nombre_no_definido", format!("'{n}' no está definido"), pos, self.otro_valor(n, pos));
            }
            return None;
        };
        self.check_not_moved(&v, pos);
        if self.ctx().al_salir {
            self.ctx().lee_al_salir.push((v.clone(), pos));
        }
        if consume {
            self.mover(&v, pos, returning);
        }
        v.ty
    }

    /// `entrega`: en `l += m`, si los elementos de `m` pasan a `l`.
    pub(crate) fn x_bin(&mut self, op: &str, izq: &Expr, der: &Expr, pos: Pos, entrega: bool) -> T {
        let lt = self.expr(izq, false, false);
        let n = self.ctx().miradas.len();
        self.mira_valor(izq, &lt);
        if ["==", "!=", "<", "<=", ">", ">="].contains(&op) {
            self.niega_la_cuenta(izq, op);
            self.se_espera(der, &lt);
        } else if op == "+" && self.es_de_otro(izq) {
            // Dos listas que se juntan son de lo mismo.
            self.se_espera(der, &lt);
        }
        let rt = self.expr(der, entrega, false);
        self.ctx().miradas.truncate(n);
        self.aprende(izq, &rt, op == "+" && self.es_de_otro(der));
        if op == "+" {
            self.aprende(der, &lt, false);
        }
        // `[1] + [2]` sigue sin decir de qué son sus números.
        let escritas = op == "+" && crate::tipado::es_lista_escrita(izq) && crate::tipado::es_lista_escrita(der);
        let abierta = (escritas && sin_fijar(&lt) && sin_fijar(&rt)).then(|| fundir(&lt, &rt));
        // Lo escrito toma el tipo del otro lado, también dentro de una lista o de un `Some`: `[0.5] + l`.
        let toma = |c: &Self, a: &T, b: &T| abierto(a) && !es_floatlit(a) && !sin_fijar(b) && c.compatible(b, a);
        let (lt, rt) = if toma(self, &lt, &rt) { (rt.clone(), rt) }
            else if toma(self, &rt, &lt) { (lt.clone(), lt) }
            else { (fijar_dentro(lt), fijar_dentro(rt)) };
        if op == "and" || op == "or" {
            let w = format!("'{op}'");
            self.expect_type(&bool_t(), &lt, izq.pos, &w);
            self.expect_type(&bool_t(), &rt, der.pos, &w);
            return bool_t();
        }
        if op == "+" && (es_lista(&self.base_of(&lt)) || es_lista(&self.base_of(&rt))) {
            let t = self.junta_listas((izq, &lt), (der, &rt), pos, entrega);
            return abierta.unwrap_or(t);
        }
        // Dos valores de un mismo `T: Ord` se comparan; el resto de tipos se mira debajo.
        if self.es_num(&lt) || self.es_num(&rt) {
            return self.x_bin_num(op, (izq, &lt), (der, &rt), pos);
        }
        let comparable = ["==", "!=", "<", "<=", ">", ">="].contains(&op) && self.es_ordenable(&lt) && self.es_ordenable(&rt);
        if comparable {
        } else if self.pide_param(&lt, &format!("'{op}'"), izq.pos) || self.pide_param(&rt, &format!("'{op}'"), der.pos) {
            return if ["==", "!=", "<", "<=", ">", ">="].contains(&op) { bool_t() } else { None };
        }
        if ["==", "!=", "<", "<=", ">", ">="].contains(&op) {
            if lt.is_some() && rt.is_some() && !(self.compatible(&lt, &rt) || self.compatible(&rt, &lt)) {
                self.err_con("E0707", "tipos_incompatibles", format!("no se puede comparar {} con {}", rep(&lt), rep(&rt)), pos, self.al_comparar(op, &lt, &rt));
            } else if op != "==" && op != "!=" {
                if let Some(t) = [&lt, &rt].into_iter().find(|t| !self.tiene_orden(t)) {
                    self.err("E0707", "tipos_incompatibles", format!("{} no se ordena: '{op}' compara números, Bool, textos y listas de ellos", rep(t)), pos);
                }
            }
            return bool_t();
        }
        let (bl, br) = (self.base_of(&lt), self.base_of(&rt));
        if op == "+" && (bl == text_t() || br == text_t()) {
            self.need_effect("alloc", pos, "juntar textos con +");
            if bl.is_some() && br.is_some() && (bl != text_t() || br != text_t()) {
                let otro = if bl == text_t() { &br } else { &bl };
                // De un `Option` se saca antes: con `.to_text()` saldría `Some(…)`.
                let metido = otro.as_ref().is_some_and(|o| o.name == "Option" || o.name == "Result");
                let como = if metido { self.otra_forma(&text_t(), otro) } else { vec![Arreglo::nuevo("convertir", "añade .to_text() al número")] };
                self.err_con("E0707", "tipos_incompatibles", "solo se suma Text con Text; usa .to_text() para convertir", pos, como);
            }
            return text_t();
        }
        for (side, t, otro) in [(izq.pos, &bl, &br), (der.pos, &br, &bl)] {
            if let Some(x) = t
                && !es_numero(&x.name) {
                    self.err_con("E0707", "tipos_incompatibles", format!("'{op}' necesita números y llega {x}"), side, self.en_una_cuenta(t, otro));
                }
        }
        // Con decimales: los dos lados con decimales y del mismo tipo, y sin '%'.
        let decimal = |t: &T| t.as_ref().is_some_and(|x| es_flotante(&x.name) || x.name == "FloatLit");
        let entero = |t: &T| t.as_ref().is_some_and(|x| es_entero(&x.name) || x.name == "IntLit");
        if decimal(&bl) || decimal(&br) {
            if !matches!(op, "+" | "-" | "*" | "/") {
                self.err("E0707", "tipos_incompatibles", format!("'{op}' no se usa con números con decimales"), pos);
            } else if entero(&bl) || entero(&br) {
                self.err_con("E0707", "tipos_incompatibles", "no se mezclan enteros y números con decimales: convierte con .to_f64()", pos,
                             vec![Arreglo::nuevo("convertir", "añade .to_f64() al entero")]);
            } else if let (Some(a), Some(b)) = (&bl, &br)
                && es_flotante(&a.name) && es_flotante(&b.name) && a.name != b.name {
                    self.err("E0707", "tipos_incompatibles", "no se mezclan F32 y F64: convierte con .to_f64() o .to_f32()", pos);
                }
            return [&bl, &br].into_iter().find(|t| t.as_ref().is_some_and(|x| es_flotante(&x.name))).cloned().unwrap_or(Some(floatlit()));
        }
        // Al desplazar, el tipo lo pone lo que se desplaza; cuántos bits, un entero cualquiera.
        if op == "<<" || op == ">>" {
            if let (Some(t), ExprK::Int(n)) = (&bl, &der.escrito().k)
                && let Some((_, max)) = crate::tipos::rango(&t.name) {
                    let bits = if t.name.starts_with('I') { 129 - max.leading_zeros() } else { 128 - max.leading_zeros() } as i128;
                    if *n >= bits {
                        // Uno en el que quepa, con el mismo signo; de 64 en adelante no lo hay.
                        let signo = &t.name[..1];
                        let ancho = [32, 64].into_iter().find(|b| *n < *b);
                        self.err_con("E0708", "desplazamiento_fuera", format!("un {} tiene {bits} bits: desplazarlo {n} siempre falla", t.name), pos,
                                     ancho.map(|b| Arreglo::nuevo("ensanchar", format!("guárdalo antes en un tipo más ancho: let x: {signo}{b} = ...;"))).into_iter().collect());
                    }
                }
            return if bl.is_some() { bl } else { None };
        }
        if (op == "/" || op == "%") && matches!(der.escrito().k, ExprK::Int(0)) {
            self.err("E0712", "entre_cero", "dividir entre 0 falla siempre", pos);
        }
        let mut enteros = [&bl, &br].into_iter().filter(|t| t.as_ref().is_some_and(|x| es_entero(&x.name)));
        match (enteros.next(), enteros.next()) {
            // Las que dan la vuelta la dan en el tipo de la izquierda.
            (Some(a), Some(b)) if !matches!(op, "+%" | "-%" | "*%") => juntos(a, b),
            (Some(a), _) => a.clone(),
            _ if es_intlit(&lt) || es_intlit(&rt) => Some(intlit()),
            _ => None,
        }
    }

    /// `a + b` entre listas: las dos de lo mismo, y de algo que se copia sin reservar memoria. Una escrita entre `[ ]`
    /// toma el tipo de la otra: en `l + [1, 2]`, el de `l`; y en `[4] + [n]`, el de `n`. Si la de la derecha se entrega, vale
    /// con lo que sea.
    fn junta_listas(&mut self, (izq, lt): (&Expr, &T), (der, rt): (&Expr, &T), pos: Pos, entrega: bool) -> T {
        self.need_effect("alloc", pos, "juntar listas con +");
        let (bl, br) = (self.base_of(lt), self.base_of(rt));
        let (Some(x), Some(y)) = (&bl, &br) else { return bl.or(br) };
        if x.name != "List" || y.name != "List" {
            self.err_con("E0707", "tipos_incompatibles", "una lista solo se suma con otra lista", pos,
                         vec![Arreglo::nuevo("usar_push", "para añadir un elemento: lista.push(x);")]);
            return if x.name == "List" { bl } else { br };
        }
        // De una `List` que no dice de qué es ya se ha dicho que le falta.
        let (a, b) = (x.args.first().cloned().flatten(), y.args.first().cloned().flatten());
        let escrita = crate::tipado::es_lista_escrita;
        let vale = self.mismo(&a, &b) || escrita(der) && self.compatible(&a, &b) || escrita(izq) && self.compatible(&b, &a);
        let sale = if crate::tipado::manda_derecho(izq, der) { &br } else { &bl };
        if !vale {
            self.err("E0707", "tipos_incompatibles", format!("solo se suman listas de lo mismo, y aquí hay {} y {}", rep(&bl), rep(&br)), pos);
        } else if !entrega && (!self.cabe_en_la_pila(&a, &mut Vec::new()) || !self.cabe_en_la_pila(&b, &mut Vec::new())) {
            self.err_con("E0707", "tipos_incompatibles", format!("'+' junta listas de cosas que se copian sin reservar memoria, y esto es {}", rep(sale)), pos,
                         vec![Arreglo::nuevo("usar_suma", "añade una a la otra, que se entrega: lista += otra;")]);
        } else {
            self.literales(der, &bl, false);
            self.literales(izq, &br, false);
        }
        sale.clone()
    }

    fn x_field(&mut self, base: &Expr, nombre: &str, pos: Pos) -> T {
        if let ExprK::Var(b) = &base.k
            && self.enums.contains_key(b) && self.lookup(b).is_none() {
                return self.enum_ctor(b, nombre, &[], pos);
            }
        let t = fijar_dentro(self.expr(base, false, false));
        self.campo_de(&t, nombre, pos)
    }

    /// El tipo de `base[idx]`, con `base` de tipo `bt`.
    pub(crate) fn elemento_de(&mut self, base: &Expr, bt: &T, idx: &Expr, pos: Pos) -> T {
        let n = self.ctx().miradas.len();
        self.mira(base);
        let it = self.expr(idx, false, false);
        self.ctx().miradas.truncate(n);
        self.expect_type(&Some(ty("U64")), &it, idx.pos, "el índice");
        let b = self.base_of(bt);
        if matches!(&b, Some(x) if x.name != "List" && x.name != "Array") {
            let arreglos = self.al_indexar(bt);
            self.err_con("E0707", "tipos_incompatibles", format!("solo las listas se indexan con [ ] y esto es {}", rep(bt)), pos, arreglos);
            return None;
        }
        elem(&b)
    }

    /// `l[a..b]`: una lista nueva con los elementos de `l` desde `a` hasta antes de `b`, copiados sin reservar para ellos.
    fn trozo_de(&mut self, base: &Expr, args: &[Arg], pos: Pos) -> T {
        let bt = fijar_dentro(self.expr(base, false, false));
        let n = self.ctx().miradas.len();
        self.mira(base);
        for (a, que) in args.iter().zip(["el principio del trozo", "el final del trozo"]) {
            if a.expr.hasta_el_final().is_some() {
                continue;
            }
            let t = self.expr(&a.expr, false, false);
            self.expect_type(&Some(ty("U64")), &t, a.pos, que);
        }
        self.ctx().miradas.truncate(n);
        self.need_effect("alloc", pos, "sacar un trozo de una lista");
        let b = self.base_of(&bt)?;
        if b.name != "List" && b.name != "Array" {
            let como = if b.name == "Text" { vec![Arreglo::nuevo("usar_bytes", "corta sus bytes: t.bytes()[a..b].utf8()")] } else { self.al_indexar(&bt) };
            self.err_con("E0707", "tipos_incompatibles", format!("solo se saca un trozo con [a..b] de una lista, y esto es {}", rep(&bt)), pos, como);
            return None;
        }
        let el = b.args.first().cloned().flatten();
        if !self.cabe_en_la_pila(&el, &mut Vec::new()) {
            self.err_con("E0707", "tipos_incompatibles", format!("[a..b] saca trozos de listas de cosas que se copian sin reservar memoria, y esto es {}", rep(&bt)), pos,
                         vec![Arreglo::nuevo("usar_push", "cópialas una a una: for i in a..b { trozo.push(l[i].copy()); }")]);
        }
        Some(ty_args("List", vec![el]))
    }

    /// `[v; n]`: una lista de `n` copias de `v`, hechas sin reservar para ellas. `v` se calcula una vez.
    fn llena(&mut self, v: &Expr, args: &[Arg], pos: Pos) -> T {
        self.need_effect("alloc", pos, "una lista con elementos");
        let el = self.expr(v, false, false);
        let n = self.ctx().miradas.len();
        self.mira_valor(v, &el);
        for a in args {
            let t = self.expr(&a.expr, false, false);
            self.expect_type(&Some(ty("U64")), &t, a.pos, "cuántos lleva la lista");
            self.literales(&a.expr, &Some(ty("U64")), false);
        }
        self.ctx().miradas.truncate(n);
        if el.is_some() && !self.cabe_en_la_pila(&el, &mut Vec::new()) {
            self.err_con("E0707", "tipos_incompatibles", format!("[v; n] repite cosas que se copian sin reservar memoria, y esto es {}", rep(&el)), pos,
                         vec![Arreglo::nuevo("usar_push", "añádelas una a una: for _ in 0..n { lista.push(v.copy()); }")]);
        }
        Some(ty_args("List", vec![el]))
    }

    /// El tipo de un campo de algo de tipo `t`.
    pub(crate) fn campo_de(&mut self, t: &T, nombre: &str, pos: Pos) -> T {
        let bt = self.base_of(t)?;
        if let Some(r) = self.records.get(&bt.name) {
            if let Some(c) = r.campos.iter().find(|c| c.nombre == nombre) {
                let sol = self.solucion_de(&Some(bt.clone()));
                return sustituir(&Some(from_node(&c.tipo)), self.params_de(&bt.name), &sol);
            }
            self.err_con("E0101", "nombre_no_definido", format!("'{}' no tiene el campo '{nombre}'", bt.name), pos, self.otro_campo(&Some(bt.clone()), nombre, pos));
            return None;
        }
        self.err_con("E0707", "tipos_incompatibles", format!("{bt} no tiene campos"), pos, self.otro_campo(&Some(bt.clone()), nombre, pos));
        None
    }

    /// Lo que da un `if` sin `else`: nada, porque si no se cumple no hay de dónde sacarlo. Es un error que su rama dé algo
    /// y ese valor se use.
    fn sin_else(&mut self, e: &Expr, then: &Bloque, t: T, sale: bool) -> T {
        if t.is_none() && !sale {
            return None;
        }
        if t.is_some() && t != unit_t() && !self.descartados.contains(&e.pos) {
            let pos = then.cola.as_ref().map_or(then.pos, |c| c.pos);
            self.err_con("E0707", "tipos_incompatibles", format!("un 'if' sin 'else' no da ningún valor, y aquí se usa el de su rama, {}", rep(&t)), pos,
                         vec![Arreglo::nuevo("poner_else", "añade un else que dé el valor cuando no se cumple la condición")]);
            return None;
        }
        unit_t()
    }

    /// Las ramas de un `if` o un `match` cuyo valor se usa dan el mismo tipo (o uno que vale por el otro).
    fn check_rama(&mut self, primera: &T, otra: &T, pos: Pos) {
        if !self.compatible(primera, otra) && !self.compatible(otra, primera) && !self.mismo(primera, otra) {
            self.err_con("E0707", "tipos_incompatibles", format!("las ramas dan tipos distintos: la primera, {}, y esta, {}", rep(primera), rep(otra)), pos,
                         self.los_dos(primera, otra));
        }
    }

    fn x_recordlit(&mut self, nombre: &str, campos: &[(String, Expr, Pos)], pos: Pos) -> T {
        if nombre == "Key" || es_llave_kind(nombre) {
            self.err("E0301", "llave_fabricada", "las llaves no se fabrican", pos);
            return None;
        }
        let Some(rec) = self.records.get(nombre).copied() else {
            self.err_con("E0101", "nombre_no_definido", format!("no existe el registro '{nombre}'"), pos, self.otro_registro(nombre, pos));
            for (_, fe, _) in campos {
                self.expr(fe, true, false);
            }
            return None;
        };
        let want: Vec<(String, T)> = rec.campos.iter().map(|c| (c.nombre.clone(), Some(from_node(&c.tipo)))).collect();
        let mut got: Vec<String> = Vec::new();
        let params = self.params_de(nombre);
        let mut sol = Solucion::new();
        let mut llegan: Vec<(&str, T, T, &Expr)> = Vec::new();
        let n = self.ctx().miradas.len();
        for (fname, fe, _) in campos {
            if let Some((_, wt)) = want.iter().find(|(n, _)| n == fname) {
                self.espera_sin(fe, wt, params);
            }
            let t = self.expr(fe, true, false);
            self.mira_valor(fe, &t);
            match want.iter().find(|(n, _)| n == fname) {
                None => {
                    let quedan = want.iter().map(|(n, _)| n.as_str()).filter(|n| !campos.iter().any(|c| c.0 == *n));
                    self.err_con("E0704", "campos", format!("'{nombre}' no tiene el campo '{fname}'"), fe.pos, quiere_decir(fname, quedan));
                }
                Some((_, wt)) if !params.is_empty() => {
                    self.casar(wt, &t, params, &mut sol);
                    llegan.push((fname, wt.clone(), t, fe));
                }
                Some((_, wt)) => {
                    self.expect_type(wt, &t, fe.pos, &format!("el campo '{fname}'"));
                    self.literales(fe, wt, false);
                }
            }
            if got.contains(fname) {
                self.err("E0704", "campos", format!("campo '{fname}' repetido"), fe.pos);
            }
            got.push(fname.clone());
        }
        self.ctx().miradas.truncate(n);
        let missing: Vec<&str> = want.iter().filter(|(n, _)| !got.contains(n)).map(|(n, _)| n.as_str()).collect();
        if !missing.is_empty() {
            self.err("E0704", "campos", format!("faltan campos en '{nombre}': {}", missing.join(", ")), pos);
        }
        for (n, wt, t, fe) in &llegan {
            self.expect_generico(wt, t, fe, params, &sol, fe.pos, &format!("el campo '{n}'"));
        }
        self.check_solucion(params, &sol, pos);
        Some(ty_args(nombre, params.iter().map(|p| sol.get(&p.0).cloned().flatten()).collect()))
    }

    /// `let Par { primero, segundo } = p;`: el registro se entrega y cada campo queda en su variable. Se nombran todos:
    /// el que no se quiere, con `_`.
    pub(crate) fn x_abre(&mut self, tipo: &str, campos: &[CampoAbierto], valor: &Expr, pos: Pos) {
        let t = self.expr(valor, true, false);
        let b = self.base_of(&t);
        let mut tipos: Vec<(String, T)> = Vec::new();
        match self.records.get(tipo).copied() {
            None => self.err_con("E0101", "nombre_no_definido", format!("no existe el registro '{tipo}'"), pos, self.otro_registro(tipo, pos)),
            Some(_) if b.as_ref().is_some_and(|b| b.name != tipo) => {
                self.err("E0707", "tipos_incompatibles", format!("se abre un {tipo} y llega {}", rep(&t)), valor.pos);
            }
            Some(rec) => {
                let (params, sol) = (self.params_de(tipo), self.solucion_de(&b));
                tipos = rec.campos.iter().map(|c| (c.nombre.clone(), sustituir(&Some(from_node(&c.tipo)), params, &sol))).collect();
                for (i, c) in campos.iter().enumerate() {
                    if !tipos.iter().any(|(n, _)| *n == c.campo) {
                        let quedan = tipos.iter().map(|(n, _)| n.as_str()).filter(|n| !campos.iter().any(|d| d.campo == *n));
                        self.err_con("E0704", "campos", format!("'{tipo}' no tiene el campo '{}'", c.campo), c.pos, quiere_decir(&c.campo, quedan));
                    } else if campos[..i].iter().any(|d| d.campo == c.campo) {
                        self.err("E0704", "campos", format!("campo '{}' repetido", c.campo), c.pos);
                    } else if c.var.is_some() && campos[..i].iter().any(|d| d.var == c.var) {
                        self.err("E0102", "nombre_duplicado", format!("'{}' está dos veces al abrir '{tipo}'", c.var.as_deref().unwrap_or("_")), c.pos);
                    }
                }
                let faltan: Vec<&str> = tipos.iter().map(|(n, _)| n.as_str()).filter(|n| !campos.iter().any(|c| c.campo == *n)).collect();
                if !faltan.is_empty() {
                    let resto = faltan.iter().map(|n| format!("{n}: _")).collect::<Vec<_>>().join(", ");
                    self.err_con("E0704", "campos", format!("al abrir '{tipo}' faltan campos: {}", faltan.join(", ")), pos,
                                 vec![Arreglo::nuevo("descartar", format!("si no hacen falta, escribe {resto}"))]);
                }
            }
        }
        for c in campos {
            let t = tipos.iter().find(|(n, _)| *n == c.campo).and_then(|(_, t)| t.clone());
            if let Some(n) = &c.var {
                let mut v = self.nueva_var(n, c.mutable, Modo::Own, t);
                v.viene = Viene::Campo;
                self.declare(v);
            }
        }
    }

    pub(crate) fn enum_ctor(&mut self, enumeracion: &str, variante: &str, args: &[Arg], pos: Pos) -> T {
        let vs = self.enums.get(enumeracion).cloned().unwrap_or_default();
        for (vname, fields) in vs {
            if vname == variante {
                if fields.len() != args.len() {
                    self.err_con("E0701", "aridad", format!("{enumeracion}.{variante} lleva {} valor(es) y recibe {}", fields.len(), args.len()), pos,
                                 self.su_forma(enumeracion, variante, false));
                }
                let params = self.params_de(enumeracion);
                let mut sol = Solucion::new();
                let mut llegan = Vec::new();
                let n = self.ctx().miradas.len();
                for ((fname, ft), a) in fields.iter().zip(args) {
                    if a.modo != Modo::Own {
                        self.err("E0403", "modo_de_paso", "los constructores reciben valores, sin ref ni mut", a.pos);
                    }
                    self.espera_sin(&a.expr, ft, params);
                    let t = self.expr(&a.expr, true, false);
                    self.mira_valor(&a.expr, &t);
                    if params.is_empty() {
                        self.expect_type(ft, &t, a.pos, &format!("el campo '{fname}'"));
                        self.literales(&a.expr, ft, false);
                    } else {
                        self.casar(ft, &t, params, &mut sol);
                        llegan.push((fname, ft, t, a));
                    }
                }
                self.ctx().miradas.truncate(n);
                for (fname, ft, t, a) in llegan {
                    self.expect_generico(ft, &t, &a.expr, params, &sol, a.pos, &format!("el campo '{fname}'"));
                }
                self.check_solucion(params, &sol, pos);
                return Some(ty_args(enumeracion, params.iter().map(|p| sol.get(&p.0).cloned().flatten()).collect()));
            }
        }
        self.err_con("E0101", "nombre_no_definido", format!("'{enumeracion}' no tiene la variante '{variante}'"), pos, self.otra_variante(enumeracion, variante));
        None
    }

    fn x_call(&mut self, callee: &Expr, args: &[Arg], pos: Pos) -> T {
        if let ExprK::Field { base, nombre } = &callee.k
            && let ExprK::Var(b) = &base.k
                && self.enums.contains_key(b) {
                    return self.enum_ctor(b, nombre, args, pos);
                }
        let ExprK::Var(name) = &callee.k else {
            self.err("E0001", "sintaxis", "solo se llama a funciones por su nombre", pos);
            return None;
        };
        if name == "Key" || es_llave_kind(name) {
            self.err_con("E0301", "llave_fabricada", "las llaves no se fabrican: solo existen las que el sistema entrega a main", pos,
                         vec![Arreglo::nuevo("recibir_llave", "añade un parámetro Key[...] a main y pásala hasta aquí")]);
            return None;
        }
        if ["Some", "Ok", "Err"].contains(&name.as_str()) {
            if args.len() != 1 {
                let como = if name == "Ok" && args.is_empty() { vec![Arreglo::nuevo("poner_nada", "si no hay nada que dar, es Ok(())")] } else { vec![] };
                self.err_con("E0701", "aridad", format!("{name} lleva un valor"), pos, como);
                return None;
            }
            let t = self.expr(&args[0].expr, true, false);
            if Self::has_key(&t) {
                self.key_hidden(args[0].pos);
            }
            return Some(match name.as_str() {
                "Some" => ty_args("Option", vec![t]),
                "Ok" => ty_args("Result", vec![t, None]),
                _ => ty_args("Result", vec![None, t]),
            });
        }
        if let Some(r) = self.refined.get(name).copied() {
            if args.len() != 1 {
                self.err("E0701", "aridad", format!("{name}(...) lleva un valor"), pos);
                return None;
            }
            let base = Some(from_node(&r.base));
            self.se_espera(&args[0].expr, &base);
            let t = self.expr(&args[0].expr, true, false);
            self.expect_type(&base, &t, args[0].pos, &format!("'{name}'"));
            return Some(ty(name));
        }
        let Some(f) = self.fns.get(name).copied() else {
            let como = match name.as_str() {
                "any" | "all" | "count" => vec![Arreglo::nuevo("poner_for", format!("di qué se mira de cada uno: {name}(x > 0 for x in lista)"))],
                "sum" => vec![Arreglo::nuevo("poner_for", "di qué se suma de cada uno: sum(x for x in lista)")],
                "first" => vec![Arreglo::nuevo("poner_for", "di cuál se busca: first(x for x in lista if x > 0)")],
                "max" | "min" if args.len() == 1 => vec![Arreglo::nuevo("poner_for", format!("di de qué: {name}(x for x in lista)"))],
                "max" | "min" => vec![Arreglo::nuevo("poner_punto", format!("entre dos números, x.{name}(y)"))],
                _ => otro_orden(name),
            };
            let como = if como.is_empty() { self.otra_funcion(name, pos) } else { como };
            self.err_con("E0101", "nombre_no_definido", format!("no existe la función '{name}'"), pos, como);
            for a in args {
                self.expr(&a.expr, false, false);
            }
            return None;
        };
        if self.externas.contains(name) {
            self.pide_unsafe(&format!("la llamada a '{name}', de fuera,"), pos);
            if !f.efectos.iter().any(|(e, _)| e == "extern") {
                self.need_effect("extern", pos, &format!("la llamada a '{name}'"));
            }
        }
        for (eff, _) in &f.efectos {
            self.need_effect(eff, pos, &format!("la llamada a '{name}'"));
        }
        if args.len() != f.params.len() {
            self.err_con("E0701", "aridad", format!("'{name}' recibe {} argumento(s) y le llegan {}", f.params.len(), args.len()), pos, self.su_firma(f));
        }
        let n = self.ctx().miradas.len();
        let sale = |p: &Param| p.region.is_some() && p.region == f.ret_region;
        if !f.tipos.is_empty() {
            let mut sol = Solucion::new();
            let mut llegan = Vec::new();
            for (a, p) in args.iter().zip(&f.params) {
                let pt = Some(from_node(&p.tipo));
                self.espera_sin(&a.expr, &pt, &f.tipos);
                let t = self.check_arg(a, p.modo, &None, &format!("'{}'", p.nombre), n, sale(p));
                self.casar(&pt, &t, &f.tipos, &mut sol);
                llegan.push((pt, t, a, &p.nombre));
            }
            self.ctx().miradas.truncate(n);
            for (pt, t, a, p) in &llegan {
                self.expect_generico(pt, t, &a.expr, &f.tipos, &sol, a.pos, &format!("'{p}'"));
            }
            let tipos: Vec<T> = llegan.into_iter().map(|l| l.1).collect();
            self.check_disjoint(name, args, &tipos);
            self.check_solucion(&f.tipos, &sol, pos);
            self.check_se_copian(f, &sol, pos);
            self.check_se_ordenan(f, &sol, pos);
            self.check_numeros(f, &sol, pos);
            self.check_cierre_generico(f, &sol, pos);
            return sustituir(&Some(from_node(&f.ret)), &f.tipos, &sol);
        }
        let tipos: Vec<T> = args.iter().zip(&f.params)
            .map(|(a, p)| self.check_arg(a, p.modo, &Some(from_node(&p.tipo)), &format!("'{}'", p.nombre), n, sale(p))).collect();
        self.ctx().miradas.truncate(n);
        self.check_disjoint(name, args, &tipos);
        Some(from_node(&f.ret))
    }

    pub(crate) fn need_effect(&mut self, eff: &str, pos: Pos, why: &str) {
        if self.ctx().in_contract {
            self.err("E0202", "efecto_en_contrato", format!("un contrato debe ser puro y {why} tiene el efecto '{eff}'"), pos);
            return;
        }
        if self.ctx().par && eff != "alloc" && eff != "par" {
            self.ctx().used.insert(eff.into());
            self.err_con("E1203", "par_efecto",
                         format!("dentro de par for, {why} usa el efecto '{eff}': las vueltas van a la vez y en cualquier orden"), pos,
                         vec![Arreglo::nuevo("sacar_del_bucle", "guarda lo de cada vuelta en una lista de 'with mut' y haz esto tras el bucle")]);
            return;
        }
        self.ctx().used.insert(eff.into());
        if !self.ctx().declared.contains(eff) {
            let f = self.ctx().nombre.clone();
            self.err_con("E0201", "efecto_no_declarado", format!("{why} usa el efecto '{eff}', que '{f}' no declara"), pos, vec![
                Arreglo::con_riesgo("declarar_efecto", format!("añade '{eff}' a effects {{...}} de '{f}'"), "pide_revision"),
                Arreglo::con_riesgo("quitar_llamada", "quita la llamada", "ninguno"),
            ]);
        }
    }

    /// `[a, b, ...]` como valor de un `Array[T, N]`: N elementos de tipo T.
    /// El `Array` que es un tipo, o el que hay debajo de su condición.
    pub(crate) fn es_array(&self, t: &T) -> Option<Ty> {
        self.base_of(t).filter(|b| b.name == "Array")
    }

    fn literal_array(&mut self, items: &[Expr], ann: &Ty, pos: Pos) -> T {
        let el = ann.args.first().cloned().flatten();
        let tam = ann.args.get(1).cloned().flatten().map(|a| a.name);
        if let Some(n) = tam.as_ref().filter(|a| self.tamanos.contains(*a)) {
            self.err_con("E0707", "tipos_incompatibles", format!("el tamaño {n} cambia en cada llamada: no se puede escribir la lista"), pos,
                         vec![Arreglo::nuevo("rellenar", "usa Array.fill(v)")]);
            return Some(ann.clone());
        }
        let n: usize = tam.and_then(|a| a.parse().ok()).unwrap_or(0);
        for i in items {
            let t = self.expr(i, true, false);
            self.expect_type(&el, &t, i.pos, "el elemento");
        }
        if items.len() != n {
            self.err("E0707", "tipos_incompatibles", format!("este Array lleva {n} elementos y la lista tiene {}", items.len()), pos);
        }
        Some(ann.clone())
    }

    /// `x.min(y)` y `x.max(y)`, entre números: el tipo lo pone `x`.
    fn menor_o_mayor(&mut self, (recv, rt): (&Expr, &T), nombre: &str, args: &[Arg], pos: Pos) -> T {
        if args.len() != 1 {
            self.err("E0701", "aridad", format!("'{nombre}' recibe 1 argumento(s)"), pos);
        }
        let n = self.ctx().miradas.len();
        self.mira_valor(recv, rt);
        let mut ats = Vec::new();
        for a in args {
            if a.modo != Modo::Own {
                self.err("E0403", "modo_de_paso", "los métodos de los valores reciben valores", a.pos);
            }
            ats.push(self.expr(&a.expr, false, false));
        }
        self.ctx().miradas.truncate(n);
        if let (Some(a), Some(at)) = (args.first(), ats.first()) {
            self.aprende(recv, at, false);
            self.aprende(&a.expr, rt, false);
        }
        let bt = self.base_of(rt);
        let b = bt.as_ref()?;
        if es_intlit(&bt) || es_floatlit(&bt) {
            self.err_con("E0707", "tipos_incompatibles", format!("'{nombre}' no va detrás de un número escrito: su tipo lo pone el otro"), pos,
                         vec![Arreglo::nuevo("dar_la_vuelta", format!("escribe antes el otro: n.{nombre}(5)"))]);
            return None;
        }
        if self.es_num(rt) || ats.first().is_some_and(|t| self.es_num(t)) {
            let (Some(a), Some(at)) = (args.first(), ats.first()) else { return rt.clone() };
            return self.x_bin_num(nombre, (recv, rt), (&a.expr, at), pos);
        }
        if self.pide_param(rt, &format!("'{nombre}'"), pos) {
            return None;
        }
        if !es_numero(&b.name) {
            self.err_con("E0707", "tipos_incompatibles", format!("{b} no tiene el método '{nombre}'"), pos, self.otro_metodo(&bt, nombre, pos));
            return None;
        }
        if let (Some(a), Some(at)) = (args.first(), ats.first()) {
            self.expect_type(&bt, at, a.pos, "el otro número");
            self.literales(&a.expr, &bt, false);
            return juntos(&bt, &self.base_of(at));
        }
        bt
    }

    /// Lo que mete en su lista cada vuelta de un `[v for x in l]`: dice el tipo de la lista, como el primero de una escrita.
    fn mete_en_cada(&mut self, v: &Expr, pos: Pos) -> T {
        self.need_effect("alloc", pos, "una lista con elementos");
        let t = self.expr(v, true, false);
        if Self::has_key(&t) {
            self.key_hidden(v.pos);
        }
        if let Some(l) = self.ctx().scopes.iter_mut().rev().find_map(|s| s.get_mut(CADA)) {
            l.ty = Some(ty_args("List", vec![t]));
        }
        Some(ty("()"))
    }

    /// Lo que suma cada vuelta de un `sum(v for x in l)`: dice el tipo de la suma. Los enteros se suman en 64 bits, salvo en
    /// una función con un `T: Num`: sus copias no saben cuáles eran `T`. Un `count(…)` es un U64.
    pub(crate) fn suma_en(&mut self, destino: &Expr, v: &Expr) {
        let mut t = Some(ty("U64"));
        if !es_la_cuenta(destino, v) {
            t = self.expr(v, false, false);
            if !self.es_num(&t) && !self.pide_param(&t, "sum", v.pos) {
                t = self.base_of(&t);
                if let Some(x) = t.take_if(|x| !es_numero(&x.name)) {
                    let como = if x.name == "Text" {
                        vec![Arreglo::nuevo("juntar", "junta los textos con [… for x in lista].join(\"\")")]
                    } else {
                        self.en_una_cuenta(&Some(x.clone()), &None)
                    };
                    self.err_con("E0707", "tipos_incompatibles", format!("lo que suma sum: se esperaba un número y llega {}", rep(&Some(x))), v.pos, como);
                }
                t = t.map(|x| match x.name.as_str() {
                    "FloatLit" => ty("F64"),
                    "IntLit" => ty("I64"),
                    n if es_entero(n) && self.numeros.is_empty() => ty(if n.starts_with('I') { "I64" } else { "U64" }),
                    _ => x,
                });
            }
        }
        self.es_lo_que_hay(t);
    }

    /// Lo que da un `max(v for x in l)` o un `min(…)`: un `Option` del tipo de `v`, que es un número.
    pub(crate) fn mayor_de(&mut self, cual: &str, v: &Expr) -> T {
        let mut t = self.expr(v, false, false);
        if !self.es_num(&t) && !self.pide_param(&t, cual, v.pos) {
            t = self.base_of(&t);
            if let Some(x) = t.take_if(|x| !es_numero(&x.name)) {
                let como = self.en_una_cuenta(&Some(x.clone()), &None);
                self.err_con("E0707", "tipos_incompatibles", format!("lo que compara {cual}: se esperaba un número y llega {}", rep(&Some(x))), v.pos, como);
            }
        }
        Some(ty_args("Option", vec![t]))
    }

    /// El tipo de lo que va guardando un `sum(…)`, un `first(…)` o un `max(…)`.
    pub(crate) fn es_lo_que_hay(&mut self, t: T) {
        if let Some(s) = self.ctx().scopes.iter_mut().rev().find_map(|s| s.get_mut(HAY)) {
            s.ty = t;
        }
    }

    fn x_method(&mut self, recv: &Expr, nombre: &str, args: &[Arg], pos: Pos) -> T {
        if nombre == TROZO {
            return self.trozo_de(recv, args, pos);
        }
        if nombre == LLENA {
            return self.llena(recv, args, pos);
        }
        if matches!(&recv.k, ExprK::Var(n) if n == CADA) {
            return self.mete_en_cada(&args[0].expr, recv.pos);
        }
        if let ExprK::Var(b) = &recv.k
            && b == "List" && nombre == "fill" && self.lookup(b).is_none() {
                for a in args {
                    self.expr(&a.expr, false, false);
                }
                self.err_con("E0101", "nombre_no_definido", "List.fill no existe", pos,
                             vec![Arreglo::nuevo("lista_llena", "escribe [v; n]: [0; 8] es una lista de 8 ceros")]);
                return None;
            }
        // `Array.fill(v)` (0.2): un Array con todos sus elementos iguales a `v`; su tipo lo dice el `let`.
        if let ExprK::Var(b) = &recv.k
            && b == "Array" && nombre == "fill" && self.lookup(b).is_none() {
                if args.len() != 1 {
                    self.err("E0701", "aridad", "'fill' recibe 1 argumento(s)", pos);
                }
                for a in args {
                    self.expr(&a.expr, false, false);
                }
                return None;
            }
        if let ExprK::Var(b) = &recv.k
            && self.enums.contains_key(b) && self.lookup(b).is_none() {
                return self.enum_ctor(b, nombre, args, pos);
            }
        if let ExprK::Var(b) = &recv.k
            && self.lookup(b).is_none()
            && let Some(t) = self.estatico_c(b, nombre, args, pos) {
                return t;
            }
        let rt = fijar_dentro(self.expr(recv, false, false));
        let bt = self.base_of(&rt);
        if nombre == "con_cero" && !self.hay_extern(pos) {
            self.err("E1303", "puntero_escapa", "con_cero solo se usa en un módulo con un bloque extern", pos);
        }
        // Estos copian lo que dan; `pop` y `remove` lo sacan, y si nadie se lo queda se cierra.
        match nombre {
            "copy" | "get" | "unwrap_or" => self.recurso_copiado(&rt, &format!("'{nombre}'"), pos),
            "pop" | "take" | "remove" | "truncate" => self.puede_cerrar(&rt, pos),
            _ => {}
        }
        if nombre == "min" || nombre == "max" {
            return self.menor_o_mayor((recv, &rt), nombre, args, pos);
        }
        // Lo que copia, compara o escribe un valor no vale para un `T` cualquiera; sobre un `T` suelto, nada.
        if self.es_param(&rt) || matches!(nombre, "copy" | "get" | "unwrap_or" | "contains" | "to_text" | EN_TEXTO | COMO) {
            let suelto = self.es_param(&rt);
            // Copiar sí, si lo que hay dentro se copia (`T: Copy`).
            let copia = matches!(nombre, "copy" | "get" | "unwrap_or") && !self.tiene_param_sin_copia(&rt);
            // Buscar un `T: Ord` entre otros es compararlo con cada uno.
            let busca = nombre == "contains" && !suelto && self.es_ordenable(&elem(&bt)) || nombre == "hash" && self.es_ordenable(&rt);
            if nombre == "hash" && !busca {
                self.err_con("E1402", "operacion_de_parametro", format!("'hash' es de los números y los textos, y aquí llega {}, que puede ser otra cosa", rep(&rt)), pos,
                             vec![Arreglo::nuevo("pedir_orden", format!("escribe '{}: Ord' en la firma de la función", rep(&rt)))]);
                return None;
            }
            let que = if matches!(nombre, EN_TEXTO | COMO) { "escribirlo en un texto".to_string() } else { format!("'{nombre}'") };
            if !copia && !busca && self.pide_param(&rt, &que, pos) && suelto {
                return None;
            }
        }
        if VISTAS.contains(&nombre) && bt.as_ref().is_some_and(|b| b.name == "Text") && self.vista_de(recv).is_none() && Self::root_var(recv).is_none() && !matches!(recv.k, ExprK::Str(_)) {
            self.err_con("E0507", "vista_de_temporal",
                         format!("'{nombre}' da trozos del texto sin copiarlo, y este texto es temporal: se liberaría con los trozos vivos"),
                         recv.pos, vec![Arreglo::nuevo("guardar_en_variable", "guarda el texto en una variable antes de partirlo: let t = ...;")]);
        }
        if let Some(b) = &bt
            && b.name == "Key" {
                if matches!(nombre, EN_TEXTO | COMO) {
                    self.err("E0707", "tipos_incompatibles", "una llave no se escribe en un texto", pos);
                    return text_t();
                }
                let kind = b.args.first().cloned().flatten().map(|k| k.name);
                let kd = kind.clone().unwrap_or("None".into());
                let Some((eff, arity, ret)) = kind.as_deref().and_then(|k| metodo_llave(k, nombre)) else {
                    self.err_con("E0101", "nombre_no_definido", format!("una llave {kd} no tiene el método '{nombre}'"), pos, self.otro_de_llave(&kd, nombre));
                    return None;
                };
                if let Some(eff) = eff {
                    self.need_effect(eff, pos, &format!("'{nombre}' sobre una llave {kd}"));
                }
                // Lo que da un texto o una lista nuevos los reserva.
                if nombre == "ruta_c" {
                    self.pide_unsafe("sacar una ruta de su llave", pos);
                }
                if matches!(nombre, "read_text" | "read_bytes" | "list" | "read_line" | "ruta_c" | "run" | "run_with" | "wait") {
                    self.need_effect("alloc", pos, &format!("'{nombre}' (da un texto o una lista nuevos)"));
                }
                if args.len() != arity {
                    self.err("E0701", "aridad", format!("'{nombre}' recibe {arity} argumento(s)"), pos);
                }
                let n = self.ctx().miradas.len();
                for (i, a) in args.iter().enumerate() {
                    if a.modo != Modo::Own {
                        self.err("E0403", "modo_de_paso", "los métodos de las llaves reciben valores", a.pos);
                    }
                    let t = self.expr(&a.expr, false, false);
                    self.mira_valor(&a.expr, &t);
                    if let Some(pide) = recibe_llave(&kd, nombre, i) {
                        self.aprende(&a.expr, &Some(pide.clone()), true);
                        self.expect_type(&Some(pide), &t, a.pos, &format!("argumento de '{nombre}'"));
                        continue;
                    }
                    if nombre == "write_bytes" && i == 1 {
                        let bytes = Some(ty_args("List", vec![Some(ty("U8"))]));
                        self.aprende(&a.expr, &bytes, true);
                        if t.is_some() && !self.compatible(&bytes, &t) {
                            self.err("E0707", "tipos_incompatibles", format!("'write_bytes' escribe una List[U8] y llega {}", rep(&t)), a.pos);
                        }
                        continue;
                    }
                    if matches!(nombre, "run" | "run_with") && i == 1 {
                        let textos = Some(ty_args("List", vec![Some(ty("Text"))]));
                        self.aprende(&a.expr, &textos, true);
                        if t.is_some() && !self.compatible(&textos, &t) {
                            self.err("E0707", "tipos_incompatibles", format!("'{nombre}' recibe las opciones en una List[Text] y llega {}", rep(&t)), a.pos);
                        }
                        continue;
                    }
                    if self.pide_param(&t, "convertir en texto", a.pos) {
                        continue;
                    }
                    // Lo que no es un texto se convierte en uno; solo un número o un Bool se escriben sin reservar.
                    let n = self.base_of(&t).map(|b| b.name);
                    let sin_reservar = match n.as_deref() {
                        None | Some("Text") => true,
                        Some(n) => matches!(nombre, "print" | "print_error") && (crate::tipos::es_entero(n) || matches!(n, "F32" | "F64" | "Bool" | "IntLit" | "FloatLit")),
                    };
                    if !sin_reservar {
                        self.need_effect("alloc", a.pos, "convertir en texto lo que no es un número");
                    }
                }
                self.ctx().miradas.truncate(n);
                return Some(ret);
            }
        // Reservar memoria (0.2): lo que hace un texto o una lista nuevos.
        let reserva = match nombre {
            "push" | "insert" | "lines" | "split" | "to_upper" | "to_lower" | "join" | "to_text" | "con_cero" | "bytes" | "utf8" => true,
            // Copiar un Array, o un registro sin textos ni listas, es copiarlo en la pila.
            "copy" => !self.cabe_en_la_pila(&rt, &mut Vec::new()),
            _ => false,
        };
        if reserva {
            self.need_effect("alloc", pos, &format!("'{nombre}'"));
        }
        let Some((kinds, arity, mutates)) = metodo_valor(nombre) else {
            self.err_con("E0101", "nombre_no_definido", format!("no existe el método '{nombre}'"), pos, self.otro_metodo(&bt, nombre, pos));
            for a in args {
                self.expr(&a.expr, false, false);
            }
            return None;
        };
        let mut ajeno = false;
        if let (Some(b), Some(ks)) = (&bt, kinds)
            && !ks.contains(&b.name.as_str()) && !self.es_param(&rt) {
                ajeno = true;
                self.err_con("E0707", "tipos_incompatibles", format!("{b} no tiene el método '{nombre}'"), pos, self.otro_metodo(&bt, nombre, pos));
            }
        if let Some(de) = match nombre { "utf8" => Some("U8"), "join" => Some("Text"), _ => None }
            && bt.as_ref().is_some_and(|b| b.name == "List") {
            let suya = Some(ty_args("List", vec![Some(ty(de))]));
            self.aprende(recv, &suya, true);
            if !self.compatible(&suya, &bt) {
                self.err("E0707", "tipos_incompatibles", format!("'{nombre}' es de List[{de}] y esto es {}", rep(&bt)), pos);
            }
        }
        if args.len() != arity && nombre != COMO {
            self.err("E0701", "aridad", format!("'{nombre}' recibe {arity} argumento(s)"), pos);
        }
        if mutates
            && let Some(v) = Self::root_var(recv).and_then(|n| self.lookup(n)) {
                if !v.mutable {
                    let arreglos = self.para_cambiar(&v);
                    self.err_con("E0401", "asignacion_inmutable", format!("'{nombre}' modifica '{}', que no es mutable", v.name), pos, arreglos);
                }
                self.check_not_iterated(&v, recv, pos);
            }
        if mutates && let Some(n) = Self::root_cte(recv) {
            self.err("E0401", "asignacion_inmutable", format!("'{nombre}' modifica '{n}', que es una constante"), pos);
        }
        // Lo que se queda la lista, que se entrega.
        let mete = match nombre {
            "push" => Some(0),
            "insert" => Some(1),
            _ => None,
        };
        let n = self.ctx().miradas.len();
        if mutates { self.mira(recv) } else { self.mira_valor(recv, &rt) }
        let mut ats = Vec::new();
        for (k, a) in args.iter().enumerate() {
            if a.modo != Modo::Own {
                self.err("E0403", "modo_de_paso", "los métodos de los valores reciben valores", a.pos);
            }
            if let Some(b) = bt.as_ref().filter(|_| mete == Some(k) || matches!(nombre, "contains" | "unwrap_or")) {
                self.se_espera(&a.expr, &b.args.first().cloned().flatten());
            }
            ats.push(self.expr(&a.expr, mete == Some(k), false));
            // En `x in l`, lo que se busca va delante.
            if nombre == "contains" && (a.pos.linea, a.pos.columna) < (pos.linea, pos.columna) {
                self.niega_la_cuenta(&a.expr, "in");
            }
        }
        self.ctx().miradas.truncate(n);
        if let Some(k) = mete.filter(|k| ats.get(*k).is_some_and(Self::has_key)) {
            self.key_hidden(args[k].pos);
        }
        if nombre == COMO {
            self.mira_como(&bt, args, &ats);
        }
        if let Some(t) = mete.and_then(|k| ats.get(k)) {
            self.aprende(recv, &Some(ty_args("List", vec![t.clone()])), false);
        }
        for (k, at) in ats.iter().enumerate().take(if ajeno { 0 } else { arity }) {
            let Some(b) = &bt else { break };
            let el = b.args.first().cloned();
            let (espera, que) = match nombre {
                "insert" if k == 1 => (el, "el elemento"),
                "insert" | "remove" | "swap" => (Some(Some(ty("U64"))), "el índice"),
                "truncate" => (Some(Some(ty("U64"))), "cuántos quedan"),
                "push" => (el, "el elemento"),
                "contains" if b.name == "Text" => (Some(text_t()), "lo que se busca"),
                "contains" => (el, "lo que se busca"),
                "split" => (Some(text_t()), "lo que separa"),
                "starts_with" => (Some(text_t()), "el principio"),
                "ends_with" => (Some(text_t()), "el final"),
                "join" => (Some(text_t()), "lo que va entre cada dos"),
                "get" => (Some(Some(ty("U64"))), "el índice"),
                "unwrap_or" => (el, "lo que vale si no hay"),
                _ => (None, ""),
            };
            if let Some(t) = espera {
                let habia = self.errores.len();
                if nombre == "push" && let Some(como) = self.una_lista_entera(&t, at) {
                    self.otro_tipo_llega(&t, at, args[k].pos, que, como);
                    continue;
                }
                self.expect_type(&t, at, args[k].pos, que);
                if mete == Some(k) {
                    self.de_donde_sale(recv, habia, &bt);
                }
                self.literales(&args[k].expr, &t, false);
            }
        }
        ret_metodo(nombre, &bt, &ats)
    }

    /// Lo que va detrás de los dos puntos de `{x:.2}`, si es de los valores de ese tipo y sus números son enteros.
    fn mira_como(&mut self, bt: &T, args: &[Arg], ats: &[T]) {
        let Some((como, ancho, decimales)) = medidas::abre(args) else { return };
        if let Some(b) = bt {
            let entero = es_entero(&b.name) || b.name == "IntLit";
            let decimal = matches!(b.name.as_str(), "F32" | "F64" | "FloatLit");
            let mal = if como.decimales != Cuanto::Nada && !decimal {
                Some((format!("{b} no tiene decimales: el '.' dice cuántos se escriben"),
                      if entero { "quítalo, o pasa antes el número con to_f64()" } else { "quítalo: el ancho va sin punto" }))
            } else if como.base.is_some() && !entero {
                Some((format!("en base 16 y en base 2 se escriben los enteros, y esto es {b}"),
                      if decimal { "pásalo antes con to_i64()" } else { "quita la letra" }))
            } else if como.lado == Some('0') && !entero && !decimal {
                Some((format!("los ceros de delante son de los números, y esto es {b}"), "sin el 0 se rellena con espacios"))
            } else {
                None
            };
            if let Some((que, arreglo)) = mal {
                self.err_con("E0707", "tipos_incompatibles", que, args[0].pos, vec![Arreglo::nuevo("como_escribirlo", arreglo)]);
            }
        }
        let u64 = Some(ty("U64"));
        for (k, que) in (1..).step_by(2).zip([ancho.map(|_| "el ancho"), decimales.map(|_| "cuántos decimales")].into_iter().flatten()) {
            self.expect_type(&u64, &ats[k], args[k].pos, que);
            self.literales(&args[k].expr, &u64, false);
        }
    }
}

impl Comprobador<'_> {
    /// El paso de un `for i in a..b step p`.
    fn paso(&mut self, p: &Expr) {
        let t = self.expr(p, false, false);
        if t.is_some() && !es_intlit(&t) && !es_entero(&self.base_of(&t).unwrap().name) {
            self.err_con("E0707", "tipos_incompatibles", format!("el paso de un for es un número entero, y esto es {}", rep(&t)), p.pos, self.en_una_cuenta(&t, &None));
        }
        match &p.escrito().k {
            ExprK::Int(0) => self.err("E0707", "tipos_incompatibles", "con un paso de 0 el for no acabaría nunca: tiene que ser 1 o más", p.pos),
            ExprK::Unary { op: "-", expr } if matches!(expr.k, ExprK::Int(_)) => self.err_con("E0707", "tipos_incompatibles", "el paso de un for tiene que ser 1 o más", p.pos,
                                          vec![Arreglo::nuevo("del_reves", "para ir del último al primero: for i in a..b step 2 reversed")]),
            _ => {}
        }
    }
}

/// ¿Es 9223372036854775808? Con un menos delante es el menor `I64`, y sin él ya no cabe.
pub(crate) fn es_el_menor(e: &Expr) -> bool {
    matches!(e.k, ExprK::Int(n) if n == 1 << 63)
}
