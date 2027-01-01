//! La orden `pacto`: check, run, resumen, explica, modelo y traza, como el prototipo de Python, y build (nativo o WASM).

mod biblioteca;
mod construir;
mod enlazar;
mod fmt;
mod propio;
mod salida;

use pacto_comprobar::tipado::TPrograma;
use pacto_sintaxis::modulos::{cargar, Fichero};
use pacto_sintaxis::{ast::Programa, Diag};
use pacto_ejecutar::Interprete;
use pacto_llvm::Destino;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::process::ExitCode;

pub const USO: &str = "Uso:
  pacto check   programa.pacto [--json]
  pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE ...] [--allow Run | Listen=PUERTA ...] [--limite SEGUNDOS] [[--] OPCIONES DEL PROGRAMA]
  pacto resumen programa.pacto
  pacto explica programa.pacto
  pacto modelo  programa.pacto [--comprobaciones]
  pacto traza   programa.pacto [--root CARPETA] [--deny LLAVE ...] [--allow Run | Listen=PUERTA ...] [--stdin] [--limite SEGUNDOS] [--sin-ejecutar]
  pacto build   programa.pacto [-o SALIDA] [--target x86_64|aarch64|wasm32-wasip1|amigaos4|morphos|powerpc] [--emit-llvm] [--deprisa]
  pacto prueba  programa.pacto ... [--casos N] [--semilla N] [--rompe FICHERO.pacto]
  pacto fmt     [--root CARPETA] [--check | --ver] RUTA ...
  pacto mejora  [--ver] RUTA ...
  pacto arregla [--ver] RUTA ...
  pacto enlazar BIBLIOTECA [--cabecera FICHERO.h ...] FUNCIÓN ...
  pacto --version

--limite corta con R0010 el programa que pase de esos segundos sin terminar. run no tiene plazo si no se pide;
traza, 10 s (como el patio de juegos).";

/// Fuente, programa (si se pudo analizar), errores y avisos.
pub struct Frente {
    /// El texto del fichero de entrada.
    pub fuente: String,
    /// Todos los ficheros del programa, el de entrada primero.
    pub ficheros: Vec<Fichero>,
    pub prog: Option<Programa>,
    /// El programa con el tipo de cada expresión, si no hay errores.
    pub tipado: Option<TPrograma>,
    pub errores: Vec<Diag>,
    pub avisos: Vec<Diag>,
}

/// Analiza y comprueba el programa que empieza en `path`, con los módulos que use. Un tipo que no se puede saber (E0901) solo se
/// ve al darlos todos, y se dice como los demás errores.
pub fn frente(path: &str, fuente: String) -> Frente {
    let leer = |r: &str| std::fs::read_to_string(r).map_err(|e| e.to_string());
    let c = cargar(path, fuente.clone(), &leer);
    match c.prog {
        None => Frente { fuente, ficheros: c.ficheros, prog: None, tipado: None, errores: c.errores, avisos: vec![] },
        Some(p) => {
            let (mut errores, avisos) = pacto_comprobar::comprobar(&p, "");
            let mut tipado = None;
            if errores.is_empty() {
                match pacto_comprobar::tipado::tipar(&p) {
                    Ok(t) => tipado = Some(t),
                    Err(e) => errores = e,
                }
            }
            Frente { fuente, ficheros: c.ficheros, prog: Some(p), tipado, errores, avisos }
        }
    }
}

/// Un texto entre comillas, con las letras de control escritas con su número.
fn entre_comillas(s: &str) -> String {
    let mut da = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => da.extend(['\\', c]),
            '\0' => da += "\\0",
            '\t' => da += "\\t",
            '\n' => da += "\\n",
            '\r' => da += "\\r",
            c if c < ' ' || c == '\x7f' => da += &format!("\\u{{{:x}}}", c as u32),
            c => da.push(c),
        }
    }
    da + "\""
}

/// El hash de contenido de un módulo: SHA-256 de sus tokens, así que no cambia al reformatearlo ni al tocar sus
/// comentarios. En hexadecimal.
pub fn huella(fuente: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    if let Ok((toks, _)) = pacto_sintaxis::lexico::tokenize(fuente) {
        for t in toks {
            use pacto_sintaxis::lexico::Tk;
            // Cada uno con su clase y lo que vale; un decimal, por sus bits. Lo mismo, en propio/resumen.pacto.
            let t = match &t.tk {
                Tk::Int(n) => format!("Int({n})"),
                Tk::Float(x, _) => format!("Float({})", x.to_bits()),
                Tk::Str(s) | Tk::Sigue(s) | Tk::Como(s) => format!("Str({})", entre_comillas(s)),
                Tk::Ident(s) => format!("Ident({})", entre_comillas(s)),
                Tk::Region(s) => format!("Region({})", entre_comillas(s)),
                Tk::Kw(s) => format!("Kw({})", entre_comillas(s)),
                Tk::P(s) => format!("P({})", entre_comillas(s)),
                Tk::Eof => "Eof".into(),
            };
            h.update(t.as_bytes());
            h.update(b"\n");
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Los módulos de un programa de varios ficheros: nombre, ruta y hash de contenido.
fn modulos_json(f: &Frente) -> Value {
    Value::Array(f.ficheros.iter().map(|x| json!({"modulo": x.modulo, "ruta": x.ruta, "sha256": huella(&x.fuente)})).collect())
}

/// Una línea de `pacto resumen` por función.
fn linea_resumen(it: &pacto_sintaxis::ast::Funcion, nombre: &str) {
    let effs: Vec<&str> = it.efectos.iter().map(|e| e.0.as_str()).collect();
    let effs = if effs.is_empty() { "pura".into() } else { effs.join(", ") };
    let modes: Vec<String> = it.params.iter().map(|p| {
        let m = if p.modo == pacto_sintaxis::ast::Modo::Own { String::new() } else { format!("{} ", p.modo.as_str()) };
        format!("{}: {m}{}", p.nombre, pacto_sintaxis::fmt_tipo(&p.tipo))
    }).collect();
    let contratos = if it.requires.is_empty() && it.ensures.is_empty() {
        String::new()
    } else {
        format!(" · {} requires, {} ensures", it.requires.len(), it.ensures.len())
    };
    // Los parámetros de tipo de una genérica (F8).
    let tipos: Vec<String> = it.tipos.iter().map(|(n, _)| {
        if it.numeros.contains(n) {
            return format!("{n}: Num");
        }
        let c: Vec<&str> = [("Copy", &it.se_copian), ("Ord", &it.se_ordenan), ("Size", &it.tamanos)].iter()
            .filter(|(_, v)| v.contains(n)).map(|(c, _)| *c).collect();
        if c.is_empty() { n.clone() } else { format!("{n}: {}", c.join(" + ")) }
    }).collect();
    let nombre = if tipos.is_empty() { nombre.to_string() } else { format!("{nombre}[{}]", tipos.join(", ")) };
    println!("  {}fn {}({}) -> {}  · efectos: {effs}{contratos}", if it.publica { "pub " } else { "" }, nombre,
             modes.join(", "), pacto_sintaxis::fmt_tipo(&it.ret));
    for (motivo, linea) in pacto_comprobar::modelo::motivos(it) {
        println!("    unsafe (línea {linea}): {motivo}");
    }
}

/// `pacto resumen`: el manifiesto (llaves que pide) y la firma de cada función. Con varios módulos, cada uno con su
/// hash de contenido y sus funciones.
fn resumen(f: &Frente) -> u8 {
    let Some(prog) = &f.prog else {
        salida::informe(&f.ficheros, &f.errores, &f.avisos, false, None);
        return 1;
    };
    println!("módulo {} · nivel {}", prog.nombre, prog.nivel);
    let fns: Vec<&pacto_sintaxis::ast::Funcion> = prog.items.iter().filter_map(|i| match i {
        pacto_sintaxis::ast::Item::Fn(f) => Some(f),
        _ => None,
    }).collect();
    if let Some(main) = fns.iter().find(|f| f.nombre == "main") {
        let keys: Vec<&str> = main.params.iter().filter(|p| !p.tipo.args.is_empty() && !p.es_opciones()).map(|p| p.tipo.args[0].nombre.as_str()).collect();
        println!("llaves que pide al sistema: {}", if keys.is_empty() { "ninguna".into() } else { keys.join(", ") });
        if main.params.iter().any(|p| p.es_opciones()) {
            println!("recibe lo que se escriba detrás del programa");
        }
    }
    if f.ficheros.len() == 1 {
        for it in fns {
            linea_resumen(it, &it.nombre);
        }
        return if f.errores.is_empty() { 0 } else { 1 };
    }
    for (i, x) in f.ficheros.iter().enumerate() {
        if i > 0 {
            println!("módulo {} · {}", x.modulo, x.ruta);
        }
        println!("  sha256 {}", huella(&x.fuente));
        for it in &fns {
            let corto = if i == 0 {
                (!it.nombre.contains('.')).then_some(it.nombre.as_str())
            } else {
                it.nombre.strip_prefix(&format!("{}.", x.modulo)).filter(|r| !r.contains('.'))
            };
            if let Some(c) = corto {
                linea_resumen(it, c);
            }
        }
    }
    if f.errores.is_empty() { 0 } else { 1 }
}

/// Plazo por defecto de `traza`, en segundos (el mismo que el patio de juegos).
const LIMITE_TRAZA: f64 = 10.0;

/// Ejecuta `main` con la salida y la entrada dadas: eventos, código y diagnóstico de fallo si lo hubo.
fn ejecutar(prog: &Programa, tipos: &TPrograma, como: &Lanzamiento, opciones: &[String], limite: Option<f64>, aparte: bool, salida: Box<dyn Write + '_>,
            entrada: Box<dyn BufRead + '_>) -> (Vec<Value>, pacto_ejecutar::Final) {
    let mut it = Interprete::nuevo(prog, Some(tipos), Path::new(&como.raiz), salida, entrada, limite);
    it.errores_aparte = aparte;
    it.red.permisos = como.puertas.clone();
    let r = it.ejecutar_main(&como.negar, opciones);
    (std::mem::take(&mut it.eventos), r)
}

/// `trace_src` del prototipo: comprueba, ejecuta si se puede y lo devuelve todo en un JSON. Sin `correr` solo
/// comprueba (`--sin-ejecutar`, lo que hace el patio mientras se escribe) y `codigo` queda `null` si no hay errores.
fn traza(path: &str, f: &Frente, como: &Lanzamiento, entrada: String, limite: f64, correr: bool) -> Value {
    let Some(prog) = &f.prog else {
        let diags: Vec<Value> = f.errores.iter().map(|e| salida::diag_json(e, &f.ficheros, "error")).collect();
        return json!({"archivo": path, "fuente": f.fuente, "modelo": null, "eventos": [], "salida": "", "diagnosticos": diags});
    };
    let modelo = pacto_comprobar::modelo::modelo(prog);
    let mut diags: Vec<Value> = f.errores.iter().map(|e| salida::diag_json(e, &f.ficheros, "error")).collect();
    diags.extend(f.avisos.iter().map(|w| salida::diag_json(w, &f.ficheros, "aviso")));
    let mut eventos = Vec::new();
    let mut out: Vec<u8> = Vec::new();
    let codigo: Value = if !f.errores.is_empty() {
        json!(1)
    } else if !correr {
        Value::Null
    } else {
        let (ev, r) = ejecutar(prog, f.tipado.as_ref().expect("sin errores hay tipos"), como, &[], Some(limite), false, Box::new(&mut out), Box::new(std::io::Cursor::new(entrada.into_bytes())));
        eventos = ev;
        match r {
            Ok((c, err)) => {
                if let Some(e) = err {
                    out.extend_from_slice(format!("main terminó con error: {e}\n").as_bytes());
                }
                json!(c)
            }
            Err(d) => {
                diags.push(salida::diag_json(&d, &f.ficheros, "ejecucion"));
                json!(3)
            }
        }
    };
    json!({"archivo": path, "fuente": f.fuente, "modelo": modelo, "eventos": eventos,
           "salida": String::from_utf8_lossy(&out), "codigo": codigo, "diagnosticos": diags})
}

/// Cuántas comprobaciones quita `pacto build` y cuáles quedan (función, tipo y posición), en el orden del programa.
fn comprobaciones(tipado: &TPrograma) -> Value {
    let mut mir = pacto_mir::bajar(tipado);
    let inf = pacto_mir::demostrar(&mut mir);
    let quedan: Vec<Value> = inf
        .quedan
        .iter()
        .map(|q| json!({"funcion": pacto_mir::nombre_visible(&q.funcion), "tipo": q.tipo, "linea": q.pos.linea, "columna": q.pos.columna}))
        .collect();
    json!({"quitadas": inf.quitadas, "quedan": quedan})
}

/// Cómo se lanza un programa: su carpeta, las llaves que no se le dan, su plazo y lo que se escribió detrás para él.
pub struct Lanzamiento {
    pub raiz: String,
    pub negar: Vec<String>,
    /// Lo que va detrás de cada `--allow`, tal cual.
    pub conceder: Vec<String>,
    /// Las puertas que se pueden abrir, sacadas de ahí.
    pub puertas: Vec<pacto_sintaxis::red::Permiso>,
    pub limite: Option<f64>,
    pub opciones: Vec<String>,
    pub como_json: bool,
}

/// Lee lo que va detrás de `pacto ORDEN programa.pacto`. `Err`: lo que está mal.
pub fn lanzamiento(argv: &[String]) -> Result<Lanzamiento, String> {
    let cmd = argv[0].as_str();
    let (mut raiz, mut negar, mut conceder, mut limite) = (".".to_string(), Vec::new(), Vec::new(), None);
    let mut i = 2;
    while i < argv.len() {
        match argv[i].as_str() {
            "--root" => {
                raiz = argv.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--limite" => {
                match argv.get(i + 1).and_then(|s| s.trim().parse::<f64>().ok()) {
                    Some(l) => limite = Some(l),
                    None => return Err("--limite pide un número de segundos".into()),
                }
                i += 2;
            }
            "--deny" => {
                negar.extend(argv.get(i + 1).cloned());
                i += 2;
            }
            "--allow" => {
                conceder.extend(argv.get(i + 1).cloned());
                i += 2;
            }
            "--" if cmd == "run" => {
                i += 1;
                break;
            }
            // Lo primero que `run` no conoce ya es del programa.
            o if cmd == "run" && o != "--json" => break,
            _ => i += 1,
        }
    }
    // Lanzar programas se concede a propósito, y en WASM no se puede.
    if cfg!(target_family = "wasm") || !conceder.iter().any(|k| k == "Run") {
        negar.push("Run".into());
    }
    let puertas = pacto_sintaxis::red::permisos(&conceder)?;
    if cfg!(target_family = "wasm") || puertas.is_empty() {
        negar.push("Listen".into());
    }
    Ok(Lanzamiento {
        raiz,
        negar,
        conceder,
        puertas,
        limite,
        opciones: argv.get(i..).unwrap_or_default().to_vec(),
        como_json: argv[..i.min(argv.len())].iter().any(|a| a == "--json"),
    })
}

#[cfg(not(target_family = "wasm"))]
fn main() -> ExitCode {
    // Pila grande: la recursión de Pacto llega a 10.000 llamadas anidadas antes de cortar con R0009.
    let hilo = std::thread::Builder::new().stack_size(pacto_ejecutar::PILA).spawn(principal).expect("hilo principal");
    hilo.join().unwrap_or(ExitCode::from(101))
}

/// En WASM no hay hilos: la pila grande la fija el enlazador (`compilador/.cargo/config.toml`).
#[cfg(target_family = "wasm")]
fn main() -> ExitCode {
    principal()
}

fn principal() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if propio::pedido() && argv.first().is_some_and(|a| ["check", "build", "resumen", "explica", "modelo", "enlazar", "traza"].contains(&a.as_str())) {
        return propio::lanza(&argv);
    }
    if propio::pedido() && argv.len() > 1 && argv[0] == "run" {
        return propio::ejecuta(&argv);
    }
    if argv.first().is_some_and(|a| a == "build") {
        return construir::build(&argv);
    }
    if argv.first().is_some_and(|a| a == "enlazar") {
        return enlazar::enlazar(&argv);
    }
    // Solo están escritas en Pacto.
    if argv.first().is_some_and(|a| ["prueba", "mejora", "arregla"].contains(&a.as_str())) {
        return propio::lanza(&argv);
    }
    if argv.first().is_some_and(|a| a == "fmt") {
        return fmt::fmt(&argv[1..]);
    }
    if argv.first().is_some_and(|a| a == "--version") {
        println!("pacto {} (Pacto 0.2)", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    const ORDENES: [&str; 6] = ["check", "run", "resumen", "explica", "modelo", "traza"];
    if argv.len() < 2 || !ORDENES.contains(&argv[0].as_str()) {
        eprintln!("{USO}");
        return ExitCode::from(2);
    }
    let (cmd, path) = (argv[0].as_str(), argv[1].as_str());
    let fuente = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("no puedo leer {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let como = match lanzamiento(&argv) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let opciones = &como.opciones;
    let (limite, como_json) = (como.limite, como.como_json);
    let f = frente(path, fuente);
    if cmd == "traza" {
        let mut entrada = String::new();
        if argv.iter().any(|a| a == "--stdin") {
            let _ = std::io::stdin().read_to_string(&mut entrada);
        }
        let correr = !argv.iter().any(|a| a == "--sin-ejecutar");
        if correr && f.errores.is_empty() && f.prog.as_ref().is_some_and(construir::con_extern) {
            eprintln!("{path} usa código de fuera y la traza no lo sabe seguir: usa 'pacto run', o 'pacto traza --sin-ejecutar'");
            return ExitCode::from(2);
        }
        let v = traza(path, &f, &como, entrada, limite.unwrap_or(LIMITE_TRAZA), correr);
        println!("{}", salida::json_con_sangria(&v, 1));
        return ExitCode::from(if f.prog.is_none() { 1 } else { 0 });
    }
    if cmd == "resumen" {
        return ExitCode::from(resumen(&f));
    }
    if cmd == "explica" || cmd == "modelo" {
        let Some(prog) = &f.prog else {
            salida::informe(&f.ficheros, &f.errores, &f.avisos, false, None);
            return ExitCode::from(1);
        };
        let mut m = pacto_comprobar::modelo::modelo(prog);
        if f.ficheros.len() > 1
            && let Some(o) = m.as_object_mut()
        {
            o.insert("modulos".into(), modulos_json(&f));
        }
        if cmd == "modelo"
            && argv.iter().any(|a| a == "--comprobaciones")
            && let Some(tipado) = &f.tipado
            && let Some(o) = m.as_object_mut()
        {
            o.insert("comprobaciones".into(), comprobaciones(tipado));
        }
        if cmd == "explica" {
            println!("{}", pacto_comprobar::modelo::explicar(&m));
        } else {
            println!("{}", salida::json_con_sangria(&m, 2));
        }
        return ExitCode::from(0);
    }
    if !f.errores.is_empty() || cmd == "check" {
        salida::informe(&f.ficheros, &f.errores, &f.avisos, como_json, None);
        if !como_json && f.errores.is_empty() {
            let n = f.avisos.len();
            eprintln!("{path}: correcto{}", if n > 0 { format!(" ({n} aviso(s))") } else { String::new() });
        }
        return ExitCode::from(if f.errores.is_empty() { 0 } else { 1 });
    }
    if !f.avisos.is_empty() && !como_json {
        salida::informe(&f.ficheros, &[], &f.avisos, false, None);
    }
    let prog = f.prog.as_ref().unwrap();
    let recibe = prog.items.iter().any(|i| matches!(i, pacto_sintaxis::ast::Item::Fn(f) if f.nombre == "main" && f.params.iter().any(|p| p.es_opciones())));
    if !recibe && let Some(o) = opciones.first() {
        eprintln!("este programa no recibe opciones, y sobra '{o}'");
        return ExitCode::from(2);
    }
    if construir::con_extern(prog) {
        if como_json {
            eprintln!("{path} usa código de fuera: se compila para ejecutarlo, y así 'run' no da --json");
            return ExitCode::from(2);
        }
        // Deprisa: aquí lo que se espera es a que arranque.
        return ExitCode::from(construir::compilar_y_ejecutar(|bin| construir::compilar(&f, path, bin, Destino::nativo(), construir::Que::Deprisa), &como));
    }
    let stdin = std::io::stdin();
    let (_, r) = ejecutar(prog, f.tipado.as_ref().expect("sin errores hay tipos"), &como, opciones, limite, true, Box::new(std::io::stdout()), Box::new(stdin.lock()));
    match r {
        Err(d) => {
            if como_json {
                let v = json!({"archivo": path, "ok": false, "diagnosticos": [salida::diag_json(&d, &f.ficheros, "ejecucion")]});
                println!("{}", salida::json_con_sangria(&v, 2));
            } else {
                eprint!("{}", salida::texto(&d, &f.ficheros, "ejecucion"));
            }
            ExitCode::from(3)
        }
        Ok((c, err)) => {
            if let Some(e) = err {
                eprintln!("main terminó con error: {e}");
            }
            ExitCode::from(c as u8)
        }
    }
}
