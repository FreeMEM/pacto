//! La orden `pacto`: check, run, resumen, explica, modelo y traza, como el prototipo de Python.

mod salida;

use pacto_sintaxis::{analizar, ast::Programa, Diag};
use std::process::ExitCode;

const USO: &str = "Uso:
  pacto check   programa.pacto [--json]
  pacto run     programa.pacto [--json] [--root CARPETA] [--deny LLAVE ...] [--limite SEGUNDOS]
  pacto resumen programa.pacto
  pacto explica programa.pacto
  pacto modelo  programa.pacto
  pacto traza   programa.pacto [--root CARPETA] [--deny LLAVE ...] [--stdin] [--limite SEGUNDOS]

--limite corta con R0010 el programa que pase de esos segundos sin terminar. run no tiene plazo si no se pide;
traza, 10 s (como el patio de juegos).";

/// Fuente, programa (si se pudo analizar), errores y avisos.
pub struct Frente {
    pub fuente: String,
    pub prog: Option<Programa>,
    pub errores: Vec<Diag>,
    pub avisos: Vec<Diag>,
}

pub fn frente(fuente: String) -> Frente {
    match analizar(&fuente) {
        Err(e) => Frente { fuente, prog: None, errores: vec![e], avisos: vec![] },
        Ok(p) => {
            let (errores, avisos) = pacto_comprobar::comprobar(&p, "");
            Frente { fuente, prog: Some(p), errores, avisos }
        }
    }
}

/// `pacto resumen`: el manifiesto (llaves que pide) y la firma de cada función.
fn resumen(path: &str, f: &Frente) -> u8 {
    let Some(prog) = &f.prog else {
        salida::informe(path, &f.fuente, &f.errores, &f.avisos, false, None);
        return 1;
    };
    println!("módulo {} · nivel {}", prog.nombre, prog.nivel);
    let fns: Vec<&pacto_sintaxis::ast::Funcion> = prog.items.iter().filter_map(|i| match i {
        pacto_sintaxis::ast::Item::Fn(f) => Some(f),
        _ => None,
    }).collect();
    if let Some(main) = fns.iter().find(|f| f.nombre == "main") {
        let keys: Vec<&str> = main.params.iter().filter(|p| !p.tipo.args.is_empty()).map(|p| p.tipo.args[0].nombre.as_str()).collect();
        println!("llaves que pide al sistema: {}", if keys.is_empty() { "ninguna".into() } else { keys.join(", ") });
    }
    for it in fns {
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
        println!("  {}fn {}({}) -> {}  · efectos: {effs}{contratos}", if it.publica { "pub " } else { "" }, it.nombre,
                 modes.join(", "), pacto_sintaxis::fmt_tipo(&it.ret));
    }
    if f.errores.is_empty() { 0 } else { 1 }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    const ORDENES: [&str; 6] = ["check", "run", "resumen", "explica", "modelo", "traza"];
    if argv.len() < 2 || !ORDENES.contains(&argv[0].as_str()) {
        eprintln!("{USO}");
        return ExitCode::from(2);
    }
    let (cmd, path) = (argv[0].as_str(), argv[1].as_str());
    let como_json = argv.iter().any(|a| a == "--json");
    let fuente = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("no puedo leer {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let f = frente(fuente);
    if cmd == "resumen" {
        return ExitCode::from(resumen(path, &f));
    }
    if cmd == "explica" || cmd == "modelo" {
        let Some(prog) = &f.prog else {
            salida::informe(path, &f.fuente, &f.errores, &f.avisos, false, None);
            return ExitCode::from(1);
        };
        let m = pacto_comprobar::modelo::modelo(prog);
        if cmd == "explica" {
            println!("{}", pacto_comprobar::modelo::explicar(&m));
        } else {
            println!("{}", salida::json_con_sangria(&m, 2));
        }
        return ExitCode::from(0);
    }
    if !f.errores.is_empty() || cmd == "check" {
        salida::informe(path, &f.fuente, &f.errores, &f.avisos, como_json, None);
        if !como_json && f.errores.is_empty() {
            let n = f.avisos.len();
            eprintln!("{path}: correcto{}", if n > 0 { format!(" ({n} aviso(s))") } else { String::new() });
        }
        return ExitCode::from(if f.errores.is_empty() { 0 } else { 1 });
    }
    ExitCode::from(2)
}
