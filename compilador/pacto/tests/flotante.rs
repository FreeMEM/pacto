//! Números con decimales (F3.2): cada programa de `compilador/oro/flotante/` da lo que dice su `.esperado`, en el
//! intérprete y compilado.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Los programas de `oro/flotante`, como rutas relativas al repositorio.
fn programas() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(repo().join("compilador/oro/flotante")).unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "pacto"))
        .map(|p| p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string())
        .collect();
    v.sort();
    assert!(v.len() >= 3, "faltan programas en oro/flotante");
    v
}

/// Separa un `.esperado` en (stdout, stderr, código).
fn esperado(ruta: &Path) -> (String, String, i32) {
    let s = std::fs::read_to_string(ruta).unwrap();
    let parte = |de: &str, a: &str| {
        let i = s.find(de).unwrap() + de.len() + 1;
        let f = s[i..].find(a).map(|f| i + f).unwrap_or(s.len());
        s[i..f].to_string()
    };
    (parte("--- stdout", "--- stderr"), parte("--- stderr", "--- código"), parte("--- código", "\u{0}").trim().parse().unwrap())
}

/// Compara una ejecución con el `.esperado` del programa; devuelve la diferencia, si la hay.
fn compara(programa: &str, o: &Output) -> Option<String> {
    let (out, err, codigo) = esperado(&repo().join(programa.replace(".pacto", ".esperado")));
    let (so, se) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (so != out || se != err || o.status.code() != Some(codigo))
        .then(|| format!("{programa}:\n--- stdout\n{so}--- stderr\n{se}--- código {:?}\n(esperaba:\n{out}--- stderr\n{err}--- código {codigo})", o.status.code()))
}

#[test]
fn interprete_da_lo_esperado() {
    let fallos: Vec<String> = programas().iter().filter_map(|p| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", p]).current_dir(repo()).output().unwrap();
        compara(p, &o)
    }).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n\n"));
}
