//! `pacto check` y `pacto build` escritos en Pacto: con `PACTO_PROPIO=1` los hace `propio/orden.pacto`, compilado al lado de
//! este binario como `pacto-orden` (`cargo tareas propio`). `PACTO_ORDEN` dice otro sitio.

use crate::{construir, fmt};
use pacto_llvm::Destino;
use std::io::ErrorKind;
use std::process::{Command, ExitCode};

/// ¿Se ha pedido el compilador escrito en Pacto?
pub fn pedido() -> bool {
    std::env::var_os("PACTO_PROPIO").is_some_and(|v| v == "1")
}

/// Lanza la orden escrita en Pacto con las llaves de toda la máquina, como las tiene este binario. Le dice en qué carpeta
/// está y dónde está `libpacto_rt.a`, que ella no puede saber.
pub fn lanza(argv: &[String]) -> ExitCode {
    let (Some(programa), Ok(en)) = (fmt::al_lado("pacto-orden", "PACTO_ORDEN"), std::env::current_dir()) else {
        eprintln!("no sé dónde está pacto-orden, o en qué carpeta estoy");
        return ExitCode::from(2);
    };
    let destino = argv.iter().position(|a| a == "--target").and_then(|i| Destino::de_nombre(argv.get(i + 1)?)).unwrap_or(Destino::nativo());
    let mut c = Command::new(&programa);
    c.args(["--root", "/", "--allow", "Run", "--", "--en"]).arg(&en).args(argv);
    if let Some(rt) = construir::biblioteca(destino) {
        c.env("PACTO_RT", rt);
    }
    match c.status() {
        Ok(s) => ExitCode::from(s.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(3)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("falta {}: lo construye 'cargo tareas propio' en compilador/ (o di dónde está con PACTO_ORDEN)", programa.display());
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("no puedo lanzar {}: {e}", programa.display());
            ExitCode::from(2)
        }
    }
}
