//! `pacto enlazar`: escribe el bloque `extern` de unas funciones de C a partir de su cabecera, para no copiar las
//! firmas a mano. Lo que la cabecera no dice queda marcado: los efectos, qué puntero es un recurso y con qué se
//! cierra, y cuál puede ser nulo.

use crate::biblioteca::{en_pacto, leer_cabeceras, opciones, TipoC};
use std::path::Path;
use std::process::ExitCode;

/// Las palabras del lenguaje, que no pueden ser el nombre de un argumento.
fn nombre(n: &str) -> String {
    let limpio = n.trim_start_matches('_');
    let choca = limpio.is_empty() || !matches!(pacto_sintaxis::lexico::tokenize(limpio).map(|t| t.0.into_iter().next().map(|t| t.tk)),
                                               Ok(Some(pacto_sintaxis::lexico::Tk::Ident(_))));
    if choca { format!("a_{limpio}") } else { limpio.to_string() }
}

pub fn enlazar(argv: &[String]) -> ExitCode {
    let (mut lib, mut cabeceras, mut funciones) = (None, Vec::new(), Vec::new());
    let mut i = 1;
    while i < argv.len() {
        if argv[i] == "--cabecera" {
            cabeceras.extend(argv.get(i + 1).cloned());
            i += 1;
        } else if lib.is_none() {
            lib = Some(argv[i].clone());
        } else {
            funciones.push(argv[i].clone());
        }
        i += 1;
    }
    let (Some(lib), false) = (lib, funciones.is_empty()) else {
        eprintln!("{}", crate::USO);
        return ExitCode::from(2);
    };
    // Lo que diga pacto.toml de esa biblioteca, si está; las cabeceras de la orden mandan.
    let (cflags, suyas) = match opciones(&lib) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let cabeceras = if cabeceras.is_empty() { suyas } else { cabeceras };
    if cabeceras.is_empty() {
        eprintln!("no sé qué cabecera leer: usa --cabecera, o ponla en pacto.toml");
        return ExitCode::from(2);
    }
    let fs = match leer_cabeceras(&cabeceras, &[], &cflags, Path::new(".")) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("clang no puede leer la cabecera:\n{e}");
            return ExitCode::from(1);
        }
    };
    let mut mal = false;
    println!("// Generado con 'pacto enlazar'. La cabecera no dice los efectos, qué puntero hay que cerrar");
    println!("// (type X drop f;) ni cuál puede ser nulo (Option[X]): revísalo en cada función.");
    println!("extern \"C\" lib \"{lib}\" {{");
    for n in &funciones {
        let Some(f) = fs.get(n) else {
            eprintln!("la cabecera no declara '{n}'");
            mal = true;
            continue;
        };
        let no_cruza = f.params.iter().map(|p| &p.1).chain([&f.ret]).any(|t| matches!(t, TipoC::Otro(_)));
        let ps: Vec<String> = f.params.iter().map(|(n, t)| format!("{}: {}", nombre(n), en_pacto(t))).collect();
        println!("    // {}", f.escrito);
        if f.variable || no_cruza {
            println!("    // '{n}' necesita un trozo en C: lleva argumentos variables o una estructura por valor.");
        } else {
            println!("    fn {n}({}) -> {};", ps.join(", "), en_pacto(&f.ret));
        }
    }
    println!("}}");
    ExitCode::from(mal as u8)
}
