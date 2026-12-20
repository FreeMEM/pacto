//! Lo que solo entiende el compilador de Rust (decimales de F3.2, vistas y regiones de F3.3, arrays de F3.4): cada
//! programa de `compilador/oro/flotante/`, `compilador/oro/vistas/` y `compilador/oro/arrays/` da lo que dice su
//! `.esperado`, en el
//! intérprete y compilado.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Los programas de `oro/flotante`, `oro/vistas` y `oro/arrays`, como rutas relativas al repositorio.
fn programas() -> Vec<String> {
    let mut v: Vec<String> = ["flotante", "vistas", "arrays"].iter()
        .flat_map(|d| std::fs::read_dir(repo().join("compilador/oro").join(d)).unwrap())
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "pacto"))
        .map(|p| p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string())
        .collect();
    v.sort();
    assert!(v.len() >= 4, "faltan programas en oro/flotante u oro/vistas");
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

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (como en `nativo.rs`).
fn biblioteca() -> &'static Path {
    static RT: OnceLock<PathBuf> = OnceLock::new();
    RT.get_or_init(|| {
        let compilador = repo().join("compilador");
        let destino = compilador.join("target/rt-pruebas");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
            .current_dir(&compilador).output().unwrap();
        assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
        destino.join("release/libpacto_rt.a")
    })
}

/// `pacto build` de un programa (con `extra` delante de `-o`), en la carpeta temporal de las pruebas.
fn construir(programa: &str, extra: &[&str], ext: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("flotante");
    std::fs::create_dir_all(&d).unwrap();
    let salida = d.join(programa.replace('/', "__").replace(".pacto", ext));
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(programa).args(extra).arg("-o").arg(&salida)
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "pacto build {programa} falló:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    salida
}

#[test]
fn compilado_da_lo_esperado() {
    let fallos: Vec<String> = programas().iter().filter_map(|p| {
        let bin = construir(p, &[], "");
        let o = Command::new(&bin).current_dir(repo()).output().unwrap();
        compara(p, &o)
    }).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n\n"));
}

/// IEEE 754 estricto: ninguna operación con decimales lleva banderas de `fast-math`.
#[test]
fn sin_fast_math() {
    let ll = std::fs::read_to_string(construir("compilador/oro/flotante/basico.pacto", &["--emit-llvm"], ".ll")).unwrap();
    assert!(ll.contains("fadd double") || ll.contains("fmul double"), "no hay operaciones con double");
    for l in ll.lines() {
        for b in [" fast ", "nnan", "ninf", "nsz", "arcp", "contract", "afn", "reassoc"] {
            assert!(!(l.contains(b) && (l.contains(" fadd") || l.contains(" fsub") || l.contains(" fmul") || l.contains(" fdiv") || l.contains("fcmp") || l.contains("call"))), "{b} en: {l}");
        }
    }
}
