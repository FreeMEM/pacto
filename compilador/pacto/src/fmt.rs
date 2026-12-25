//! `pacto fmt`: lanza `propio/fmt.pacto`, escrito en Pacto y compilado al lado de este binario como `pacto-fmt`
//! (`cargo tareas fmt`). `PACTO_FMT` dice otro sitio.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

pub fn fmt(opciones: &[String]) -> ExitCode {
    let programa = std::env::var_os("PACTO_FMT").map(PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.with_file_name(format!("pacto-fmt{}", std::env::consts::EXE_SUFFIX))));
    let Some(programa) = programa else {
        eprintln!("no sé dónde está pacto-fmt: dilo con PACTO_FMT");
        return ExitCode::from(1);
    };
    match Command::new(&programa).args(opciones).output() {
        Ok(o) => {
            use std::io::Write;
            let _ = std::io::stdout().write_all(&o.stdout);
            // Un programa de Pacto dice así que su `main` devolvió un error; aquí es solo el mensaje.
            let dice = String::from_utf8_lossy(&o.stderr);
            eprint!("{}", dice.strip_prefix("main terminó con error: ").unwrap_or(&dice));
            ExitCode::from(o.status.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("falta {}: lo construye 'cargo tareas fmt' en compilador/ (o di dónde está con PACTO_FMT)", programa.display());
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("no puedo lanzar {}: {e}", programa.display());
            ExitCode::from(1)
        }
    }
}
