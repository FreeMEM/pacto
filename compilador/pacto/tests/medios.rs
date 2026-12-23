//! Los reproductores de `medios/` y las bibliotecas de `bibliotecas/` pasan el comprobador sin un solo aviso. Compilarlos
//! pide SDL3, FFmpeg y demás, así que aquí no se hace.

use std::path::{Path, PathBuf};
use std::process::Command;

fn ficheros(d: &Path, sale: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            ficheros(&p, sale);
        } else if p.extension().is_some_and(|e| e == "pacto") {
            sale.push(p);
        }
    }
}

#[test]
fn medios_y_bibliotecas_pasan_el_comprobador() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let mut todos = Vec::new();
    ficheros(&raiz.join("medios"), &mut todos);
    ficheros(&raiz.join("bibliotecas"), &mut todos);
    assert!(todos.len() > 30, "faltan ficheros: hay {}", todos.len());
    todos.sort();
    let mut mal = String::new();
    for f in todos {
        let r = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("check").arg(f.strip_prefix(&raiz).unwrap()).current_dir(&raiz).output().unwrap();
        let sale = String::from_utf8_lossy(&r.stdout).to_string() + &String::from_utf8_lossy(&r.stderr);
        if !r.status.success() || sale.contains("aviso[") {
            mal += &format!("{}:\n{sale}\n", f.display());
        }
    }
    assert!(mal.is_empty(), "{mal}");
}
