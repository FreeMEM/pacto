//! Las órdenes de `pacto` escritas en Pacto: con `PACTO_PROPIO=1` las hace `propio/orden.pacto`, compilado al lado de
//! este binario como `pacto-orden` (`cargo tareas propio`). `PACTO_ORDEN` dice otro sitio.

use crate::{construir, fmt};
use pacto_llvm::Destino;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, ExitCode};

/// ¿Se ha pedido el compilador escrito en Pacto?
pub fn pedido() -> bool {
    std::env::var_os("PACTO_PROPIO").is_some_and(|v| v == "1")
}

/// `pacto run`: lo compila la orden escrita en Pacto y se lanza lo compilado. Lo lanza este binario porque una llave
/// `Key[Run]` no puede darle a otro programa el teclado ni la pantalla.
pub fn ejecuta(argv: &[String]) -> ExitCode {
    let como = match crate::lanzamiento(argv) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if como.como_json {
        eprintln!("con PACTO_PROPIO=1 'run' compila el programa, y así no da --json");
        return ExitCode::from(2);
    }
    let compila = |bin: &Path| match codigo(&["build".into(), argv[1].clone(), "-o".into(), bin.display().to_string()]) {
        0 => Ok(()),
        c => Err(c),
    };
    ExitCode::from(construir::compilar_y_ejecutar(compila, &como))
}

pub fn lanza(argv: &[String]) -> ExitCode {
    ExitCode::from(codigo(argv))
}

/// Lanza la orden escrita en Pacto con las llaves de toda la máquina, como las tiene este binario. Le dice en qué carpeta
/// está y dónde está `libpacto_rt.a` (o el apoyo en C de los PowerPC), que ella no puede saber. Da el código con el que acaba.
fn codigo(argv: &[String]) -> u8 {
    let (Some(programa), Ok(en)) = (fmt::al_lado("pacto-orden", "PACTO_ORDEN"), std::env::current_dir()) else {
        eprintln!("no sé dónde está pacto-orden, o en qué carpeta estoy");
        return 2;
    };
    let destino = argv.iter().position(|a| a == "--target").and_then(|i| Destino::de_nombre(argv.get(i + 1)?)).unwrap_or(Destino::nativo());
    let mut c = Command::new(&programa);
    c.args(["--root", "/", "--allow", "Run", "--allow", "Listen"]);
    // Detrás, las puertas que se han pedido: `Listen` sola no deja entrar a otras máquinas.
    for k in argv.windows(2).filter(|k| k[0] == "--allow" && k[1].starts_with("Listen=")) {
        c.args(k);
    }
    c.args(["--", "--en"]).arg(&en).args(argv);
    // El apoyo de los PowerPC va dentro de este binario: se le deja en un fichero, que se borra al acabar.
    let apoyo = std::env::temp_dir().join(format!("pacto-apoyo-{}.c", std::process::id()));
    if destino.es_ppc() {
        if let Err(e) = std::fs::write(&apoyo, construir::APOYO_PPC) {
            eprintln!("no puedo escribir {}: {e}", apoyo.display());
            return 1;
        }
        c.env("PACTO_RT", &apoyo);
    } else if let Some(rt) = construir::biblioteca(destino) {
        c.env("PACTO_RT", rt);
    }
    let r = c.status();
    if destino.es_ppc() {
        let _ = std::fs::remove_file(&apoyo);
    }
    match r {
        Ok(s) => s.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(3),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("falta {}: lo construye 'cargo tareas propio' en compilador/ (o di dónde está con PACTO_ORDEN)", programa.display());
            2
        }
        Err(e) => {
            eprintln!("no puedo lanzar {}: {e}", programa.display());
            2
        }
    }
}
