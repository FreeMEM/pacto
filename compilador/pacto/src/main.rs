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
