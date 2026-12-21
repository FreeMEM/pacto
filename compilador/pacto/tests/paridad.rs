//! Paridad con el prototipo de Python: para cada programa de prueba y cada orden, el binario `pacto` debe dar
//! exactamente la misma salida, los mismos errores y el mismo código que el prototipo (`compilador/oro/casos/`). El
//! prototipo y el script que los guardaba se quitaron en F4: los oros quedan fijos.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn raiz_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// La carpeta con enlaces que necesita f14, como la montaba el script que guardó los oros.
fn raiz_f14() -> tempdir::Dir {
    let d = tempdir::Dir::nueva();
    let r = d.ruta();
    fs::create_dir_all(r.join("datos/sub")).unwrap();
    fs::create_dir_all(r.join("fuera")).unwrap();
    fs::write(r.join("fuera/secreto.txt"), "contenido secreto").unwrap();
    fs::write(r.join("datos/sub/nota.txt"), "hola").unwrap();
    std::os::unix::fs::symlink("../fuera", r.join("datos/puerta")).unwrap();
    std::os::unix::fs::symlink("sub", r.join("datos/dentro")).unwrap();
    d
}

mod tempdir {
    use std::path::{Path, PathBuf};

    pub struct Dir(PathBuf);

    impl Dir {
        pub fn nueva() -> Dir {
            // Un contador además de la hora: dos pruebas en paralelo pueden pedirla en el mismo nanosegundo.
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let i = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let p = std::env::temp_dir().join(format!("pacto-paridad-{}-{i}-{n}", std::process::id()));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }

        pub fn ruta(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Compara todas las órdenes guardadas cuyo nombre está en `ordenes` y falla con la lista completa de diferencias.
fn comparar(ordenes: &[&str]) {
    let repo = raiz_repo();
    let f14 = raiz_f14();
    let mut casos: Vec<PathBuf> = Vec::new();
    for prog in fs::read_dir(repo.join("compilador/oro/casos")).unwrap() {
        for o in ordenes {
            let d = prog.as_ref().unwrap().path().join(o);
            if d.is_dir() {
                casos.push(d);
            }
        }
    }
    casos.sort();
    assert!(!casos.is_empty(), "no hay oros para {ordenes:?} en compilador/oro/casos");
    let mut distintos = Vec::new();
    for caso in &casos {
        let args: Vec<String> = fs::read_to_string(caso.join("args")).unwrap().lines()
            .map(|a| a.replace("@RAIZ_F14", f14.ruta().to_str().unwrap())).collect();
        let entrada = fs::read(caso.join("entrada")).unwrap_or_default();
        let mut h = Command::new(env!("CARGO_BIN_EXE_pacto")).args(&args).current_dir(&repo)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        h.stdin.take().unwrap().write_all(&entrada).unwrap();
        let o = h.wait_with_output().unwrap();
        let codigo = o.status.code().unwrap_or(-1).to_string();
        let mut dif = Vec::new();
        for (que, real, oro) in [
            ("stdout", String::from_utf8_lossy(&o.stdout).into_owned(), fs::read_to_string(caso.join("stdout")).unwrap()),
            ("stderr", String::from_utf8_lossy(&o.stderr).into_owned(), fs::read_to_string(caso.join("stderr")).unwrap()),
            ("codigo", codigo, fs::read_to_string(caso.join("codigo")).unwrap().trim().to_string()),
        ] {
            if real != oro {
                dif.push(format!("{que}: {}", primera_diferencia(&oro, &real)));
            }
        }
        if !dif.is_empty() {
            let nombre = caso.strip_prefix(repo.join("compilador/oro/casos")).unwrap().display();
            distintos.push(format!("{nombre}\n    {}", dif.join("\n    ")));
        }
    }
    assert!(distintos.is_empty(), "{} de {} casos distintos:\n{}", distintos.len(), casos.len(), distintos.join("\n"));
}

/// La primera línea que cambia, con lo esperado y lo obtenido.
fn primera_diferencia(oro: &str, real: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (oro.lines().collect(), real.lines().collect());
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied(), b.get(i).copied());
        if x != y {
            return format!("línea {}: se esperaba {:?} y llega {:?}", i + 1, x.unwrap_or("<fin>"), y.unwrap_or("<fin>"));
        }
    }
    "solo cambia el salto de línea final".into()
}

#[test]
fn check() {
    comparar(&["check"]);
}

#[test]
fn check_json() {
    comparar(&["check_json"]);
}

#[test]
fn resumen() {
    comparar(&["resumen"]);
}

#[test]
fn explica() {
    comparar(&["explica"]);
}

#[test]
fn modelo() {
    comparar(&["modelo"]);
}

#[test]
fn traza() {
    comparar(&["traza", "traza_stdin", "traza_deny"]);
}

#[test]
fn run() {
    comparar(&["run", "run_stdin", "run_deny"]);
}

#[test]
fn run_json() {
    comparar(&["run_json", "run_json_deny"]);
}
