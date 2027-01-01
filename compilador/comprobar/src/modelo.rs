//! Modelo de un programa para personas: llaves, efectos, contratos y explicaciones (`pacto/modelo.py`).

use crate::tipos::metodo_llave;
use pacto_sintaxis::ast::*;
use pacto_sintaxis::{fmt_expr, fmt_tipo};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

fn key_name(k: &str) -> String {
    match k {
        "Console" => "la consola",
        "FsRead" => "lectura de disco",
        "FsWrite" => "escritura en disco",
        "Clock" => "el reloj",
        "Run" => "lanzar programas",
        "Listen" => "abrir puertas a la red",
        _ => return k.into(),
    }
    .into()
}

fn effect_phrase(e: &str) -> String {
    match e {
        "alloc" => "reservar memoria",
        "console.print" => "escribir en pantalla",
        "console.read" => "leer del teclado",
        "fs.read" => "leer archivos",
        "fs.write" => "escribir archivos",
        "clock.read" => "consultar el reloj",
        "process.run" => "lanzar otros programas",
        "net.listen" => "atender conexiones de la red",
        "par" => "usar varios núcleos",
        "extern" => "llamar a código de fuera que Pacto no comprueba",
        _ => return e.into(),
    }
    .into()
}

fn mode_phrase(m: &str) -> &'static str {
    match m {
        "own" => "se le entrega",
        "ref" => "prestado para leer",
        _ => "prestado para modificar",
    }
}

/// Un nodo del recorrido: lo que el prototipo mira de él.
enum Nodo<'a> {
    Let(&'a str, &'a Expr, u32),
    Expr(&'a Expr),
}

/// Recorre en preorden, con los hijos en el orden de los campos de cada nodo en el prototipo.
fn walk<'a>(b: &'a Bloque, out: &mut Vec<Nodo<'a>>) {
    b.stmts.iter().for_each(|s| walk_s(s, out));
    if let Some(c) = &b.cola {
        walk_e(c, out);
    }
}

fn walk_s<'a>(s: &'a Stmt, out: &mut Vec<Nodo<'a>>) {
    match s {
        Stmt::Let { nombre, valor, pos, .. } => {
            out.push(Nodo::Let(nombre, valor, pos.linea));
            walk_e(valor, out);
        }
        Stmt::Abre { valor, .. } | Stmt::Alias { lugar: valor, .. } => walk_e(valor, out),
        Stmt::Assign { destino, valor, .. } => {
            walk_e(destino, out);
            walk_e(valor, out);
        }
        Stmt::Return { valor, .. } => {
            if let Some(v) = valor {
                walk_e(v, out);
            }
        }
        Stmt::Sale { .. } => {}
        Stmt::Expr { expr, .. } => walk_e(expr, out),
    }
}

/// Si lo que queda de un bloque nombra la variable `n`, antes de que otra se quede con su nombre.
pub(crate) fn nombra(quedan: &[Stmt], cola: Option<&Expr>, n: &str) -> bool {
    ultima(quedan, cola, n).is_some()
}

/// Lo último que la nombra ahí: cuál de las que quedan (lo que vale el bloque va detrás de todas), y dónde.
pub(crate) fn ultima(quedan: &[Stmt], cola: Option<&Expr>, n: &str) -> Option<(usize, pacto_sintaxis::Pos)> {
    let suya = |v: Vec<Nodo>| {
        let donde = |x: &Nodo| match x {
            Nodo::Expr(e) => match &e.k {
                ExprK::Var(m) if m == n => Some(e.pos),
                ExprK::For { par: Some(con), .. } => con.iter().filter(|(m, _)| m == n).map(|c| c.1).max_by_key(|p| (p.linea, p.columna)),
                _ => None,
            },
            Nodo::Let(..) => None,
        };
        v.iter().filter_map(donde).max_by_key(|p| (p.linea, p.columna))
    };
    let mut da = None;
    for (k, s) in quedan.iter().enumerate() {
        let mut v = vec![];
        walk_s(s, &mut v);
        da = suya(v).map(|p| (k, p)).or(da);
        if matches!(s, Stmt::Let { nombre, .. } | Stmt::Alias { nombre, .. } if nombre == n) {
            return da;
        }
    }
    let mut v = vec![];
    cola.iter().for_each(|c| walk_e(c, &mut v));
    suya(v).map(|p| (quedan.len(), p)).or(da)
}

fn walk_e<'a>(e: &'a Expr, out: &mut Vec<Nodo<'a>>) {
    out.push(Nodo::Expr(e));
    match &e.k {
        ExprK::Old { expr: x, .. } | ExprK::Ref(x) | ExprK::Unary { expr: x, .. } | ExprK::Try(x) | ExprK::Field { base: x, .. } => walk_e(x, out),
        ExprK::List(items) => items.iter().for_each(|i| walk_e(i, out)),
        ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => walk(b, out),
        ExprK::Bin { izq, der, .. } => {
            walk_e(izq, out);
            walk_e(der, out);
        }
        ExprK::Index { base, idx } => {
            walk_e(base, out);
            walk_e(idx, out);
        }
        ExprK::RecordLit { campos, .. } => campos.iter().for_each(|(_, v, _)| walk_e(v, out)),
        ExprK::Call { callee: x, args } | ExprK::Method { recv: x, args, .. } => {
            walk_e(x, out);
            args.iter().for_each(|a| walk_e(&a.expr, out));
        }
        ExprK::If { cond, then, els } => {
            walk_e(cond, out);
            walk(then, out);
            if let Some(b) = els {
                walk(b, out);
            }
        }
        ExprK::Match { subj, brazos } => {
            walk_e(subj, out);
            brazos.iter().for_each(|b| {
                b.si.iter().for_each(|c| walk_e(c, out));
                walk_e(&b.cuerpo, out);
            });
        }
        ExprK::While { cond, cuerpo } => {
            walk_e(cond, out);
            walk(cuerpo, out);
        }
        ExprK::For { inicio, fin, paso, cuerpo, .. } => {
            walk_e(inicio, out);
            fin.iter().chain(paso).for_each(|x| walk_e(x, out));
            walk(cuerpo, out);
        }
        _ => {}
    }
}

/// Un diccionario de Python: conserva el orden de la primera inserción y guarda el último valor.
struct Orden<K, V> {
    claves: Vec<K>,
    vals: HashMap<K, V>,
}

impl<K, V> Default for Orden<K, V> {
    fn default() -> Self {
        Orden { claves: Vec::new(), vals: HashMap::new() }
    }
}

impl<K: std::hash::Hash + Eq + Clone, V> Orden<K, V> {
    fn insert(&mut self, k: K, v: V) {
        if !self.vals.contains_key(&k) {
            self.claves.push(k.clone());
        }
        self.vals.insert(k, v);
    }

    fn get(&self, k: &K) -> Option<&V> {
        self.vals.get(k)
    }

    fn valores(self) -> Vec<V> {
        let Orden { claves, mut vals } = self;
        claves.iter().map(|k| vals.remove(k).unwrap()).collect()
    }
}

/// Lo que distingue dos llamadas para no repetirlas: función y, por argumento, parámetro, modo y si es llave.
type Firma = (String, Vec<(String, String, bool)>);

fn fn_model(f: &Funcion, fns: &Orden<String, &Funcion>) -> Map<String, Value> {
    let mut keys: HashMap<String, String> = f.params.iter()
        .filter(|p| p.tipo.nombre == "Key" && !p.tipo.args.is_empty())
        .map(|p| (p.nombre.clone(), p.tipo.args[0].nombre.clone()))
        .collect();
    let mut nodos = Vec::new();
    walk(&f.cuerpo, &mut nodos);
    let mut restricts = Vec::new();
    for n in &nodos {
        if let Nodo::Let(nombre, valor, linea) = n
            && let ExprK::Method { recv, nombre: m, args } = &valor.k
                && let ExprK::Var(r) = &recv.k
                    && m == "restrict" && keys.contains_key(r) {
                        let k = keys[r].clone();
                        keys.insert(nombre.to_string(), k.clone());
                        let carpeta = match args.first().map(|a| &a.expr) {
                            Some(Expr { k: ExprK::Str(s), .. }) => s.clone(),
                            Some(e) => fmt_expr(e),
                            None => "?".into(),
                        };
                        restricts.push(json!({"de": r, "a": nombre, "llave": k, "carpeta": carpeta, "linea": linea}));
                    }
    }
    let mut uses: Orden<(String, String), Value> = Orden::default();
    let mut calls: Vec<(Value, Firma)> = Vec::new();
    for n in &nodos {
        let Nodo::Expr(e) = n else { continue };
        match &e.k {
            ExprK::Method { recv, nombre, .. } => {
                if let ExprK::Var(r) = &recv.k
                    && let Some(k) = keys.get(r)
                        && nombre != "restrict" && nombre != EN_TEXTO && nombre != COMO {
                            let eff = metodo_llave(k, nombre).and_then(|m| m.0);
                            uses.insert((r.clone(), nombre.clone()),
                                        json!({"variable": r, "llave": k, "metodo": nombre, "efecto": eff, "linea": e.pos.linea}));
                        }
            }
            ExprK::Call { callee, args } => {
                if let ExprK::Var(cn) = &callee.k
                    && let Some(callee_fn) = fns.get(cn) {
                        let mut av = Vec::new();
                        let mut sig = Vec::new();
                        for (a, p) in args.iter().zip(&callee_fn.params) {
                            let llave = match &a.expr.k {
                                ExprK::Var(v) => keys.get(v).cloned(),
                                _ => None,
                            };
                            av.push(json!({"parametro": p.nombre, "modo": a.modo.as_str(), "expresion": fmt_expr(&a.expr),
                                           "llave": llave.is_some(), "tipo_llave": llave}));
                            sig.push((p.nombre.clone(), a.modo.as_str().to_string(), llave.is_some()));
                        }
                        calls.push((json!({"fn": callee_fn.nombre, "args": av, "linea": e.pos.linea}), (callee_fn.nombre.clone(), sig)));
                    }
            }
            _ => {}
        }
    }
    let mut vistos = Vec::new();
    let mut uniq = Vec::new();
    for (c, sig) in calls {
        if !vistos.contains(&sig) {
            vistos.push(sig);
            uniq.push(c);
        }
    }
    let contratos = |cs: &[Contrato]| -> Value {
        Value::Array(cs.iter().map(|c| json!({"codigo": fmt_expr(&c.expr), "frase": c.frase})).collect())
    };
    let mut m = Map::new();
    m.insert("nombre".into(), json!(f.nombre));
    m.insert("pub".into(), json!(f.publica));
    m.insert("doc".into(), json!(f.doc));
    m.insert("linea".into(), json!(f.pos.linea));
    m.insert("parametros".into(), Value::Array(f.params.iter()
        .map(|p| json!({"nombre": p.nombre, "modo": p.modo.as_str(), "tipo": fmt_tipo(&p.tipo)})).collect()));
    m.insert("devuelve".into(), json!(fmt_tipo(&f.ret)));
    m.insert("efectos".into(), Value::Array(f.efectos.iter().map(|e| json!(e.0)).collect()));
    m.insert("pura".into(), json!(f.efectos.is_empty()));
    m.insert("requires".into(), contratos(&f.requires));
    m.insert("ensures".into(), contratos(&f.ensures));
    m.insert("restricciones".into(), Value::Array(restricts));
    m.insert("usos_de_llave".into(), Value::Array(uses.valores()));
    m.insert("llamadas".into(), Value::Array(uniq));
    // Solo si es genérica (F8).
    if !f.tipos.is_empty() {
        m.insert("parametros_de_tipo".into(), Value::Array(f.tipos.iter().map(|t| json!(t.0)).collect()));
        if !f.tamanos.is_empty() {
            m.insert("parametros_de_tamano".into(), json!(f.tamanos));
        }
        if !f.numeros.is_empty() {
            m.insert("parametros_numericos".into(), json!(f.numeros));
        }
        if !f.se_ordenan.is_empty() {
            m.insert("parametros_que_se_ordenan".into(), json!(f.se_ordenan));
        }
        if !f.se_copian.is_empty() {
            m.insert("parametros_que_se_copian".into(), json!(f.se_copian));
        }
    }
    // Solo si los hay: el modelo de un programa sin código de fuera no cambia.
    let us = motivos(f);
    if !us.is_empty() {
        m.insert("unsafe".into(), Value::Array(us.iter().map(|(m, l)| json!({"motivo": m, "linea": l})).collect()));
    }
    m
}

/// Los motivos de los `unsafe` de una función, en orden, con su línea.
pub fn motivos(f: &Funcion) -> Vec<(String, u32)> {
    let mut nodos = Vec::new();
    walk(&f.cuerpo, &mut nodos);
    nodos.iter().filter_map(|n| match n {
        Nodo::Expr(Expr { k: ExprK::Unsafe { motivo, .. }, pos }) => Some((motivo.clone(), pos.linea)),
        _ => None,
    }).collect()
}

/// `program_model` del prototipo.
pub fn modelo(p: &Programa) -> Value {
    let mut fns: Orden<String, &Funcion> = Orden::default();
    for it in &p.items {
        if let Item::Fn(f) = it {
            fns.insert(f.nombre.clone(), f);
        }
    }
    let mut funciones: Vec<Map<String, Value>> = fns.claves.iter().map(|n| fn_model(fns.get(n).unwrap(), &fns)).collect();
    let tipos: Vec<Value> = p.items.iter().filter(|i| !matches!(i.clase(), "fn" | "const"))
        .map(|i| {
            let mut t = json!({"nombre": i.nombre(), "clase": i.clase()});
            if !i.tipos().is_empty() {
                t["parametros_de_tipo"] = i.tipos().iter().map(|t| json!(t.0)).collect();
            }
            t
        }).collect();
    let llaves: Vec<Value> = fns.get(&"main".to_string())
        .map(|m| m.params.iter().filter(|p| !p.tipo.args.is_empty() && !p.es_opciones()).map(|p| json!(p.tipo.args[0].nombre)).collect())
        .unwrap_or_default();
    for f in &mut funciones {
        let e = explain(f);
        f.insert("explicacion".into(), json!(e));
    }
    let mut m = Map::new();
    m.insert("modulo".into(), json!(p.nombre));
    m.insert("nivel".into(), json!(p.nivel as i64));
    m.insert("funciones".into(), Value::Array(funciones.into_iter().map(Value::Object).collect()));
    m.insert("tipos".into(), Value::Array(tipos));
    m.insert("llaves_pedidas".into(), Value::Array(llaves));
    if fns.get(&"main".to_string()).is_some_and(|m| m.params.iter().any(|p| p.es_opciones())) {
        m.insert("opciones".into(), json!(true));
    }
    Value::Object(m)
}

fn join_es(items: Vec<String>) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} y {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn explain(f: &Map<String, Value>) -> Vec<String> {
    let mut lines = Vec::new();
    if !s(&f["doc"]).is_empty() {
        lines.push(s(&f["doc"]).to_string());
    }
    let params = f["parametros"].as_array().unwrap();
    if !params.is_empty() {
        let parts = params.iter().map(|p| {
            let tipo = s(&p["tipo"]);
            if tipo.starts_with("Key[") {
                let kind: String = tipo.chars().skip(4).take(tipo.chars().count().saturating_sub(5)).collect();
                format!("{}, una llave de {}", s(&p["nombre"]), key_name(&kind))
            } else {
                format!("{} ({}, {})", s(&p["nombre"]), tipo, mode_phrase(s(&p["modo"])))
            }
        }).collect();
        lines.push(format!("Recibe {}.", join_es(parts)));
    }
    if s(&f["devuelve"]) != "()" {
        lines.push(format!("Devuelve {}.", s(&f["devuelve"])));
    }
    if f["pura"].as_bool().unwrap() {
        lines.push("Es pura: no toca pantalla, teclado, disco ni reloj.".into());
    } else {
        lines.push(format!("Puede {}.", join_es(f["efectos"].as_array().unwrap().iter().map(|e| effect_phrase(s(e))).collect())));
    }
    for r in f["restricciones"].as_array().unwrap() {
        lines.push(format!("Limita su llave de {} a la carpeta {}/.", key_name(s(&r["llave"])), s(&r["carpeta"])));
    }
    let calls = f["llamadas"].as_array().unwrap();
    if !calls.is_empty() {
        let mut ns: Vec<String> = calls.iter().map(|c| s(&c["fn"]).to_string()).collect();
        ns.sort();
        ns.dedup();
        lines.push(format!("Usa {}.", join_es(ns)));
    }
    let frase = |c: &Value| if !s(&c["frase"]).is_empty() { s(&c["frase"]).to_string() } else { s(&c["codigo"]).to_string() };
    for r in f["requires"].as_array().unwrap() {
        lines.push(format!("Exige: {}.", frase(r)));
    }
    for e in f["ensures"].as_array().unwrap() {
        lines.push(format!("Garantiza: {}.", frase(e)));
    }
    lines
}

/// `explain_text` del prototipo.
pub fn explicar(m: &Value) -> String {
    let mut out = vec![format!("Módulo {} (nivel {}).", s(&m["modulo"]), m["nivel"])];
    let llaves = m["llaves_pedidas"].as_array().unwrap();
    if !llaves.is_empty() {
        out.push(format!("Pide al sistema: {}.", join_es(llaves.iter().map(|k| key_name(s(k))).collect())));
    }
    for f in m["funciones"].as_array().unwrap() {
        out.push(String::new());
        out.push(s(&f["nombre"]).to_string());
        for l in f["explicacion"].as_array().unwrap() {
            out.push(format!("  {}", s(l)));
        }
    }
    out.join("\n")
}
