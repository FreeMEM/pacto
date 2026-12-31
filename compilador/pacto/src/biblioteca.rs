//! Las bibliotecas de C de un programa (F7): lo que dice `pacto.toml`, cómo se enlazan y si las declaraciones de los
//! bloques `extern` coinciden con la cabecera de C.
//!
//! ```toml
//! [biblioteca.sqlite3]
//! nivel = "c"
//! pkg-config = "sqlite3"            # o una lista
//! version = "3.45"                  # la mínima
//! cabecera = "sqlite3.h"            # o una lista
//! trozos = ["datos/puente.c"]       # C pequeño que se compila con el programa
//! motivo = "…"
//!
//! [biblioteca.sqlite3.amigaos4]     # lo que cambia para un destino sin pkg-config: amigaos4, morphos o powerpc
//! libs = ["-lsqlite3"]
//! cflags = ["-DSIN_HILOS"]
//! ```

use pacto_comprobar::tipado::{IntT, TExterna, TRecurso, TPrograma, TN};
use pacto_sintaxis::ast::Modo;
use pacto_sintaxis::{Arreglo, Diag, Pos};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Lo que hay que añadir a la orden de clang.
#[derive(Default, Debug)]
pub struct Enlace {
    pub cflags: Vec<String>,
    pub trozos: Vec<PathBuf>,
    pub libs: Vec<String>,
}

fn e1305(msg: String, pos: Pos) -> Diag {
    Diag::nuevo("E1305", "biblioteca_no_encontrada", msg, pos)
}

/// `pacto.toml` más cercano, desde la carpeta raíz del proyecto hacia arriba.
pub fn buscar_toml(raiz: &str) -> Option<PathBuf> {
    let r = Path::new(if raiz.is_empty() { "." } else { raiz }).canonicalize().ok()?;
    r.ancestors().map(|d| d.join("pacto.toml")).find(|p| p.is_file())
}

/// Un texto o una lista de textos.
fn textos(t: &toml::Table, clave: &str) -> Result<Vec<String>, String> {
    let mal = || format!("'{clave}' es un texto o una lista de textos");
    match t.get(clave) {
        None => Ok(vec![]),
        Some(toml::Value::String(s)) => Ok(vec![s.clone()]),
        Some(toml::Value::Array(v)) => v.iter().map(|x| x.as_str().map(String::from).ok_or_else(mal)).collect(),
        Some(_) => Err(mal()),
    }
}

/// `pkg-config` con estas opciones: su salida en trozos.
fn pkg_config(args: &[&str]) -> Result<Vec<String>, String> {
    let o = Command::new("pkg-config").args(args).output().map_err(|e| format!("no puedo lanzar pkg-config: {e}"))?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&o.stdout).split_whitespace().map(String::from).collect())
}

/// Las bibliotecas que usa el programa y dónde se nombra cada una por primera vez.
pub fn usadas(p: &TPrograma) -> Vec<(String, Pos)> {
    let mut v: Vec<(String, Pos)> = Vec::new();
    for (lib, pos) in p.externas.iter().map(|x| (&x.lib, x.pos)).chain(p.recursos.iter().map(|r| (&r.lib, r.pos))) {
        if !v.iter().any(|(l, _)| l == lib) {
            v.push((lib.clone(), pos));
        }
    }
    v
}

/// Lee `pacto.toml`, busca cada biblioteca y comprueba las declaraciones contra sus cabeceras.
///
/// Con `destino`, uno de los que no tienen `pkg-config`: las declaraciones se comprueban igual, con las cabeceras de aquí, y se
/// enlaza con lo que diga su tabla.
pub fn preparar(p: &TPrograma, raiz: &str, destino: Option<&str>) -> Result<Enlace, Vec<Diag>> {
    let mut enlace = Enlace::default();
    let libs = usadas(p);
    let Some((lib1, primera)) = libs.first().cloned() else { return Ok(enlace) };
    let Some(ruta) = buscar_toml(raiz) else {
        return Err(vec![e1305(format!("el programa usa la biblioteca '{}' y no hay pacto.toml en la raíz del proyecto", lib1), primera)
            .con(vec![Arreglo::nuevo("crear_pacto_toml", format!("crea pacto.toml con [biblioteca.{lib1}]"))])]);
    };
    let doc = std::fs::read_to_string(&ruta).map_err(|e| e.to_string())
        .and_then(|s| s.parse::<toml::Table>().map_err(|e| e.to_string()))
        .map_err(|e| vec![e1305(format!("no puedo leer {}: {e}", ruta.display()), primera)])?;
    let base = ruta.parent().unwrap_or(Path::new("."));
    let mut errores = Vec::new();
    for (lib, pos) in &libs {
        let suyas: Vec<&TExterna> = p.externas.iter().filter(|y| y.lib == *lib).collect();
        let recursos: Vec<&TRecurso> = p.recursos.iter().filter(|y| y.lib == *lib).collect();
        let Some(t) = doc.get("biblioteca").and_then(|b| b.get(lib)).and_then(|b| b.as_table()) else {
            errores.push(e1305(format!("'{}' no está en pacto.toml", lib), *pos)
                .con(vec![Arreglo::nuevo("declarar_biblioteca", format!("añade [biblioteca.{}] con su nivel, su cabecera y su motivo", lib))]));
            continue;
        };
        match una(t, base, lib, *pos, &suyas, &recursos, destino, &mut enlace) {
            Ok(()) => {}
            Err(e) => errores.extend(e),
        }
    }
    if errores.is_empty() { Ok(enlace) } else { Err(errores) }
}

fn una(t: &toml::Table, base: &Path, lib: &str, pos: Pos, suyas: &[&TExterna], recursos: &[&TRecurso], destino: Option<&str>, enlace: &mut Enlace) -> Result<(), Vec<Diag>> {
    let falla = |m: String| vec![e1305(format!("biblioteca '{lib}': {m}"), pos)];
    match t.get("nivel").and_then(|n| n.as_str()) {
        Some("c") => {}
        Some(n) => return Err(falla(format!("el nivel '{n}' aún no se sabe enlazar; de momento solo \"c\""))),
        None => return Err(falla("falta nivel = \"c\"".into())),
    }
    if t.get("motivo").and_then(|m| m.as_str()).is_none_or(|m| m.trim().is_empty()) {
        return Err(falla("falta el motivo: por qué hace falta y por qué no hay algo más seguro".into()));
    }
    let lee = |c: &str| textos(t, c).map_err(falla);
    let (paquetes, cabeceras) = (lee("pkg-config")?, lee("cabecera")?);
    let mut cflags = Vec::new();
    if !paquetes.is_empty() {
        let mut pide = Vec::new();
        match t.get("version") {
            None => {}
            Some(toml::Value::String(v)) => pide.push(format!("--atleast-version={v}")),
            Some(_) => return Err(falla("version es un texto: \"3.45\"".into())),
        }
        for q in &paquetes {
            // Un nombre que empezara por '-' sería una opción de pkg-config.
            if q.starts_with('-') {
                return Err(falla(format!("'{q}' no es un paquete de pkg-config")));
            }
            pkg_config(&["--exists", "--print-errors", q]).map_err(|e| falla(format!("pkg-config no la encuentra: {e}")))?;
            if let Some(v) = pide.first() {
                pkg_config(&[v, q]).map_err(|_| {
                    let hay = pkg_config(&["--modversion", q]).unwrap_or_default().join(" ");
                    falla(format!("hace falta '{q}' {} o más nueva y está la {hay}", &v["--atleast-version=".len()..]))
                })?;
            }
            cflags.extend(pkg_config(&["--cflags", q]).map_err(falla)?);
            if destino.is_none() {
                enlace.libs.extend(pkg_config(&["--libs", q]).map_err(falla)?);
            }
        }
    }
    let mut trozos = Vec::new();
    for c in lee("trozos")? {
        let r = Path::new(&c);
        if r.components().any(|k| !matches!(k, Component::Normal(_) | Component::CurDir)) || r.extension().is_none_or(|e| e != "c") {
            return Err(falla(format!("el trozo '{c}' tiene que ser un .c de dentro del proyecto")));
        }
        let r = base.join(r);
        if !r.is_file() {
            return Err(falla(format!("no existe el trozo {}", r.display())));
        }
        trozos.push(r);
    }
    comprobar_cabecera(suyas, recursos, &cabeceras, &trozos, &cflags, base).map_err(|e| match e {
        Cabecera::Clang(m) => falla(format!("clang no puede leer sus cabeceras:\n{m}")),
        Cabecera::Distintas(v) => v,
    })?;
    if let Some(d) = destino {
        match t.get(d).and_then(|x| x.as_table()) {
            Some(suya) => {
                enlace.cflags.extend(textos(suya, "cflags").map_err(falla)?);
                enlace.libs.extend(textos(suya, "libs").map_err(falla)?);
            }
            // Solo trozos de C del proyecto: no hay nada más que enlazar.
            None if paquetes.is_empty() => {}
            None => return Err(falla(format!("no dice cómo se enlaza para {d}: falta [biblioteca.{lib}.{d}] con sus libs"))),
        }
    } else {
        enlace.cflags.extend(cflags);
    }
    enlace.trozos.extend(trozos);
    Ok(())
}

pub enum Cabecera {
    Clang(String),
    Distintas(Vec<Diag>),
}

/// Lo que de un tipo de C importa para llamarlo.
#[derive(Clone, Debug, PartialEq)]
pub enum TipoC {
    Entero { bits: u32, con_signo: bool },
    /// Un `enum`: 32 bits, y su signo lo elige el compilador de C.
    Enum,
    Flotante(u32),
    Bool,
    Void,
    /// A qué apunta, y si C promete no escribir ahí (`const`).
    Puntero(Box<TipoC>, bool),
    /// Estructuras por valor y lo demás que no cruza (su nombre).
    Otro(String),
}

#[derive(Clone, Debug)]
pub struct FuncionC {
    pub ret: TipoC,
    pub params: Vec<(String, TipoC)>,
    pub variable: bool,
    /// Los tipos como los escribe la cabecera.
    pub escrito: String,
}

/// Las funciones que declaran unas cabeceras y unos trozos, leídas del árbol de clang.
pub fn leer_cabeceras(cabeceras: &[String], trozos: &[PathBuf], cflags: &[String], base: &Path) -> Result<HashMap<String, FuncionC>, String> {
    let mut fuente = String::new();
    for c in cabeceras {
        if c.contains(['"', '\n', '>']) {
            return Err(format!("'{c}' no es el nombre de una cabecera"));
        }
        fuente += &format!("#include \"{c}\"\n");
    }
    for t in trozos {
        fuente += &format!("#include \"{}\"\n", t.display());
    }
    let mut h = Command::new("clang")
        .args(["-x", "c", "-std=gnu17", "-fsyntax-only", "-Xclang", "-ast-dump=json"]).args(cflags).arg("-I").arg(base).arg("-")
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .spawn().map_err(|e| format!("no puedo lanzar clang: {e}"))?;
    // El árbol no sale hasta que clang ha leído toda la entrada, que es corta: escribirla antes no se atasca.
    {
        use std::io::Write;
        h.stdin.take().expect("entrada").write_all(fuente.as_bytes()).map_err(|e| e.to_string())?;
    }
    let o = h.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    let mut de = serde_json::Deserializer::from_slice(&o.stdout);
    de.disable_recursion_limit();
    let v = <Value as serde::Deserialize>::deserialize(&mut de).map_err(|e| format!("no entiendo el árbol de clang: {e}"))?;
    let vacio = Vec::new();
    let items = v["inner"].as_array().unwrap_or(&vacio);
    let mut alias: HashMap<&str, &str> = HashMap::new();
    for i in items {
        if i["kind"] == "TypedefDecl"
            && let (Some(n), Some(t)) = (i["name"].as_str(), i["type"]["desugaredQualType"].as_str().or(i["type"]["qualType"].as_str()))
        {
            alias.insert(n, t);
        }
    }
    let mut r = HashMap::new();
    for i in items {
        if i["kind"] != "FunctionDecl" {
            continue;
        }
        let (Some(n), Some(q)) = (i["name"].as_str(), i["type"]["qualType"].as_str()) else { continue };
        let params = i["inner"].as_array().unwrap_or(&vacio).iter().filter(|p| p["kind"] == "ParmVarDecl").enumerate().map(|(k, p)| {
            let t = p["type"]["desugaredQualType"].as_str().or(p["type"]["qualType"].as_str()).unwrap_or("?");
            (p["name"].as_str().map_or_else(|| format!("a{k}"), String::from), tipo_c(t, &alias))
        }).collect();
        r.insert(n.to_string(), FuncionC {
            ret: tipo_c(retorno(q), &alias),
            params,
            variable: i["variadic"] == true,
            escrito: q.to_string(),
        });
    }
    Ok(r)
}

/// El tipo que devuelve, de `int (const char *, void (*)(int))`: lo de antes del paréntesis de los argumentos.
fn retorno(q: &str) -> &str {
    let mut hondo = 0;
    for (i, c) in q.char_indices().rev() {
        match c {
            ')' => hondo += 1,
            '(' => {
                hondo -= 1;
                if hondo == 0 {
                    return q[..i].trim();
                }
            }
            _ => {}
        }
    }
    q
}

fn tipo_c(t: &str, alias: &HashMap<&str, &str>) -> TipoC {
    // El tipo, y si es `const`.
    fn mira(t: &str, alias: &HashMap<&str, &str>, saltos: u32) -> (TipoC, bool) {
        let (mut t, mut fijo) = (t.trim(), false);
        // Una función o un vector como argumento son un puntero.
        if t.contains("(*") || t.contains("(^") || t.ends_with(']') || t.ends_with(')') {
            return (TipoC::Puntero(Box::new(TipoC::Otro(t.into())), false), false);
        }
        loop {
            let antes = t;
            for q in ["const", "volatile", "restrict", "__restrict"] {
                if let Some(r) = t.strip_suffix(q)
                    && r.ends_with(['*', ' '])
                {
                    fijo |= q == "const";
                    t = r.trim_end();
                }
                if let Some(r) = t.strip_prefix(q)
                    && r.starts_with(' ')
                    // En `const char *`, lo fijo es el `char`: lo mira la vuelta de dentro.
                    && !(q == "const" && t.ends_with('*'))
                {
                    fijo |= q == "const";
                    t = r.trim_start();
                }
            }
            if t == antes {
                break;
            }
        }
        if let Some(r) = t.strip_suffix('*') {
            let (a, escribe_no) = mira(r, alias, saltos);
            return (TipoC::Puntero(Box::new(a), escribe_no), fijo);
        }
        let ent = |bits, con_signo| TipoC::Entero { bits, con_signo };
        let tipo = match t {
            "void" => TipoC::Void,
            "_Bool" | "bool" => TipoC::Bool,
            "float" => TipoC::Flotante(32),
            "double" => TipoC::Flotante(64),
            // `char` tiene signo en x86-64 y no en ARM64: como puntero da igual, y suelto vale cualquiera.
            "char" | "signed char" => ent(8, true),
            "unsigned char" => ent(8, false),
            "short" => ent(16, true),
            "unsigned short" => ent(16, false),
            "int" => ent(32, true),
            "unsigned int" => ent(32, false),
            // Linux de 64 bits: long son 64.
            "long" | "long long" => ent(64, true),
            "unsigned long" | "unsigned long long" => ent(64, false),
            t if t.starts_with("enum ") => TipoC::Enum,
            t => match alias.get(t) {
                Some(d) if *d != t && saltos < 32 => {
                    let (d, f) = mira(d, alias, saltos + 1);
                    fijo |= f;
                    d
                }
                _ => TipoC::Otro(t.into()),
            },
        };
        (tipo, fijo)
    }
    mira(t, alias, 0).0
}

/// Cómo se escribe en Pacto un tipo de C, para el arreglo y para `pacto enlazar`.
pub fn en_pacto(t: &TipoC) -> String {
    match t {
        TipoC::Entero { bits, con_signo } => format!("{}{bits}", if *con_signo { 'I' } else { 'U' }),
        TipoC::Enum => "I32".into(),
        TipoC::Flotante(b) => format!("F{b}"),
        TipoC::Bool => "Bool".into(),
        TipoC::Void => "()".into(),
        TipoC::Puntero(a, _) => match &**a {
            TipoC::Otro(_) | TipoC::Void | TipoC::Enum | TipoC::Bool => "CPtr[()]".into(),
            // Los textos de C.
            TipoC::Entero { bits: 8, .. } => "CPtr[U8]".into(),
            a => format!("CPtr[{}]", en_pacto(a)),
        },
        TipoC::Otro(n) => format!("<{n}>"),
    }
}

/// ¿Es `t` (con su modo) lo que espera C en `c`?
fn coincide(modo: Modo, t: &TN, c: &TipoC) -> bool {
    let apunta = |t: &TN, c: &TipoC| match c {
        // A `void *` va cualquier cosa.
        TipoC::Puntero(a, _) => **a == TipoC::Void || matches!((t, &**a), (TN::Int(i), TipoC::Entero { bits: 8, .. }) if i.bits == 8) || coincide(Modo::Own, t, a),
        _ => false,
    };
    match (modo, t) {
        (Modo::Own | Modo::Ref, TN::Recurso(_)) => matches!(c, TipoC::Puntero(a, _) if !matches!(**a, TipoC::Puntero(..))),
        (Modo::Own, TN::Opt(a)) => coincide(Modo::Own, a, c),
        (Modo::Own, TN::Int(i)) => match c {
            TipoC::Entero { bits, con_signo } => *bits == i.bits as u32 && *con_signo == i.con_signo,
            TipoC::Enum => i.bits == 32,
            _ => false,
        },
        (Modo::Own, TN::Float(b)) => *c == TipoC::Flotante(*b as u32),
        (Modo::Own, TN::Bool) => *c == TipoC::Bool,
        (Modo::Own, TN::Unit) => *c == TipoC::Void,
        (Modo::Own, TN::CPtr(a)) => match (&**a, c) {
            // CPtr[()] es `void *`, o un puntero a algo que Pacto no sabe leer.
            (TN::Unit, TipoC::Puntero(..)) => true,
            (a, c) => apunta(a, c),
        },
        (_, TN::Text) => apunta(&TN::Int(IntT { bits: 8, con_signo: false }), c),
        (_, TN::List(a) | TN::Array(a, _)) => apunta(a, c),
        (Modo::Mut, t) => apunta(t, c),
        _ => false,
    }
}

/// ¿Se presta para leer algo en lo que C puede escribir? Pacto cuenta con que un `ref` no cambia, y un texto literal
/// está en memoria de solo lectura. Un recurso solo lo toca C: ahí no importa.
fn c_escribe_en_ref(modo: Modo, t: &TN, c: &TipoC) -> bool {
    modo == Modo::Ref && matches!(t, TN::Text | TN::List(_) | TN::Array(..)) && matches!(c, TipoC::Puntero(_, false))
}

fn comprobar_cabecera(suyas: &[&TExterna], recursos: &[&TRecurso], cabeceras: &[String], trozos: &[PathBuf], cflags: &[String], base: &Path) -> Result<(), Cabecera> {
    let fs = leer_cabeceras(cabeceras, trozos, cflags, base).map_err(Cabecera::Clang)?;
    let mut mal = Vec::new();
    for r in recursos {
        let e = |m: String| Diag::nuevo("E1304", "no_coincide_con_c", m, r.pos);
        match fs.get(&r.cierre) {
            None => mal.push(e(format!("la cabecera no declara '{}', que cierra {}", r.cierre, r.nombre))),
            Some(f) if f.variable || f.params.len() != 1 || !coincide(Modo::Own, &TN::Recurso(r.nombre.clone()), &f.params[0].1) => {
                mal.push(e(format!("'{}' no puede cerrar {}: tiene que recibir solo su puntero, y en C es {}", r.cierre, r.nombre, f.escrito)));
            }
            Some(_) => {}
        }
    }
    for x in suyas {
        let e = |m: String| Diag::nuevo("E1304", "no_coincide_con_c", m, x.pos);
        let Some(f) = fs.get(&x.simbolo) else {
            mal.push(e(format!("la cabecera no declara '{}'", x.simbolo))
                .con(vec![Arreglo::nuevo("revisar_cabecera", "revisa el nombre, o añade la cabecera que la declara a pacto.toml")]));
            continue;
        };
        if f.variable {
            mal.push(e(format!("'{}' recibe un número variable de argumentos: envuélvela en un trozo en C", x.simbolo)));
            continue;
        }
        let ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{n}: {}", en_pacto(t))).collect();
        let buena = format!("fn {}({}) -> {}", x.simbolo, ps.join(", "), en_pacto(&f.ret));
        let arreglo = || vec![Arreglo::nuevo("declarar_como_c", format!("en C es {}; en Pacto, por ejemplo: {buena}", f.escrito))];
        if f.params.len() != x.params.len() {
            mal.push(e(format!("'{}' recibe {} argumento(s) en C y {} aquí", x.simbolo, f.params.len(), x.params.len())).con(arreglo()));
            continue;
        }
        for (k, ((m, t), (_, c))) in x.params.iter().zip(&f.params).enumerate() {
            if !coincide(*m, t, c) {
                mal.push(e(format!("el argumento {} de '{}' es {} aquí y no coincide con C", k + 1, x.simbolo, t.nombre())).con(arreglo()));
            } else if c_escribe_en_ref(*m, t, c) {
                mal.push(e(format!("el argumento {} de '{}' se presta con ref y C puede escribir en él: su puntero no es const", k + 1, x.simbolo))
                    .con(vec![Arreglo::nuevo("prestar_mut", format!("en C es {}; si escribe, pásale un mut Array o una mut List; si solo lee, envuélvela en un trozo en C que reciba const", f.escrito))]));
            }
        }
        if !coincide(Modo::Own, &x.ret, &f.ret) {
            mal.push(e(format!("'{}' devuelve {} aquí y no coincide con C", x.simbolo, x.ret.nombre())).con(arreglo()));
        }
    }
    if mal.is_empty() { Ok(()) } else { Err(Cabecera::Distintas(mal)) }
}

/// Para `pacto enlazar`: las opciones de clang y las cabeceras de una biblioteca según `pacto.toml`, o según
/// `pkg-config` con su mismo nombre. Vacías si no se sabe nada.
pub fn opciones(lib: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let t = match buscar_toml("") {
        None => None,
        Some(r) => std::fs::read_to_string(&r).map_err(|e| e.to_string())
            .and_then(|s| s.parse::<toml::Table>().map_err(|e| e.to_string()))
            .map_err(|e| format!("no puedo leer {}: {e}", r.display()))?
            .get("biblioteca").and_then(|b| b.get(lib)).and_then(|b| b.as_table()).cloned(),
    };
    let Some(t) = t else {
        let cflags = if lib.starts_with('-') { vec![] } else { pkg_config(&["--cflags", lib]).unwrap_or_default() };
        return Ok((cflags, vec![]));
    };
    let mut cflags = Vec::new();
    for q in textos(&t, "pkg-config")?.iter().filter(|q| !q.starts_with('-')) {
        cflags.extend(pkg_config(&["--cflags", q])?);
    }
    Ok((cflags, textos(&t, "cabecera")?))
}
