//! Tareas del repositorio de Pacto, que antes eran scripts de Python. Desde `compilador/`:
//!
//! ```text
//! cargo tareas probar    # todas las pruebas: cargo test y el patio en Chrome
//! cargo tareas patio     # patio/index.html y patio/pacto.wasm (el compilador en el navegador)
//! cargo tareas fmt       # target/release/pacto y, a su lado, pacto-fmt (propio/fmt.pacto)
//! cargo tareas propio    # lo mismo, y pacto-orden (propio/orden.pacto): check y build con PACTO_PROPIO=1
//! cargo tareas estudio   # estudio/datos.json y estudio/index.html
//! ```

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod estudio;
mod patio;
mod probar;

/// La raíz del repositorio (`compilador/tareas/../..`).
pub fn base() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("raíz del repositorio")
}

pub fn leer(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("no puedo leer {}: {e}", p.display()))
}

/// `cargo` con estos argumentos en `compilador/`; falla si cargo falla.
pub fn cargo(args: &[&str]) -> Result<(), String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let ok = Command::new(cargo).args(args).current_dir(base().join("compilador")).status()
        .map_err(|e| format!("no puedo lanzar cargo: {e}"))?
        .success();
    if ok { Ok(()) } else { Err(format!("cargo {} falló", args.join(" "))) }
}

/// node 20 o más: `PACTO_NODE`, el de `PATH` o el más nuevo de `~/.nvm`.
pub fn node() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PACTO_NODE") {
        return Some(PathBuf::from(p));
    }
    if Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return Some(PathBuf::from("node"));
    }
    let nvm = Path::new(&std::env::var("HOME").ok()?).join(".nvm/versions/node");
    let mut vs: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(nvm).ok()?.flatten()
        .map(|e| (e.file_name().to_string_lossy().trim_start_matches('v').split('.').filter_map(|n| n.parse().ok()).collect(), e.path().join("bin/node")))
        .filter(|(_, p)| p.is_file()).collect();
    vs.sort();
    vs.pop().map(|(_, p)| p)
}

/// Construye `pacto` y, con él, estos programas de `propio/` a su lado: `pacto-fmt` es lo que lanza `pacto fmt`.
fn propio(cuales: &[&str]) -> Result<(), String> {
    cargo(&["build", "--release", "-q"])?;
    let hechos = base().join("compilador/target/release");
    for x in cuales {
        let ok = Command::new(hechos.join("pacto")).args(["build", &format!("propio/{x}.pacto"), "-o"]).arg(hechos.join(format!("pacto-{x}")))
            .env_remove("PACTO_PROPIO").current_dir(base()).status().map_err(|e| format!("no puedo lanzar pacto: {e}"))?.success();
        if !ok {
            return Err(format!("no se pudo construir propio/{x}.pacto"));
        }
    }
    Ok(())
}

const USO: &str = "Uso: cargo tareas probar | patio | fmt | propio | estudio";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("probar") => probar::probar(),
        Some("patio") => patio::construir(),
        Some("fmt") => propio(&["fmt"]),
        Some("propio") => propio(&["fmt", "orden"]),
        Some("estudio") => estudio::construir(),
        _ => {
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
