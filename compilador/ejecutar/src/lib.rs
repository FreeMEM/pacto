//! Intérprete de Pacto 0.1 (`pacto/interprete.py`): ejecuta contratos (nivel 1) y llaves, y deja una traza de
//! eventos (llamadas, retornos, contratos, cambios, efectos, restricciones y fallos) igual que el prototipo.

pub mod llaves;
pub mod valores;

use pacto_comprobar::tipado::{Cambio, Copia, IntT, TPrograma, I64};
use pacto_sintaxis::proceso::{self, Fin};
use pacto_sintaxis::red::{self, Fallo, Suceso};
use pacto_comprobar::tipos::{envuelve, lee_entero, metodo_llave, no_concedida, LLAMADAS, LLAMADAS_EN_WASM};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{fmt_expr, py, Diag, Pos};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use valores::*;

type Cell = Rc<RefCell<Valor>>;

fn celda(v: Valor) -> Cell {
    Rc::new(RefCell::new(v))
}

/// Por qué se corta la evaluación: un fallo (que acaba el programa), un `return`, o que se va a otro sitio.
pub enum Ctl {
    Trap(Diag),
    Ret(Valor),
    Va(Salto),
}

type R<T> = Result<T, Ctl>;

/// Cómo acabó `main`: código de salida y, si devolvió `Err`, su texto; o el fallo que lo paró.
pub type Final = Result<(i32, Option<String>), Diag>;

/// Con qué código acaba un programa según lo que da `main`: su `U8`, si lo da, o 0.
fn codigo(v: &Valor) -> i32 {
    match v {
        Valor::Int(n) => (*n & 255) as i32,
        Valor::Enum(e) if e.variante == "Ok" => e.vals.first().map_or(0, codigo),
        _ => 0,
    }
}

/// Un lugar donde se lee y se escribe: una variable, un campo o una posición de lista.
#[derive(Clone)]
enum Lugar {
    Celda(Cell),
    Campo(Box<Lugar>, String),
    Indice(Box<Lugar>, i128, Pos),
    /// Lo que lleva una variante, por su sitio.
    Carga(Box<Lugar>, usize),
}

#[derive(Default)]
struct Marco {
    vars: HashMap<String, Lugar>,
    olds: Option<Rc<HashMap<u32, Valor>>>,
}

/// Un entero con signo sin límite práctico, solo para escribir el número exacto de un desbordamiento.
fn exacto(neg: bool, mag: u128) -> String {
    if neg && mag != 0 { format!("-{mag}") } else { mag.to_string() }
}

fn partes(a: i128) -> (bool, u128) {
    (a < 0, a.unsigned_abs())
}

/// `{x:g}` de Python para el plazo en segundos.
fn fmt_g(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e16 { format!("{}", x as i64) } else { format!("{x}") }
}

pub struct Interprete<'p> {
    root: PathBuf,
    salida: Box<dyn Write + 'p>,
    entrada: Box<dyn BufRead + 'p>,
    fns: HashMap<String, &'p Funcion>,
    records: HashMap<String, &'p Registro>,
    refined: HashMap<String, &'p Refinado>,
    enums: Vec<String>,
    /// Lo que lleva cada caso de las enumeraciones del programa.
    casos: HashMap<String, &'p [Variante]>,
    /// Las constantes que son una tabla, ya hechas.
    ctes: HashMap<String, Valor>,
    contracts: bool,
    fn_stack: Vec<String>,
    /// Si `print_error` va a la salida de errores de verdad. Si no, sale con lo demás, como en la traza.
    pub errores_aparte: bool,
    /// Las conexiones de `Key[Listen]`, y las puertas que se le han concedido.
    pub red: red::EnMarcha,
    pub eventos: Vec<Value>,
    max_events: usize,
    max_depth: usize,
    /// Las funciones que cuentan para `max_depth` (`TPrograma::recursivas`), y cuántas llamadas suyas hay sin acabar. Sin tipos no
    /// se sabe cuáles son, y cuentan todas.
    recursivas: Option<HashSet<String>>,
    anidadas: usize,
    /// Dónde empezaba la pila (ver `PILA`).
    desde: usize,
    /// Expresiones que se están evaluando unas dentro de otras (solo cuenta en WASM; ver `eval`).
    #[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
    niveles: usize,
    limite: Option<f64>,
    hasta: Option<Instant>,
    /// Los tipos de cada función: con qué entero se hace cada cuenta, y en qué tiene que caber cada valor.
    copias: HashMap<String, Rc<Copia>>,
    /// Los de cada función de `fn_stack`.
    copia: Vec<Option<Rc<Copia>>>,
}

/// Los bits bajos de `v` que caben en `t`, leídos como un `t`.
fn da_la_vuelta(v: i128, t: IntT) -> i128 {
    let fuera = 128 - t.bits;
    if t.con_signo { v << fuera >> fuera } else { ((v as u128) << fuera >> fuera) as i128 }
}

/// La pila que pide el intérprete a quien lo lanza, en nativo: ejecuta llamándose a sí mismo.
pub const PILA: usize = 1 << 30;
/// Lo que se deja libre al llamar a una función, para las expresiones que lleve dentro.
const DE_SOBRA: usize = PILA / 8;

/// Dónde va la pila, más o menos: sin meter esta función en quien la llama, que gastaría más.
#[inline(never)]
fn aqui() -> usize {
    let x = 0u8;
    std::hint::black_box(&raw const x) as usize
}

/// Cuántas expresiones anidadas deja evaluar el intérprete compilado a WASM (ver `Interprete::eval`).
#[cfg(target_family = "wasm")]
const MAX_NIVELES_WASM: usize = 500;

/// ¿Son la misma variable, o el mismo campo de la misma?
fn mismo_sitio(a: &Expr, b: &Expr) -> bool {
    match (&a.k, &b.k) {
        (ExprK::Var(x), ExprK::Var(y)) => x == y,
        (ExprK::Field { base: x, nombre: i }, ExprK::Field { base: y, nombre: j }) => i == j && mismo_sitio(x, y),
        _ => false,
    }
}

impl<'p> Interprete<'p> {
    /// `tipos`: los del programa. Sin ellos no se mira en qué tiene que caber cada cosa: es para probar que las llaves se exigen
    /// también sin el comprobador.
    pub fn nuevo(prog: &'p Programa, tipos: Option<&TPrograma>, raiz: &Path, salida: Box<dyn Write + 'p>, entrada: Box<dyn BufRead + 'p>, limite: Option<f64>) -> Self {
        let (mut fns, mut records, mut refined, mut enums) = (HashMap::new(), HashMap::new(), HashMap::new(), ["IoError", "RunError", "NetError", "NetEvent"].map(String::from).to_vec());
        let mut casos = HashMap::new();
        for it in &prog.items {
            match it {
                Item::Fn(f) => {
                    fns.insert(f.nombre.clone(), f);
                }
                Item::Registro(r) => {
                    records.insert(r.nombre.clone(), r);
                }
                Item::Refinado(r) => {
                    refined.insert(r.nombre.clone(), r);
                }
                Item::Enum(e) => {
                    enums.push(e.nombre.clone());
                    casos.insert(e.nombre.clone(), &e.variantes[..]);
                }
                // Un programa con código de fuera no se interpreta: `pacto run` lo compila (F7).
                Item::Externa(_) | Item::Recurso(_) | Item::Const(_) => {}
            }
        }
        Interprete {
            root: llaves::realpath(raiz),
            salida,
            entrada,
            fns,
            records,
            refined,
            enums,
            casos,
            ctes: HashMap::new(),
            contracts: prog.nivel >= 1,
            fn_stack: vec![],
            eventos: vec![],
            errores_aparte: false,
            red: red::EnMarcha::nueva(),
            max_events: 3000,
            max_depth: if cfg!(target_family = "wasm") { LLAMADAS_EN_WASM } else { LLAMADAS },
            recursivas: tipos.map(|t| t.recursivas.clone()),
            anidadas: 0,
            desde: 0,
            niveles: 0,
            limite,
            hasta: limite.map(|s| Instant::now() + Duration::from_secs_f64(s.max(0.0))),
            copias: tipos.map(pacto_comprobar::tipado::copias).unwrap_or_default(),
            copia: vec![],
        }
    }

    fn emit(&mut self, t: &str, kw: Vec<(&str, Value)>) {
        if self.eventos.len() < self.max_events || t == "fallo" {
            let mut ev = Map::new();
            ev.insert("id".into(), json!(self.eventos.len()));
            ev.insert("t".into(), json!(t));
            ev.insert("nivel".into(), json!(self.fn_stack.len()));
            for (k, v) in kw {
                ev.insert(k.into(), v);
            }
            self.eventos.push(Value::Object(ev));
        }
    }

    fn fn_actual(&self) -> Value {
        json!(self.fn_stack.last())
    }

    fn key_label(&self, k: &KeyV) -> String {
        let donde = if k.kind == "Console" || k.kind == "Clock" {
            String::new()
        } else if k.kind == "Run" {
            k.solo.as_ref().map(|s| format!(": {s}")).unwrap_or_default()
        } else if k.kind == "Listen" {
            match k.puerta {
                0 => String::new(),
                -1 => ": ninguna".into(),
                p => format!(": {p}"),
            }
        } else {
            let rel = llaves::relpath(&k.root, &self.root);
            format!(": {}", if rel == "." { "raíz".to_string() } else { format!("{rel}/") })
        };
        format!("<llave {}{donde}>", k.kind)
    }

    /// Un valor como sale en un evento. Con los eventos llenos ya no se va a ver.
    fn label(&self, v: &Valor) -> String {
        match v {
            _ if self.eventos.len() >= self.max_events => String::new(),
            Valor::Key(k) => self.key_label(k),
            v => corto(v),
        }
    }

    // --- trampas ---
    fn trap(&mut self, codigo: &'static str, tipo: &'static str, msg: String, pos: Pos) -> Ctl {
        let f = self.fn_stack.last().cloned();
        self.emit("fallo", vec![("fn", json!(f)), ("codigo", json!(codigo)), ("mensaje", json!(msg))]);
        let mut d = Diag::nuevo(codigo, tipo, msg, pos);
        d.funcion = f;
        Ctl::Trap(d)
    }

    fn desborde(&mut self, v: String, pos: Pos, t: IntT) -> Ctl {
        let (menor, mayor) = t.rango();
        self.trap("R0003", "desbordamiento", format!("desbordamiento: {v} se sale del rango de {} ({menor}..{mayor})", t.nombre()), pos)
    }

    /// Los tipos de la función que se ejecuta.
    fn tipos(&self) -> Option<&Copia> {
        self.copia.last()?.as_deref()
    }

    /// Con qué entero se hace la cuenta que tiene su signo en `pos`.
    fn tipo_op(&self, pos: Pos) -> IntT {
        self.tipos().and_then(|c| c.cuentas.get(&pos)).copied().unwrap_or(I64)
    }

    fn check_int(&mut self, v: i128, pos: Pos, t: IntT) -> R<i128> {
        let (menor, mayor) = t.rango();
        if !(menor <= v && v <= mayor) {
            return Err(self.desborde(v.to_string(), pos, t));
        }
        Ok(v)
    }

    /// Un valor cabe en un tipo entero, o cumple la condición del suyo.
    fn check_value(&mut self, name: &str, v: &Valor, pos: Pos) -> R<()> {
        if let (Some(t), Valor::Int(n)) = (IntT::de_nombre(name), v) {
            self.check_int(*n, pos, t)?;
        }
        if let Some(r) = self.refined.get(name).copied() {
            self.check_value(&r.base.nombre, v, pos)?;
            let mut env = vec![Marco::default()];
            env[0].vars.insert("value".into(), Lugar::Celda(celda(v.clone())));
            let c = self.copias.get("").cloned();
            self.copia.push(c);
            let cumple = self.eval(&r.pred, &mut env)?.verdad();
            self.copia.pop();
            if !cumple {
                return Err(self.trap("R0006", "tipo_refinado", format!("el valor {} no cumple la condición de {name}", show_inner(v)), pos));
            }
        }
        Ok(())
    }

    /// Lo que hay en `l`, que es `e`, ha cambiado por dentro: tiene que seguir cumpliendo su condición, y todo lo que lo lleva.
    fn tras_cambio(&mut self, e: &Expr, l: &Lugar, pos: Pos) -> R<()> {
        let Some(c) = self.tipos().filter(|c| !c.vigilados.is_empty()) else { return Ok(()) };
        if let Some(n) = c.vigilados.get(&e.pos).cloned() {
            let v = self.get(l)?;
            self.check_value(&n, &v, pos)?;
        }
        match (&e.k, l) {
            (ExprK::Field { base, .. }, Lugar::Campo(b, _)) | (ExprK::Index { base, .. }, Lugar::Indice(b, ..)) => self.tras_cambio(base, b, pos),
            _ => Ok(()),
        }
    }

    // --- ejecución ---
    /// Ejecuta `main` con las opciones escritas detrás del programa: (código de salida, error de `main` si devolvió
    /// `Err`) o el fallo que lo paró.
    pub fn ejecutar_main(&mut self, negar: &[String], opciones: &[String]) -> Final {
        self.desde = aqui();
        let Some(main) = self.fns.get("main").copied() else {
            return Err(Diag::nuevo("E0801", "main", "el programa no tiene fn main", Pos::default()));
        };
        let mut args = Vec::new();
        for p in &main.params {
            if p.es_opciones() {
                let l = opciones.iter().map(|o| Valor::Str(o.as_str().into())).collect();
                args.push(Lugar::Celda(celda(lista(l))));
                continue;
            }
            let kind = p.tipo.args[0].nombre.clone();
            if negar.contains(&kind) {
                let mut d = Diag::nuevo("R0007", "llave_denegada", no_concedida(&kind), p.pos);
                d.funcion = Some("main".into());
                return Err(d);
            }
            args.push(Lugar::Celda(celda(Valor::Key(Rc::new(KeyV { kind, root: self.root.clone(), solo: None, puerta: 0 })))));
        }
        let r = self.call(main, args, &[], main.pos);
        if r.is_ok() {
            self.red.acaba();
        }
        match r {
            Ok(Valor::Enum(e)) if e.enumeracion == "Result" && e.variante == "Err" => Ok((1, Some(show(&e.vals[0])))),
            Ok(v) => Ok((codigo(&v), None)),
            Err(Ctl::Trap(d)) => Err(d),
            Err(_) => unreachable!("call recoge los return, y los bucles sus break"),
        }
    }

    /// `faltan`: los parámetros que aún no se sabe si caben, con su tipo. Lo que se da a una función se mira ya dentro de ella.
    fn call(&mut self, f: &'p Funcion, cells: Vec<Lugar>, faltan: &[(usize, String)], pos: Pos) -> R<Valor> {
        self.plazo(pos)?;
        let caller = self.fn_stack.last().cloned();
        let cuenta = self.recursivas.as_ref().is_none_or(|r| r.contains(&f.nombre));
        if cuenta && self.anidadas >= self.max_depth {
            let n = self.anidadas;
            return Err(self.trap("R0009", "recursion_profunda",
                                 format!("'{}' va por {n} llamadas anidadas, el máximo; mira el caso que corta la recursión", f.nombre), pos));
        }
        if cfg!(not(target_family = "wasm")) && self.desde.saturating_sub(aqui()) > PILA - DE_SOBRA {
            let n = self.fn_stack.len();
            return Err(self.trap("R0009", "recursion_profunda",
                                 format!("'{}' va por {n} llamadas anidadas y la pila está llena; mira el caso que corta la recursión", f.nombre), pos));
        }
        let mut args = Map::new();
        for (p, c) in f.params.iter().zip(&cells) {
            let v = self.get(c)?;
            args.insert(p.nombre.clone(), json!({"modo": p.modo.as_str(), "valor": self.label(&v)}));
        }
        self.emit("llamada", vec![("fn", json!(f.nombre)), ("desde", json!(caller)), ("args", Value::Object(args))]);
        // A quién se llama lo dice la copia de quien llama; las que no son genéricas se llaman por su nombre.
        let n = self.tipos().and_then(|c| c.llamadas.get(&pos)).filter(|_| !f.tipos.is_empty()).unwrap_or(&f.nombre);
        let c = self.copias.get(n).cloned();
        self.copia.push(c);
        self.fn_stack.push(f.nombre.clone());
        self.anidadas += cuenta as usize;
        let mut env = vec![Marco::default()];
        // `N: Size` (F8): el largo del Array que lo lleva.
        for n in &f.tamanos {
            if let Some(i) = f.params.iter().position(|p| p.tipo.nombre == "Array" && p.tipo.args.get(1).is_some_and(|a| a.nombre == *n))
                && let Valor::List(l) = self.get(&cells[i])? {
                    let v = Valor::Int(l.borrow().len() as i128);
                    env[0].vars.insert(n.clone(), Lugar::Celda(celda(v)));
                }
        }
        for (i, a) in faltan {
            let v = self.get(&cells[*i])?;
            self.check_value(a, &v, pos)?;
        }
        for (p, c) in f.params.iter().zip(cells) {
            env[0].vars.insert(p.nombre.clone(), c);
        }
        let mut olds = HashMap::new();
        if self.contracts {
            for r in &f.requires {
                let okv = self.eval(&r.expr, &mut env)?.verdad();
                let texto = r.frase.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| fmt_expr(&r.expr));
                self.emit("contrato", vec![("fn", json!(f.nombre)), ("clase", json!("requires")), ("texto", json!(texto)), ("ok", json!(okv))]);
                if !okv {
                    let why = r.frase.as_ref().filter(|s| !s.is_empty()).map(|s| format!(": {s}")).unwrap_or_default();
                    return Err(self.trap("R0001", "requires_incumplido", format!("no se cumple 'requires' de '{}' al llamarla{why}", f.nombre), r.expr.pos));
                }
            }
            for e in &f.ensures {
                self.collect_olds(&e.expr, &mut env, &mut olds)?;
            }
        }
        let v = match self.eval_block(&f.cuerpo, &mut env) {
            Ok(v) | Err(Ctl::Ret(v)) => v,
            Err(t) => return Err(t),
        };
        if has_key(&v) {
            return Err(self.trap("R0007", "llave_devuelta", format!("'{}' intenta devolver una llave: las llaves solo bajan", f.nombre), f.pos));
        }
        if self.contracts {
            let mut cenv = env;
            let mut m = Marco::default();
            m.vars.insert("result".into(), Lugar::Celda(celda(v.clone())));
            m.olds = Some(Rc::new(olds));
            cenv.push(m);
            for e in &f.ensures {
                let okv = self.eval(&e.expr, &mut cenv)?.verdad();
                let texto = e.frase.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| fmt_expr(&e.expr));
                self.emit("contrato", vec![("fn", json!(f.nombre)), ("clase", json!("ensures")), ("texto", json!(texto)), ("ok", json!(okv))]);
                if !okv {
                    let why = e.frase.as_ref().filter(|s| !s.is_empty()).map(|s| format!(": {s}")).unwrap_or_default();
                    return Err(self.trap("R0002", "ensures_incumplido",
                                         format!("'{}' devolvió {} y no cumple su 'ensures'{why}", f.nombre, show_inner(&v)), e.expr.pos));
                }
            }
        }
        self.fn_stack.pop();
        self.anidadas -= cuenta as usize;
        self.copia.pop();
        let l = self.label(&v);
        self.emit("retorno", vec![("fn", json!(f.nombre)), ("valor", json!(l))]);
        Ok(v)
    }

    /// Guarda el valor de cada `old(...)` al entrar en la función.
    fn collect_olds(&mut self, e: &Expr, env: &mut Vec<Marco>, olds: &mut HashMap<u32, Valor>) -> R<()> {
        match &e.k {
            ExprK::Old { expr, id } => {
                let v = self.eval(expr, env)?.copia();
                olds.insert(*id, v);
                return Ok(());
            }
            ExprK::Unary { expr: x, .. } | ExprK::Try(x) | ExprK::Field { base: x, .. } => self.collect_olds(x, env, olds)?,
            ExprK::Bin { izq, der, .. } => {
                self.collect_olds(izq, env, olds)?;
                self.collect_olds(der, env, olds)?;
            }
            ExprK::Index { base, idx } => {
                self.collect_olds(base, env, olds)?;
                self.collect_olds(idx, env, olds)?;
            }
            ExprK::List(items) => {
                for i in items {
                    self.collect_olds(i, env, olds)?;
                }
            }
            ExprK::Call { callee: x, args } | ExprK::Method { recv: x, args, .. } => {
                self.collect_olds(x, env, olds)?;
                for a in args {
                    self.collect_olds(&a.expr, env, olds)?;
                }
            }
            ExprK::RecordLit { campos, .. } => {
                for (_, v, _) in campos {
                    self.collect_olds(v, env, olds)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn lookup(&mut self, env: &[Marco], name: &str, pos: Pos) -> R<Lugar> {
        match env.iter().rev().find_map(|m| m.vars.get(name)) {
            Some(l) => Ok(l.clone()),
            None => Err(self.trap("R0099", "interno", format!("'{name}' no está definido"), pos)),
        }
    }

    fn get(&mut self, l: &Lugar) -> R<Valor> {
        match l {
            Lugar::Celda(c) => Ok(c.borrow().clone()),
            Lugar::Campo(base, n) => match self.get(base)? {
                Valor::Rec(r) => Ok(r.borrow().campo(n).cloned().unwrap_or(Valor::Unit)),
                _ => Ok(Valor::Unit),
            },
            Lugar::Indice(base, i, pos) => {
                let Some(l) = self.cabe(base, *i, *pos)? else { return Ok(Valor::Unit) };
                let v = l.borrow()[*i as usize].clone();
                Ok(v)
            }
            Lugar::Carga(base, k) => match self.get(base)? {
                Valor::Enum(e) => Ok(e.vals.get(*k).cloned().unwrap_or(Valor::Unit)),
                _ => Ok(Valor::Unit),
            },
        }
    }

    /// La lista que hay en un sitio, que tiene ese elemento.
    fn cabe(&mut self, base: &Lugar, i: i128, pos: Pos) -> R<Option<Rc<RefCell<Vec<Valor>>>>> {
        let Valor::List(l) = self.get(base)? else { return Ok(None) };
        let n = l.borrow().len() as i128;
        if !(0 <= i && i < n) {
            return Err(self.trap("R0004", "indice_fuera", format!("índice {i} fuera de la lista de {n} elementos"), pos));
        }
        Ok(Some(l))
    }

    fn set(&mut self, l: &Lugar, v: Valor) -> R<()> {
        match l {
            Lugar::Celda(c) => *c.borrow_mut() = v,
            Lugar::Campo(base, n) => {
                if let Valor::Rec(r) = self.get(base)?
                    && let Some(slot) = r.borrow_mut().campos.iter_mut().find(|(k, _)| k == n) {
                        slot.1 = v;
                    }
            }
            Lugar::Indice(base, i, pos) => {
                if let Some(l) = self.cabe(base, *i, *pos)? {
                    l.borrow_mut()[*i as usize] = v;
                }
            }
            Lugar::Carga(base, k) => {
                if let Valor::Enum(e) = self.get(base)? {
                    let mut vals = e.vals.clone();
                    vals[*k] = v;
                    self.set(base, enumv(&e.enumeracion, &e.variante, vals))?;
                }
            }
        }
        Ok(())
    }

    fn place(&mut self, e: &Expr, env: &mut Vec<Marco>) -> R<Lugar> {
        match &e.k {
            ExprK::Var(n) => self.lookup(env, n, e.pos),
            // `Color.Rojo` es un valor, no un campo de algo.
            ExprK::Field { base, .. } if matches!(&base.k, ExprK::Var(b) if self.enums.contains(b) && !Self::sombreado(env, b)) => {
                Ok(Lugar::Celda(celda(self.eval(e, env)?)))
            }
            ExprK::Field { base, nombre } => Ok(Lugar::Campo(Box::new(self.place(base, env)?), nombre.clone())),
            ExprK::Index { base, idx } => {
                let b = self.place(base, env)?;
                if let Some(k) = idx.del_final()
                    && let Valor::List(l) = self.get(&b)?
                {
                    let n = l.borrow().len() as i128;
                    if k > n {
                        return Err(self.trap("R0004", "indice_fuera", format!("índice -{k} fuera de la lista de {n} elementos"), e.pos));
                    }
                    return Ok(Lugar::Indice(Box::new(b), n - k, e.pos));
                }
                let i = match self.eval(idx, env)? {
                    Valor::Int(i) => i,
                    Valor::Bool(b) => b as i128,
                    _ => -1,
                };
                self.cabe(&b, i, e.pos)?;
                Ok(Lugar::Indice(Box::new(b), i, e.pos))
            }
            ExprK::Cte { nombre, tipo, valor } => Ok(Lugar::Celda(celda(self.cte(nombre, tipo, valor)))),
            _ => Ok(Lugar::Celda(celda(self.eval(e, env)?))),
        }
    }

    /// Lo que vale una constante. Una tabla o un registro se hace una vez: quien solo lo mira ve ese mismo.
    fn cte(&mut self, nombre: &str, tipo: &Tipo, valor: &Expr) -> Valor {
        if !matches!(valor.escrito().k, ExprK::List(_) | ExprK::RecordLit { .. } | ExprK::Call { .. } | ExprK::Method { .. }) {
            return self.fijo(valor, tipo);
        }
        if let Some(ya) = self.ctes.get(nombre) {
            return ya.clone();
        }
        let da = self.fijo(valor, tipo);
        self.ctes.insert(nombre.to_string(), da.clone());
        da
    }

    /// Lo que vale una constante de ese tipo, o una parte de ella.
    fn fijo(&self, e: &Expr, tipo: &Tipo) -> Valor {
        match &e.escrito().k {
            ExprK::Int(n) => Valor::Int(*n),
            ExprK::Float(x) if tipo.nombre == "F32" => Valor::Float(*x as f32 as f64, true),
            ExprK::Float(x) => Valor::Float(*x, false),
            ExprK::Str(s) => Valor::Str(s.clone()),
            ExprK::Bool(b) => Valor::Bool(*b),
            ExprK::Unary { expr, .. } => match self.fijo(expr, tipo) {
                Valor::Int(n) => Valor::Int(-n),
                Valor::Float(x, f) => Valor::Float(-x, f),
                v => v,
            },
            ExprK::List(v) => lista(v.iter().map(|x| self.fijo(x, &tipo.args[0])).collect()),
            ExprK::RecordLit { nombre, campos } => {
                let suyos = self.records[nombre].campos.iter().filter_map(|c| {
                    let (_, x, _) = campos.iter().find(|x| x.0 == c.nombre)?;
                    Some((c.nombre.clone(), self.fijo(x, &c.tipo)))
                }).collect();
                Valor::Rec(Rc::new(RefCell::new(Rec { nombre: nombre.clone(), campos: suyos })))
            }
            ExprK::Field { nombre, .. } => enumv(&tipo.nombre, nombre, vec![]),
            ExprK::Var(_) => none(),
            _ => {
                let Some((en, nombre, args)) = e.escrito().con_datos() else { return Valor::Unit };
                let suyos: Vec<&Tipo> = match self.casos.get(&tipo.nombre).and_then(|c| c.iter().find(|v| v.nombre == nombre)) {
                    Some(v) => v.campos.iter().map(|c| &c.tipo).collect(),
                    None if en.is_empty() => vec![&tipo.args[(nombre == "Err") as usize]],
                    // Los de la biblioteca llevan textos y enteros, que no miran su tipo.
                    None => vec![tipo; args.len()],
                };
                enumv(&tipo.nombre, nombre, args.iter().zip(suyos).map(|(a, t)| self.fijo(&a.expr, t)).collect())
            }
        }
    }

    fn eval_block(&mut self, b: &Bloque, env: &mut Vec<Marco>) -> R<Valor> {
        env.push(Marco::default());
        let r = self.eval_block_dentro(b, env);
        env.pop();
        r
    }

    fn eval_block_dentro(&mut self, b: &Bloque, env: &mut Vec<Marco>) -> R<Valor> {
        for s in &b.stmts {
            self.exec(s, env)?;
        }
        match &b.cola {
            Some(c) => self.eval(c, env),
            None => Ok(Valor::Unit),
        }
    }

    fn exec(&mut self, s: &Stmt, env: &mut Vec<Marco>) -> R<()> {
        match s {
            Stmt::Let { nombre, valor, .. } => {
                let mut v = self.eval(valor, env)?;
                if matches!(valor.k, ExprK::Field { .. } | ExprK::Index { .. }) {
                    v = v.copia();
                }
                env.last_mut().unwrap().vars.insert(nombre.clone(), Lugar::Celda(celda(v)));
            }
            Stmt::Alias { nombre, lugar, .. } => {
                let l = self.place(lugar, env)?;
                env.last_mut().unwrap().vars.insert(nombre.clone(), l);
            }
            Stmt::Abre { campos, valor, .. } => {
                let v = self.eval(valor, env)?;
                for c in campos {
                    // El registro se ha entregado: nadie más ve sus campos.
                    if let (Some(n), Valor::Rec(r)) = (&c.var, &v) {
                        let x = r.borrow().campo(&c.campo).cloned().unwrap_or(Valor::Unit);
                        env.last_mut().unwrap().vars.insert(n.clone(), Lugar::Celda(celda(x)));
                    }
                }
            }
            Stmt::Assign { destino, valor, pos } => {
                // En `a[i] += x`, el sitio se calcula una sola vez, antes que `x`.
                let junto = es_a_medias(destino, valor);
                let mut sitio = None;
                let mut v = match &valor.k {
                    ExprK::Bin { op, izq, der } if junto || (op == "+" && mismo_sitio(destino, izq)) => {
                        let a = if junto {
                            let l = self.place(destino, env)?;
                            let a = self.get(&l)?;
                            // La de un `sum(…)` está donde el bloque: lo que le toca al bloque no es suyo.
                            if !matches!(&izq.k, ExprK::Var(n) if n == HAY) {
                                self.cambia(izq.pos, &a)?;
                            }
                            sitio = Some(l);
                            a
                        } else {
                            self.eval(izq, env)?
                        };
                        let b = self.eval(der, env)?;
                        // `l += otra`: se añade al final de la misma lista, sin rehacerla.
                        let v = if let (Valor::List(x), Valor::List(y)) = (&a, &b) {
                            let mas: Vec<Valor> = y.borrow().iter().map(Valor::copia).collect();
                            x.borrow_mut().extend(mas);
                            a
                        } else {
                            self.opera(op, a, b, valor.pos)?
                        };
                        self.cambia(valor.pos, &v)?;
                        v
                    }
                    _ => self.eval(valor, env)?,
                };
                if matches!(valor.k, ExprK::Field { .. } | ExprK::Index { .. }) {
                    v = v.copia();
                }
                let sitio = match sitio {
                    Some(l) => l,
                    None => self.place(destino, env)?,
                };
                self.set(&sitio, v)?;
                let mut root = destino;
                while let ExprK::Field { base, .. } | ExprK::Index { base, .. } = &root.k {
                    root = base;
                }
                let ExprK::Var(rn) = &root.k else { return Ok(()) };
                // Lo que contesta un `any(…)` o un `sum(…)` no tiene nombre: no se cuenta como cambia.
                if rn == HAY {
                    return Ok(());
                }
                let rl = self.lookup(env, rn, *pos)?;
                let rv = self.get(&rl)?;
                let (f, l) = (self.fn_actual(), self.label(&rv));
                self.emit("cambio", vec![("fn", f), ("var", json!(rn)), ("destino", json!(fmt_expr(destino))), ("valor", json!(l))]);
                self.tras_cambio(destino, &sitio, *pos)?;
            }
            Stmt::Return { valor, .. } => {
                let v = match valor {
                    Some(v) => self.eval(v, env)?,
                    None => Valor::Unit,
                };
                return Err(Ctl::Ret(v));
            }
            Stmt::Sale { a, .. } => return Err(Ctl::Va(*a)),
            Stmt::Expr { expr, .. } => {
                self.eval(expr, env)?;
            }
        }
        Ok(())
    }

    fn sombreado(env: &[Marco], n: &str) -> bool {
        env.iter().any(|m| m.vars.contains_key(n))
    }

    /// En WASM la pila la pone el navegador (unos 400 KB en un worker de Chrome) y una recursión de Pacto la agota
    /// mucho antes de las `LLAMADAS_EN_WASM`, tanto antes cuanto más anidadas estén sus expresiones (de 0,4 a 2 KB por
    /// llamada). Así que allí cada expresión cuenta un nivel y, pasados `MAX_NIVELES_WASM`, para con R0009 y su
    /// línea en vez de con un error del navegador. En nativo no cuenta: la pila es de 1 GB, y se mira en cada llamada.
    ///
    /// `mira`: si se mira ya que cabe donde va. Va todo en una función porque, partido en dos, cada nivel gasta más pila.
    #[cfg(target_family = "wasm")]
    #[inline(never)]
    fn calcula(&mut self, e: &Expr, env: &mut Vec<Marco>, mira: bool) -> R<Valor> {
        if self.niveles >= MAX_NIVELES_WASM {
            return Err(self.sin_pila(e.pos));
        }
        self.niveles += 1;
        let r = self.eval_k(e, env);
        self.niveles -= 1;
        if mira && let Ok(v) = &r {
            self.cambia(e.pos, v)?;
        }
        r
    }

    #[cfg(not(target_family = "wasm"))]
    #[inline(always)]
    fn calcula(&mut self, e: &Expr, env: &mut Vec<Marco>, mira: bool) -> R<Valor> {
        let r = self.eval_k(e, env);
        if mira && let Ok(v) = &r {
            self.cambia(e.pos, v)?;
        }
        r
    }

    /// Lo que vale una expresión, que cabe donde va.
    #[inline(always)]
    fn eval(&mut self, e: &Expr, env: &mut Vec<Marco>) -> R<Valor> {
        self.calcula(e, env, true)
    }

    /// Lo que da la expresión que hay en `pos` tiene que caber donde va.
    #[inline(always)]
    fn cambia(&mut self, pos: Pos, v: &Valor) -> R<()> {
        match self.tipos().and_then(|c| c.cambios.get(&pos)).cloned() {
            None => Ok(()),
            Some(l) => self.lleva(&l, v),
        }
    }

    #[inline(never)]
    fn lleva(&mut self, l: &[Cambio], v: &Valor) -> R<()> {
        l.iter().try_for_each(|x| self.check_value(&x.a, v, x.pos))
    }

    /// R0009 cuando la pila del navegador no da para más (aparte, para que no agrande el marco de `eval`).
    #[cfg(target_family = "wasm")]
    #[cold]
    #[inline(never)]
    fn sin_pila(&mut self, pos: Pos) -> Ctl {
        let n = self.fn_stack.len();
        let f = self.fn_stack.last().cloned().unwrap_or_else(|| "main".into());
        self.trap("R0009", "recursion_profunda",
                  format!("'{f}' va por {n} llamadas anidadas y la pila del navegador no da para más; mira el caso que corta la recursión"), pos)
    }

    fn eval_k(&mut self, e: &Expr, env: &mut Vec<Marco>) -> R<Valor> {
        match &e.k {
            ExprK::Int(n) => Ok(match self.tipos().and_then(|c| c.decimales.get(&e.pos)) {
                Some(f32_) => Valor::Float(*n as f64, *f32_),
                None => Valor::Int(*n),
            }),
            ExprK::Float(x) => Ok(match self.tipos().and_then(|c| c.decimales.get(&e.pos)) {
                Some(true) => Valor::Float(*x as f32 as f64, true),
                _ => Valor::Float(*x, false),
            }),
            ExprK::Str(s) => Ok(Valor::Str(s.clone())),
            ExprK::Bool(b) => Ok(Valor::Bool(*b)),
            ExprK::Unit | ExprK::Extremo => Ok(Valor::Unit),
            ExprK::Cte { nombre, tipo, valor } => Ok(match self.cte(nombre, tipo, valor) {
                v @ (Valor::List(_) | Valor::Rec(_) | Valor::Enum(_)) => v.copia(),
                v => v,
            }),
            ExprK::Var(n) => {
                if n == "None" {
                    return Ok(none());
                }
                let l = self.lookup(env, n, e.pos)?;
                self.get(&l)
            }
            ExprK::Ref(x) => self.eval(x, env),
            ExprK::Old { id, .. } => {
                let olds = env.iter().rev().find_map(|m| m.olds.clone());
                match olds.and_then(|o| o.get(id).cloned()) {
                    Some(v) => Ok(v),
                    None => Err(self.trap("R0099", "interno", "'__olds__' no está definido".into(), e.pos)),
                }
            }
            ExprK::List(items) => {
                let mut v = Vec::new();
                for i in items {
                    v.push(self.eval(i, env)?);
                }
                Ok(lista(v))
            }
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => self.eval_block(b, env),
            ExprK::Unary { op, expr } => {
                let v = self.eval(expr, env)?;
                if *op == "not" {
                    return Ok(Valor::Bool(!v.verdad()));
                }
                if let ("~", Valor::Int(n)) = (*op, &v) {
                    let t = self.tipo_op(e.pos);
                    return Ok(Valor::Int(da_la_vuelta(!n, t)));
                }
                match v {
                    Valor::Int(n) => Ok(Valor::Int(self.check_int(-n, e.pos, self.tipo_op(e.pos))?)),
                    Valor::Float(x, f) => Ok(Valor::Float(-x, f)),
                    v => Err(self.trap("R0008", "tipos_incompatibles", format!("'-' sobre {}", show_inner(&v)), e.pos)),
                }
            }
            ExprK::Bin { op, izq, der } => self.e_bin(op, izq, der, e.pos, env),
            // Un campo de una constante se lee de ella, sin copiarla.
            ExprK::Field { .. } if e.es_fija() => {
                let l = self.place(e, env)?;
                self.get(&l)
            }
            ExprK::Field { base, nombre } => {
                if let ExprK::Var(b) = &base.k
                    && self.enums.contains(b) && !Self::sombreado(env, b) {
                        return Ok(enumv(b, nombre, vec![]));
                    }
                match self.eval(base, env)? {
                    Valor::Rec(r) => Ok(r.borrow().campo(nombre).cloned().unwrap_or(Valor::Unit)),
                    _ => Err(self.trap("R0099", "interno", format!("'{nombre}' no es un campo"), e.pos)),
                }
            }
            ExprK::Index { .. } => {
                let l = self.place(e, env)?;
                self.get(&l)
            }
            ExprK::Try(x) => {
                let v = self.eval(x, env)?;
                match &v {
                    Valor::Enum(en) if en.variante == "Some" || en.variante == "Ok" => Ok(en.vals[0].clone()),
                    _ => Err(Ctl::Ret(v)),
                }
            }
            ExprK::RecordLit { nombre, campos } => {
                let Some(rec) = self.records.get(nombre).copied() else {
                    return Err(self.trap("R0099", "interno", format!("no existe el registro '{nombre}'"), e.pos));
                };
                let mut vals: HashMap<&str, Valor> = HashMap::new();
                for (fname, fe, _) in campos {
                    vals.insert(fname, self.eval(fe, env)?);
                }
                let campos = rec.campos.iter().map(|c| (c.nombre.clone(), vals.remove(c.nombre.as_str()).unwrap_or(Valor::Unit))).collect();
                Ok(Valor::Rec(Rc::new(RefCell::new(Rec { nombre: nombre.clone(), campos }))))
            }
            ExprK::Call { callee, args } => self.e_call(callee, args, e.pos, env),
            ExprK::Method { recv, nombre, args } if recv.es_array_fill(nombre) => {
                let x = self.eval(&args[0].expr, env)?;
                let n = self.copia.last().and_then(|c| c.as_ref()?.rellenos.get(&e.pos).copied());
                let Some(n) = n else {
                    return Err(self.trap("R0099", "interno", "no se sabe cuántos elementos pone Array.fill".into(), e.pos));
                };
                // Un Array es una lista aquí.
                Ok(lista((0..n).map(|_| x.copia()).collect()))
            }
            ExprK::Method { recv, nombre, args } if nombre == LLENA => {
                let x = self.eval(recv, env)?;
                let n = self.eval(&args[0].expr, env)?;
                let n = if let Valor::Int(n) = n { usize::try_from(n).unwrap_or(usize::MAX) } else { 0 };
                let mut v = Vec::new();
                if v.try_reserve_exact(n).is_err() {
                    self.sin_memoria();
                }
                v.extend((0..n).map(|_| x.copia()));
                Ok(lista(v))
            }
            ExprK::Method { recv, nombre, args } => self.e_method(recv, nombre, args, e.pos, env),
            ExprK::If { cond, then, els } => {
                if self.eval(cond, env)?.verdad() {
                    let r = self.eval_block(then, env);
                    if !matches!(r, Err(Ctl::Va(Salto::SiNo))) {
                        return r;
                    }
                }
                match els {
                    Some(b) => self.eval_block(b, env),
                    None => Ok(Valor::Unit),
                }
            }
            ExprK::While { cond, cuerpo } => {
                while self.eval(cond, env)?.verdad() {
                    self.plazo(e.pos)?;
                    let r = self.eval_block(cuerpo, env);
                    if !Self::otra_vuelta(r)? {
                        break;
                    }
                }
                Ok(Valor::Unit)
            }
            ExprK::For { cual, cambia: true, var, inicio, fin: None, al_reves, cuerpo, .. } => {
                let suya = self.place(inicio, env)?;
                let n = match self.get(&suya)? {
                    Valor::List(l) => l.borrow().len(),
                    _ => 0,
                };
                for i in 0..n {
                    self.plazo(e.pos)?;
                    let i = if *al_reves { n - 1 - i } else { i };
                    let x = Lugar::Indice(Box::new(suya.clone()), i as i128, inicio.pos);
                    if !self.vuelta(cual.as_deref().map(|c| (c, i)), var, x, cuerpo, env)? {
                        break;
                    }
                }
                Ok(Valor::Unit)
            }
            ExprK::For { cual, var, inicio, fin, paso, al_reves, cuerpo, .. } => {
                let mut seq: Vec<Valor> = match fin {
                    Some(f) => {
                        let (a, b) = (self.eval(inicio, env)?, self.eval(f, env)?);
                        let (Valor::Int(a), Valor::Int(b)) = (a, b) else { return Ok(Valor::Unit) };
                        let mut de = 1;
                        if let Some(p) = paso {
                            if let Valor::Int(x) = self.eval(p, env)? {
                                de = x;
                            }
                            if de < 1 {
                                return Err(self.trap("R0014", "paso_de_un_for", format!("el paso de un for tiene que ser 1 o más, y es {de}"), p.pos));
                            }
                        }
                        return self.bucle_rango(var, (a, b, de), *al_reves, cuerpo, e.pos, env);
                    }
                    None => match self.eval(inicio, env)? {
                        Valor::List(l) => l.borrow().clone(),
                        Valor::Str(s) => s.chars().map(|c| Valor::Str(c.to_string())).collect(),
                        _ => vec![],
                    },
                };
                let n = seq.len();
                if *al_reves {
                    seq.reverse();
                }
                for (i, x) in seq.into_iter().enumerate() {
                    self.plazo(e.pos)?;
                    let i = if *al_reves { n - 1 - i } else { i };
                    if !self.vuelta(cual.as_deref().map(|c| (c, i)), var, Lugar::Celda(celda(x)), cuerpo, env)? {
                        break;
                    }
                }
                Ok(Valor::Unit)
            }
            ExprK::Match { subj, brazos } => {
                let (v, lugar) = match subj.con_mut() {
                    Some(l) => {
                        let l = self.place(l, env)?;
                        (self.get(&l)?, Some(l))
                    }
                    // Lo de una constante se mira donde está.
                    None if subj.es_fija() => {
                        let l = self.place(subj, env)?;
                        (self.get(&l)?, None)
                    }
                    None => (self.eval(subj, env)?, None),
                };
                for b in brazos {
                    let mut binds = Vec::new();
                    if Self::encaja(&b.patron, &v, lugar.as_ref(), &mut binds) {
                        let mut m = Marco::default();
                        m.vars.extend(binds);
                        env.push(m);
                        let vale = match &b.si {
                            Some(c) => self.eval(c, env).map(|x| matches!(x, Valor::Bool(true))),
                            None => Ok(true),
                        };
                        let r = match vale {
                            Ok(true) => Some(self.eval(&b.cuerpo, env)),
                            Ok(false) => None,
                            Err(e) => Some(Err(e)),
                        };
                        env.pop();
                        // El salto de un caso puesto es para el `if` de fuera.
                        match r {
                            Some(Err(Ctl::Va(Salto::SiNo))) if !b.puesto => {}
                            Some(r) => return r,
                            None => {}
                        }
                    }
                }
                Err(self.trap("R0099", "interno", "ningún caso del match encaja".into(), e.pos))
            }
        }
    }

    fn bucle_rango(&mut self, var: &str, (a, b, paso): (i128, i128, i128), al_reves: bool, cuerpo: &Bloque, pos: Pos, env: &mut Vec<Marco>) -> R<Valor> {
        // El último de los que hay; hacia atrás es el primero.
        let ultimo = b - 1 - (b - 1 - a).rem_euclid(paso);
        let mut x = a;
        while x < b {
            self.plazo(pos)?;
            let va = if al_reves { ultimo - (x - a) } else { x };
            if !self.vuelta(None, var, Lugar::Celda(celda(Valor::Int(va))), cuerpo, env)? {
                break;
            }
            x += paso;
        }
        Ok(Valor::Unit)
    }

    /// Si tras el cuerpo de un bucle toca otra vuelta: no, si ha salido con `break`.
    fn otra_vuelta(r: R<Valor>) -> R<bool> {
        match r {
            Ok(_) | Err(Ctl::Va(Salto::Sigue)) => Ok(true),
            Err(Ctl::Va(Salto::Rompe)) => Ok(false),
            Err(c) => Err(c),
        }
    }

    fn vuelta(&mut self, cual: Option<(&str, usize)>, var: &str, x: Lugar, cuerpo: &Bloque, env: &mut Vec<Marco>) -> R<bool> {
        let mut m = Marco::default();
        if let Some((c, i)) = cual {
            m.vars.insert(c.into(), Lugar::Celda(celda(Valor::Int(i as i128))));
        }
        m.vars.insert(var.into(), x);
        env.push(m);
        let r = self.eval_block(cuerpo, env);
        env.pop();
        Self::otra_vuelta(r)
    }

    /// Con `en`, lo que se liga es una parte de ese lugar.
    fn encaja(p: &Patron, v: &Valor, en: Option<&Lugar>, binds: &mut Vec<(String, Lugar)>) -> bool {
        match &p.k {
            PatronK::Wild => true,
            PatronK::Varios(v2) => v2.iter().any(|s| Self::encaja(s, v, en, binds)),
            PatronK::Bind(n) => {
                binds.retain(|(k, _)| k != n);
                binds.push((n.clone(), en.cloned().unwrap_or_else(|| Lugar::Celda(celda(v.clone())))));
                true
            }
            PatronK::Lit(l) => match (l, v) {
                (Lit::Int(a), Valor::Int(b)) => a == b,
                (Lit::Str(a), Valor::Str(b)) => a == b,
                (Lit::Bool(a), Valor::Bool(b)) => a == b,
                _ => false,
            },
            PatronK::Rango(..) => matches!((p.tramo(), v), (Some((de, a)), Valor::Int(n)) if (de..=a).contains(n)),
            PatronK::Variant { enumeracion, nombre, subs } => {
                let Valor::Enum(e) = v else { return false };
                if &e.variante != nombre {
                    return false;
                }
                if enumeracion.as_ref().is_some_and(|en| en != &e.enumeracion) {
                    return false;
                }
                subs.iter().zip(&e.vals).enumerate().all(|(k, (sp, sv))| {
                    let suyo = en.map(|l| Lugar::Carga(Box::new(l.clone()), k));
                    Self::encaja(sp, sv, suyo.as_ref(), binds)
                })
            }
        }
    }

    fn e_bin(&mut self, op: &str, izq: &Expr, der: &Expr, pos: Pos, env: &mut Vec<Marco>) -> R<Valor> {
        if op == "and" {
            return Ok(Valor::Bool(self.eval(izq, env)?.verdad() && self.eval(der, env)?.verdad()));
        }
        if op == "or" {
            return Ok(Valor::Bool(self.eval(izq, env)?.verdad() || self.eval(der, env)?.verdad()));
        }
        let (a, b) = (self.eval(izq, env)?, self.eval(der, env)?);
        self.opera(op, a, b, pos)
    }

    fn opera(&mut self, op: &str, a: Valor, b: Valor, pos: Pos) -> R<Valor> {
        // Decimales: IEEE 754, sin parar nunca (entre cero da inf o NaN; con NaN, todo es falso salvo !=).
        if let (Valor::Float(_, fa), Valor::Float(_, fb)) = (&a, &b) {
            let (x, y) = a_par(&a, &b);
            let f32_ = *fa || *fb;
            let r = match op {
                "==" => return Ok(Valor::Bool(x == y)),
                "!=" => return Ok(Valor::Bool(x != y)),
                "<" => return Ok(Valor::Bool(x < y)),
                "<=" => return Ok(Valor::Bool(x <= y)),
                ">" => return Ok(Valor::Bool(x > y)),
                ">=" => return Ok(Valor::Bool(x >= y)),
                "+" => x + y,
                "-" => x - y,
                "*" => x * y,
                "/" => x / y,
                _ => return Err(self.trap("R0008", "tipos_incompatibles", format!("'{op}' entre {} y {}", show_inner(&a), show_inner(&b)), pos)),
            };
            return Ok(Valor::Float(if f32_ { r as f32 as f64 } else { r }, f32_));
        }
        match op {
            "==" => return Ok(Valor::Bool(igual(&a, &b))),
            "!=" => return Ok(Valor::Bool(!igual(&a, &b))),
            "<" | "<=" | ">" | ">=" => {
                let ord = if a.clase() == b.clase() { menor(&a, &b) } else { None };
                let Some(o) = ord else {
                    return Err(self.trap("R0008", "tipos_incompatibles",
                                         format!("no se puede comparar {} con {}", show_inner(&a), show_inner(&b)), pos));
                };
                use std::cmp::Ordering::*;
                return Ok(Valor::Bool(match op {
                    "<" => o == Less,
                    "<=" => o != Greater,
                    ">" => o == Greater,
                    _ => o != Less,
                }));
            }
            _ => {}
        }
        if let (Valor::Str(x), Valor::Str(y), "+") = (&a, &b, op) {
            return Ok(Valor::Str(format!("{x}{y}")));
        }
        if let (Valor::List(x), Valor::List(y), "+") = (&a, &b, op) {
            return Ok(lista(x.borrow().iter().chain(y.borrow().iter()).map(Valor::copia).collect()));
        }
        let (Valor::Int(x), Valor::Int(y)) = (&a, &b) else {
            return Err(self.trap("R0008", "tipos_incompatibles", format!("'{op}' entre {} y {}", show_inner(&a), show_inner(&b)), pos));
        };
        let (x, y) = (*x, *y);
        // Las que dan la vuelta y las de bits necesitan su tipo.
        if matches!(op, "+%" | "-%" | "*%" | "&" | "|" | "^" | "<<" | ">>") {
            let t = self.tipo_op(pos);
            // Entre un U64 y uno con signo, lo que sale puede no caber.
            if let Some(r) = match op { "&" => Some(x & y), "|" => Some(x | y), "^" => Some(x ^ y), _ => None } {
                return Ok(Valor::Int(self.check_int(r, pos, t)?));
            }
            let r = match op {
                "+%" => x.wrapping_add(y),
                "-%" => x.wrapping_sub(y),
                "*%" => x.wrapping_mul(y),
                _ if !(0..t.bits as i128).contains(&y) => {
                    return Err(self.trap("R0013", "desplazamiento_fuera",
                                         format!("no se puede desplazar {y} bits un {}: tiene que ser de 0 a {}", t.nombre(), t.bits - 1), pos));
                }
                "<<" => x.wrapping_shl(y as u32),
                _ => x >> y,
            };
            return Ok(Valor::Int(da_la_vuelta(r, t)));
        }
        // El rango de cada cuenta es el de su tipo, como en lo compilado.
        let tipo = self.tipo_op(pos);
        if (op == "/" || op == "%") && y == 0 {
            return Err(self.trap("R0005", "division_por_cero", "división por cero".into(), pos));
        }
        let r = match op {
            "+" => x.checked_add(y).ok_or_else(|| {
                let ((na, ma), (nb, mb)) = (partes(x), partes(y));
                if na == nb { exacto(na, ma + mb) } else { "?".into() }
            }),
            "-" => x.checked_sub(y).ok_or_else(|| {
                let ((na, ma), (nb, mb)) = (partes(x), partes(y));
                if na != nb { exacto(na, ma + mb) } else { "?".into() }
            }),
            "*" => x.checked_mul(y).ok_or_else(|| {
                let ((na, ma), (nb, mb)) = (partes(x), partes(y));
                exacto(na != nb, ma.saturating_mul(mb))
            }),
            "/" => {
                let q = x.unsigned_abs() / y.unsigned_abs();
                Ok(if (x >= 0) == (y > 0) { q as i128 } else { -(q as i128) })
            }
            _ => {
                let q = (x.unsigned_abs() / y.unsigned_abs()) as i128;
                let q = if (x >= 0) == (y > 0) { q } else { -q };
                Ok(x - y * q)
            }
        };
        match r {
            Ok(v) => Ok(Valor::Int(self.check_int(v, pos, tipo)?)),
            Err(texto) => Err(self.desborde(texto, pos, tipo)),
        }
    }

    fn constructor(&mut self, en: &str, variante: &str, args: &[Arg], env: &mut Vec<Marco>) -> R<Valor> {
        let mut vals = Vec::new();
        for a in args {
            vals.push(self.eval(&a.expr, env)?);
        }
        Ok(enumv(en, variante, vals))
    }

    fn e_call(&mut self, callee: &Expr, args: &[Arg], pos: Pos, env: &mut Vec<Marco>) -> R<Valor> {
        if let ExprK::Field { base, nombre } = &callee.k {
            let en = match &base.k {
                ExprK::Var(b) => b.clone(),
                _ => String::new(),
            };
            return self.constructor(&en, nombre, args, env);
        }
        let ExprK::Var(name) = &callee.k else { return Ok(Valor::Unit) };
        match name.as_str() {
            "Some" => return Ok(some(self.eval(&args[0].expr, env)?)),
            "Ok" => return Ok(ok(self.eval(&args[0].expr, env)?)),
            "Err" => return Ok(err(self.eval(&args[0].expr, env)?)),
            _ => {}
        }
        if self.refined.contains_key(name) {
            // Lo que se le da ya se ha mirado.
            return self.eval(&args[0].expr, env);
        }
        let Some(f) = self.fns.get(name).copied() else {
            return Err(self.trap("R0099", "interno", format!("no existe la función '{name}'"), pos));
        };
        let (mut cells, mut faltan, mut cambian) = (Vec::new(), Vec::new(), Vec::new());
        let vigila = self.tipos().is_some_and(|c| !c.vigilados.is_empty());
        let prestados = self.tipos().and_then(|c| c.prestados.get(&pos)).cloned().unwrap_or_default();
        for (i, a) in args.iter().enumerate() {
            // Lo prestado a quien pide un tipo con condición también se mira ya dentro.
            faltan.extend(prestados.iter().filter(|x| x.0 == i).cloned());
            if a.modo == Modo::Mut {
                let l = self.place(&a.expr, env)?;
                if vigila {
                    cambian.push((&a.expr, l.clone()));
                }
                cells.push(l);
                continue;
            }
            // `f(Poco(12))`: lo que se mira es el 12, para `Poco` ya y para `f` después.
            let mut x = &a.expr;
            while let ExprK::Call { callee, args } = &x.k
                && let ExprK::Var(n) = &callee.k
                && self.refined.contains_key(n)
            {
                x = &args[0].expr;
            }
            let v = self.calcula(x, env, false)?;
            if let Some(l) = self.tipos().and_then(|c| c.cambios.get(&x.pos)).cloned() {
                for x in l.iter() {
                    if x.pos == pos { faltan.push((i, x.a.clone())); } else { self.check_value(&x.a, &v, x.pos)?; }
                }
            }
            cells.push(Lugar::Celda(celda(v)));
        }
        let v = self.call(f, cells, &faltan, pos)?;
        for (e, l) in cambian {
            self.tras_cambio(e, &l, pos)?;
        }
        Ok(v)
    }

    fn sin_memoria(&mut self) -> ! {
        let _ = self.salida.flush();
        eprintln!("fallo en ejecución: no queda memoria");
        std::process::exit(3);
    }

    fn e_method(&mut self, recv: &Expr, n: &str, args: &[Arg], pos: Pos, env: &mut Vec<Marco>) -> R<Valor> {
        if let ExprK::Var(b) = &recv.k
            && self.enums.contains(b) && !Self::sombreado(env, b) {
                let b = b.clone();
                return self.constructor(&b, n, args, env);
            }
        let lugar = if matches!(recv.k, ExprK::Var(_) | ExprK::Field { .. } | ExprK::Index { .. } | ExprK::Cte { .. }) {
            self.place(recv, env)?
        } else {
            Lugar::Celda(celda(self.eval(recv, env)?))
        };
        let r = self.get(&lugar)?;
        // En `u.max(i)`, lo que hay en `u` tiene que caber en lo que sale.
        if matches!(r, Valor::Int(_)) {
            self.cambia(recv.pos, &r)?;
        }
        let mut a = Vec::new();
        for x in args {
            a.push(self.eval(&x.expr, env)?);
        }
        if let Valor::Key(k) = &r {
            let de_red = k.kind == "Listen";
            let res = self.key_method(k, n, &a, pos)?;
            let f = self.fn_actual();
            if n == "restrict" {
                let nueva = self.label(&res);
                self.emit("restriccion", vec![("fn", f), ("llave", json!(self.key_label(k))), ("variable", json!(fmt_expr(recv))),
                                              ("nueva", json!(nueva))]);
            } else {
                let eff = metodo_llave(&k.kind, n).and_then(|m| m.0);
                let detalle: Vec<String> = a.iter().map(|x| if de_red { en_red(x) } else { self.label(x) }).collect();
                let resultado = if de_red { en_red(&res) } else { self.label(&res) };
                self.emit("efecto", vec![("fn", f), ("efecto", json!(eff)), ("metodo", json!(n)), ("llave", json!(self.key_label(k))),
                                         ("variable", json!(fmt_expr(recv))), ("detalle", json!(detalle)), ("resultado", json!(resultado))]);
            }
            return Ok(res);
        }
        let texto = |v: &Valor| match v {
            Valor::Str(s) => s.clone(),
            _ => String::new(),
        };
        let largo = |v: &Valor| match v {
            Valor::Str(s) => s.chars().count() as i128,
            Valor::List(l) => l.borrow().len() as i128,
            _ => 0,
        };
        Ok(match n {
            "to_text" | EN_TEXTO => Valor::Str(show(&r)),
            COMO => Valor::Str(valores::con_forma(&r, args, &a).unwrap_or_else(|| self.sin_memoria())),
            "copy" => r.copia(),
            "len" => Valor::Int(largo(&r)),
            "byte_len" => Valor::Int(texto(&r).len() as i128),
            "hash" => Valor::Int(resume(&r) as i128),
            "bytes" => lista(texto(&r).bytes().map(|b| Valor::Int(b as i128)).collect()),
            "utf8" => {
                let Valor::List(l) = &r else { return Ok(none()) };
                let b: Vec<u8> = l.borrow().iter().map(|x| if let Valor::Int(n) = x { *n as u8 } else { 0 }).collect();
                String::from_utf8(b).map(|s| some(Valor::Str(s))).unwrap_or_else(|_| none())
            }
            TROZO => {
                let Valor::List(l) = &r else { return Ok(Valor::Unit) };
                let hay = l.borrow().len();
                let mut van = [0, hay as i128];
                for (k, x) in args.iter().enumerate() {
                    match (x.expr.hasta_el_final(), &a[k]) {
                        (Some(0), _) => {}
                        (Some(n), _) if n > hay as i128 => {
                            return Err(self.trap("R0004", "indice_fuera", format!("índice -{n} fuera de la lista de {hay} elementos"), pos));
                        }
                        (Some(n), _) => van[k] = hay as i128 - n,
                        (None, Valor::Int(n)) => van[k] = *n,
                        _ => return Ok(Valor::Unit),
                    }
                }
                let [x, y] = &van;
                if !(0 <= *x && x <= y && *y <= hay as i128) {
                    return Err(self.trap("R0004", "indice_fuera", format!("trozo {x}..{y} fuera de la lista de {hay} elementos"), pos));
                }
                lista(l.borrow()[*x as usize..*y as usize].iter().map(Valor::copia).collect())
            }
            "is_empty" => Valor::Bool(largo(&r) == 0),
            "take" => {
                self.set(&lugar, none())?;
                let (f, lab) = (self.fn_actual(), self.label(&none()));
                self.emit("cambio", vec![("fn", f), ("var", json!(fmt_expr(recv))), ("destino", json!(format!("{}.take()", fmt_expr(recv)))), ("valor", json!(lab))]);
                self.tras_cambio(recv, &lugar, pos)?;
                r
            }
            "swap" => {
                let sitio = |k: usize| if let Some(Valor::Int(i)) = a.get(k) { *i } else { -1 };
                let (i, j) = (sitio(0), sitio(1));
                self.cabe(&lugar, i, pos)?;
                let Some(l) = self.cabe(&lugar, j, pos)? else { return Ok(Valor::Unit) };
                l.borrow_mut().swap(i as usize, j as usize);
                let (f, lab) = (self.fn_actual(), self.label(&r));
                let como = fmt_expr(recv);
                self.emit("cambio", vec![("fn", f), ("var", json!(como)), ("destino", json!(format!("{como}.swap(…)"))), ("valor", json!(lab))]);
                self.tras_cambio(recv, &lugar, pos)?;
                Valor::Unit
            }
            "push" | "pop" | "insert" | "remove" | "truncate" => {
                let Valor::List(l) = &r else { return Ok(Valor::Unit) };
                let hay = l.borrow().len();
                let i = if let Some(Valor::Int(i)) = a.first() { *i } else { 0 };
                let cabe = 0 <= i && i < hay as i128 + (n == "insert") as i128;
                if matches!(n, "insert" | "remove") && !cabe {
                    let como = if n == "insert" {
                        format!("no se puede meter en el índice {i} de una lista de {hay} elementos")
                    } else {
                        format!("índice {i} fuera de la lista de {hay} elementos")
                    };
                    return Err(self.trap("R0004", "indice_fuera", como, pos));
                }
                let res = match n {
                    "push" => {
                        l.borrow_mut().push(a[0].clone());
                        // La lista de un `[v for x in l]` no tiene nombre: no se cuenta como cambia.
                        if matches!(&recv.k, ExprK::Var(n) if n == CADA) {
                            return Ok(Valor::Unit);
                        }
                        Valor::Unit
                    }
                    "insert" => {
                        l.borrow_mut().insert(i as usize, a[1].clone());
                        Valor::Unit
                    }
                    "remove" => l.borrow_mut().remove(i as usize),
                    "truncate" => {
                        l.borrow_mut().truncate(i.min(hay as i128) as usize);
                        Valor::Unit
                    }
                    _ => {
                        let x = l.borrow_mut().pop();
                        x.map(some).unwrap_or_else(none)
                    }
                };
                let (f, lab) = (self.fn_actual(), self.label(&r));
                let destino = format!("{}{}", fmt_expr(recv), if n == "pop" { ".pop()".into() } else { format!(".{n}(…)") });
                self.emit("cambio", vec![("fn", f), ("var", json!(fmt_expr(recv))), ("destino", json!(destino)), ("valor", json!(lab))]);
                self.tras_cambio(recv, &lugar, pos)?;
                res
            }
            "get" => {
                let (Valor::List(l), Valor::Int(i)) = (&r, &a[0]) else { return Ok(none()) };
                let l = l.borrow();
                if 0 <= *i && (*i as usize) < l.len() { some(l[*i as usize].clone()) } else { none() }
            }
            "contains" => match &r {
                Valor::Str(s) => Valor::Bool(s.contains(&texto(&a[0]))),
                Valor::List(l) => Valor::Bool(l.borrow().iter().any(|x| igual(x, &a[0]))),
                _ => Valor::Bool(false),
            },
            "split" => {
                let sep = texto(&a[0]);
                if sep.is_empty() {
                    return Err(self.trap("R0099", "interno", "separador vacío".into(), pos));
                }
                lista(texto(&r).split(sep.as_str()).map(|s| Valor::Str(s.into())).collect())
            }
            "lines" => lista(py::splitlines(&texto(&r)).into_iter().map(Valor::Str).collect()),
            "trim" => Valor::Str(texto(&r).trim_matches(es_espacio).to_string()),
            "to_upper" => Valor::Str(texto(&r).to_uppercase()),
            "to_lower" => Valor::Str(texto(&r).to_lowercase()),
            "starts_with" => Valor::Bool(texto(&r).starts_with(&texto(&a[0]))),
            "ends_with" => Valor::Bool(texto(&r).ends_with(&texto(&a[0]))),
            "join" => {
                let Valor::List(l) = &r else { return Ok(Valor::Unit) };
                Valor::Str(l.borrow().iter().map(texto).collect::<Vec<_>>().join(&texto(&a[0])))
            }
            "parse_float" => parse_float(&texto(&r)).map_or_else(none, |x| some(Valor::Float(x, false))),
            "is_some" => Valor::Bool(r.variante() == Some("Some")),
            "is_none" => Valor::Bool(r.variante() == Some("None")),
            "unwrap_or" => match &r {
                Valor::Enum(e) if e.variante == "Some" => e.vals[0].clone(),
                _ => a[0].clone(),
            },
            "to_f64" => match r {
                Valor::Int(n) => Valor::Float(n as f64, false),
                Valor::Float(x, _) => Valor::Float(x, false),
                _ => return Err(self.trap("R0099", "interno", "to_f64 sobre algo que no es un número".into(), pos)),
            },
            "to_f32" => match r {
                Valor::Int(n) => Valor::Float(n as f32 as f64, true),
                Valor::Float(x, _) => Valor::Float(x as f32 as f64, true),
                _ => return Err(self.trap("R0099", "interno", "to_f32 sobre algo que no es un número".into(), pos)),
            },
            "sqrt" => match r {
                Valor::Float(x, true) => Valor::Float((x as f32).sqrt() as f64, true),
                Valor::Float(x, false) => Valor::Float(x.sqrt(), false),
                _ => return Err(self.trap("R0099", "interno", "sqrt sobre algo que no es un decimal".into(), pos)),
            },
            "abs" => match r {
                Valor::Float(x, f) => Valor::Float(x.abs(), f),
                Valor::Int(n) => Valor::Int(self.check_int(n.abs(), pos, self.tipo_op(pos))?),
                _ => return Err(self.trap("R0099", "interno", "abs sobre algo que no es un número".into(), pos)),
            },
            // El otro solo si es menor (o mayor): con un NaN, o si son iguales, este.
            "min" | "max" => match (&r, &a[0]) {
                (Valor::Int(x), Valor::Int(y)) => Valor::Int(if n == "min" { *x.min(y) } else { *x.max(y) }),
                (Valor::Float(x, f), Valor::Float(y, _)) => Valor::Float(if if n == "min" { y < x } else { y > x } { *y } else { *x }, *f),
                _ => return Err(self.trap("R0099", "interno", format!("{n} sobre algo que no es un número"), pos)),
            },
            "to_i64" => match r {
                // Trunca hacia cero; NaN o lo que no cabe en I64 para el programa, como un desbordamiento.
                Valor::Float(x, _) if !x.is_nan() && x.trunc() >= -9223372036854775808.0 && x.trunc() < 9223372036854775808.0 => Valor::Int(x.trunc() as i128),
                Valor::Float(..) => return Err(self.trap("R0003", "desbordamiento", format!("el número {} no cabe en I64", show(&r)), pos)),
                _ => return Err(self.trap("R0099", "interno", "to_i64 sobre algo que no es un decimal".into(), pos)),
            },
            _ if let Some(t) = lee_entero(n).and_then(IntT::de_nombre) => {
                let (menor, mayor) = t.rango();
                parse_int(&texto(&r)).filter(|v| (menor..=mayor).contains(v)).map_or_else(none, |v| some(Valor::Int(v)))
            }
            _ if let Some(t) = envuelve(n).and_then(IntT::de_nombre) => match r {
                Valor::Int(x) => Valor::Int(da_la_vuelta(x, t)),
                _ => return Err(self.trap("R0099", "interno", format!("{n} sobre algo que no es un entero"), pos)),
            },
            "is_ok" => Valor::Bool(r.variante() == Some("Ok")),
            "is_err" => Valor::Bool(r.variante() == Some("Err")),
            _ => return Err(self.trap("R0099", "interno", format!("método desconocido {n}"), pos)),
        })
    }

    // --- llaves ---
    fn red_method(&mut self, k: &KeyV, name: &str, a: &[Valor], pos: Pos) -> R<Valor> {
        let n = match a.first() {
            Some(Valor::Int(n)) => *n as u64,
            _ => 0,
        };
        let dice = |r: Result<(), Fallo>| match r {
            Ok(()) => ok(Valor::Unit),
            Err(f) => err(match f {
                Fallo::EnUso => enumv("NetError", "InUse", vec![]),
                Fallo::Negada => enumv("NetError", "Denied", vec![]),
                Fallo::Cerrada => enumv("NetError", "Closed", vec![]),
                Fallo::NoVale(m) => enumv("NetError", "Invalid", vec![Valor::Str(m)]),
            }),
        };
        Ok(match name {
            "restrict" => match red::limita(k.puerta, n) {
                None => return Err(self.trap("R0007", "llave_ampliada", "restrict no puede dar otra puerta que la de la llave".into(), pos)),
                Some(puerta) => Valor::Key(Rc::new(KeyV { kind: k.kind.clone(), root: k.root.clone(), solo: None, puerta })),
            },
            "listen" => dice(self.red.escucha(k.puerta, n)),
            "send" => {
                let b: Vec<u8> = match a.get(1) {
                    Some(Valor::List(l)) => l.borrow().iter().map(|x| if let Valor::Int(n) = x { *n as u8 } else { 0 }).collect(),
                    _ => vec![],
                };
                dice(self.red.manda(n, &b))
            }
            "close" => {
                self.red.cierra(n);
                Valor::Unit
            }
            _ => {
                // Con un plazo, no se espera más allá de él.
                let queda = self.hasta.map(|h| h.saturating_duration_since(Instant::now()).as_millis() as u64 + 1);
                let v = self.red.espera(queda.map_or(n, |q| q.min(n)));
                self.plazo(pos)?;
                let con = |n: u64| Valor::Int(n as i128);
                lista(v.into_iter().map(|s| match s {
                    Suceso::Abre(c) => enumv("NetEvent", "Open", vec![con(c)]),
                    Suceso::Llega(c, b) => enumv("NetEvent", "Data", vec![con(c), lista(b.into_iter().map(|x| Valor::Int(x as i128)).collect())]),
                    Suceso::Cierra(c) => enumv("NetEvent", "Closed", vec![con(c)]),
                }).collect())
            }
        })
    }

    fn key_method(&mut self, k: &KeyV, name: &str, a: &[Valor], pos: Pos) -> R<Valor> {
        if metodo_llave(&k.kind, name).is_none() {
            return Err(self.trap("R0007", "llave_sin_permiso", format!("una llave {} no permite {name}", k.kind), pos));
        }
        if k.kind == "Listen" {
            return self.red_method(k, name, a, pos);
        }
        let texto = |i: usize| match a.get(i) {
            Some(Valor::Str(s)) => s.clone(),
            Some(v) => show(v),
            None => String::new(),
        };
        let io_err = |v: &str, vals: Vec<Valor>| err(enumv("IoError", v, vals));
        match name {
            "print_error" if self.errores_aparte => {
                let _ = self.salida.flush();
                eprintln!("{}", show(&a[0]));
                Ok(Valor::Unit)
            }
            "print" | "print_error" => {
                let _ = writeln!(self.salida, "{}", show(&a[0]));
                let _ = self.salida.flush();
                Ok(Valor::Unit)
            }
            "read_line" => {
                let mut l = String::new();
                match self.entrada.read_line(&mut l) {
                    Ok(0) | Err(_) => Ok(none()),
                    Ok(_) => {
                        let l = llaves::saltos_universales(&l);
                        Ok(some(Valor::Str(l.trim_end_matches('\n').to_string())))
                    }
                }
            }
            "now_ms" => Ok(Valor::Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i128).unwrap_or(0))),
            "restrict" if k.kind == "Run" => {
                let cual = texto(0);
                if k.solo.as_ref().is_some_and(|s| *s != cual) {
                    return Err(self.trap("R0007", "llave_ampliada", "restrict no puede dar otro programa que el de la llave".into(), pos));
                }
                Ok(Valor::Key(Rc::new(KeyV { kind: k.kind.clone(), root: k.root.clone(), solo: Some(cual), puerta: 0 })))
            }
            "run" | "run_with" => {
                let cual = texto(0);
                let mal = |v: &str, vals: Vec<Valor>| err(enumv("RunError", v, vals));
                if k.solo.as_ref().is_some_and(|s| *s != cual) {
                    return Ok(mal("Denied", vec![]));
                }
                let args: Vec<String> = match a.get(1) {
                    Some(Valor::List(l)) => l.borrow().iter().map(show).collect(),
                    _ => vec![],
                };
                let entrada = (name == "run_with").then(|| texto(2));
                Ok(match proceso::lanza(&cual, &args, entrada.as_deref(), &k.root) {
                    Fin::Bien(s) => ok(Valor::Str(s)),
                    Fin::NoEsta => mal("NotFound", vec![]),
                    Fin::NoVale(m) => mal("Invalid", vec![Valor::Str(m)]),
                    Fin::Mal(n, o, e) => mal("Failed", vec![Valor::Int(n as i128), Valor::Str(o), Valor::Str(e)]),
                })
            }
            "restrict" => match llaves::resolve(&k.root, &texto(0)) {
                None => Err(self.trap("R0007", "llave_ampliada", "restrict no puede salir de la carpeta de la llave".into(), pos)),
                Some(sub) => Ok(Valor::Key(Rc::new(KeyV { kind: k.kind.clone(), root: sub, solo: None, puerta: 0 }))),
            },
            _ => {
                let Some(full) = llaves::resolve(&k.root, &texto(0)) else { return Ok(io_err("Denied", vec![])) };
                let r = match name {
                    "read_text" => std::fs::read(&full).and_then(|b| {
                        String::from_utf8(b).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))
                    }).map(|s| Valor::Str(llaves::saltos_universales(&s))),
                    "read_bytes" => std::fs::read(&full).map(|b| lista(b.into_iter().map(|x| Valor::Int(x as i128)).collect())),
                    "write_bytes" => {
                        let b: Vec<u8> = match a.get(1) {
                            Some(Valor::List(l)) => l.borrow().iter().map(|x| if let Valor::Int(n) = x { *n as u8 } else { 0 }).collect(),
                            _ => vec![],
                        };
                        std::fs::write(&full, b).map(|_| Valor::Unit)
                    }
                    "list" => std::fs::read_dir(&full).map(|d| {
                        let mut v: Vec<String> = d.filter_map(|x| x.ok()).map(|x| x.file_name().to_string_lossy().into_owned()).collect();
                        v.sort();
                        lista(v.into_iter().map(Valor::Str).collect())
                    }),
                    _ => std::fs::write(&full, texto(1)).map(|_| Valor::Unit),
                };
                Ok(match r {
                    Ok(v) => ok(v),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => io_err("NotFound", vec![]),
                    Err(e) => io_err("Invalid", vec![Valor::Str(llaves::strerror(&e))]),
                })
            }
        }
    }

    fn plazo(&mut self, pos: Pos) -> R<()> {
        if let (Some(h), Some(l)) = (self.hasta, self.limite)
            && Instant::now() > h {
                return Err(self.trap("R0010", "tiempo_agotado",
                                     format!("el programa lleva más de {} s sin terminar; ¿un bucle que no acaba nunca?", fmt_g(l)), pos));
            }
        Ok(())
    }
}

/// Lo que da `hash()`: lo mismo que `RESUME`, en `llvm/src/lib.rs`.
fn resume(v: &Valor) -> u64 {
    let n = match v {
        Valor::Str(s) => return s.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3)),
        Valor::Int(n) => *n as u64,
        Valor::Float(x, _) if x.is_nan() => 0x7FF8_0000_0000_0000,
        Valor::Float(x, _) => (x + 0.0).to_bits(),
        _ => 0,
    };
    let n = (n ^ n >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ n >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ n >> 31
}

/// Lo que entra o sale por la red, para la traza: de los bytes, solo cuántos son.
fn en_red(v: &Valor) -> String {
    let uno = |v: &Valor| match v {
        Valor::Enum(e) if e.enumeracion == "NetEvent" => {
            let datos = match e.vals.get(1) {
                Some(Valor::List(l)) => format!(", {} bytes", l.borrow().len()),
                _ => String::new(),
            };
            format!("{}({}{datos})", e.variante, show(&e.vals[0]))
        }
        v => corto(v),
    };
    match v {
        Valor::List(l) if matches!(l.borrow().first(), Some(Valor::Enum(_))) => short(format!("[{}]", l.borrow().iter().take(100).map(uno).collect::<Vec<_>>().join(", "))),
        Valor::List(l) if !l.borrow().is_empty() => format!("{} bytes", l.borrow().len()),
        v => uno(v),
    }
}

/// `str.isspace` de Python: los espacios de Unicode y también los separadores de 0x1c a 0x1f.
fn es_espacio(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `int(texto.strip())` de Python: signo, cifras y guiones bajos entre cifras. None si no es un número
/// o si no cabe en i128, que tampoco cabe en ningún tipo.
fn parse_int(s: &str) -> Option<i128> {
    let t = s.trim_matches(es_espacio);
    let (neg, cuerpo) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if cuerpo.is_empty() || cuerpo.starts_with('_') || cuerpo.ends_with('_') || cuerpo.contains("__") {
        return None;
    }
    if !cuerpo.chars().all(|c| c.is_ascii_digit() || c == '_') {
        return None;
    }
    let cifras: String = cuerpo.chars().filter(|c| *c != '_').collect();
    cifras.parse::<i128>().ok().map(|v| if neg { -v } else { v })
}

/// Un número con decimales o sin ellos: signo, cifras con guiones bajos entre ellas, punto y exponente. None si no lo es o si es
/// tan grande que no cabe: lo que se lee nunca es infinito ni NaN.
fn parse_float(s: &str) -> Option<f64> {
    let t = s.trim_matches(es_espacio);
    let b = t.as_bytes();
    let cifra = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
    // Pasa las cifras que hay desde `k`; un `_`, solo entre dos.
    let cifras = |k: &mut usize| {
        let de = *k;
        while cifra(*k) || (*k > de && b.get(*k) == Some(&b'_') && cifra(*k - 1) && cifra(*k + 1)) {
            *k += 1;
        }
        *k > de
    };
    let mut k = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let mut hay = cifras(&mut k);
    if b.get(k) == Some(&b'.') {
        k += 1;
        hay |= cifras(&mut k);
    }
    if hay && matches!(b.get(k), Some(b'e' | b'E')) {
        k += 1;
        k += usize::from(matches!(b.get(k), Some(b'-' | b'+')));
        hay = cifras(&mut k);
    }
    if !hay || k < b.len() {
        return None;
    }
    let x: f64 = if t.contains('_') { t.replace('_', "").parse() } else { t.parse() }.ok()?;
    x.is_finite().then_some(x)
}
