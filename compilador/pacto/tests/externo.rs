//! Código de C (F7.1): sin fugas ni dobles cierres con AddressSanitizer, SQLite y lo que no se puede ejecutar. Los
//! programas de `oro/externo` y `oro/externo-mal` los compara `solo_rust.rs` con su `.esperado`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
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

fn pacto(args: &[&str], vars: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pacto"));
    c.args(args).env("PACTO_RT", biblioteca()).current_dir(repo());
    for (k, v) in vars {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn salida(o: &Output) -> (String, String) {
    (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// Una carpeta nueva y vacía para esta prueba.
fn carpeta(nombre: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("externo-{nombre}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// AddressSanitizer (con el buscador de fugas) no dice nada: cada recurso se cierra una vez y nada se lee de más.
#[test]
fn sin_fugas_ni_dobles_cierres() {
    for p in ["tipos", "recursos"] {
        let programa = format!("compilador/oro/externo/{p}.pacto");
        let bien = pacto(&["run", &programa], &[]);
        let o = pacto(&["run", &programa], &[("PACTO_CLANG", "-fsanitize=address -g")]);
        assert_eq!(o.status.code(), Some(0), "{p}: {:?}", salida(&o));
        assert_eq!(salida(&o), salida(&bien), "{p}");
    }
}

#[test]
fn no_hay_c_en_wasm_ni_en_la_traza() {
    let p = "compilador/oro/externo/tipos.pacto";
    let sal = carpeta("wasm").join("tipos.wasm");
    let o = pacto(&["build", p, "--target", "wasm32-wasip1", "-o", sal.to_str().unwrap()], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(salida(&o).1.starts_with("error[E1306]"), "{:?}", salida(&o));
    assert_eq!(pacto(&["traza", p], &[]).status.code(), Some(2));
    assert_eq!(pacto(&["traza", p, "--sin-ejecutar"], &[]).status.code(), Some(0));
}

/// `--limite` para también lo compilado.
#[test]
fn run_con_limite() {
    let d = carpeta("limite");
    std::fs::write(d.join("pacto.toml"), "[biblioteca.x]\nnivel = \"c\"\ntrozos = [\"x.c\"]\nmotivo = \"prueba\"\n").unwrap();
    std::fs::write(d.join("x.c"), "int uno(void) { return 1; }\n").unwrap();
    let p = d.join("x.pacto");
    std::fs::write(&p, "module x level 1\nextern \"C\" lib \"x\" { fn uno() -> I32; }\nfn main() -> () effects { extern } {\n    let mut n: I32 = 0;\n    while true { n = unsafe \"da uno\" { uno() }; }\n}\n").unwrap();
    let o = pacto(&["run", p.to_str().unwrap(), "--limite", "0.3"], &[]);
    assert_eq!(o.status.code(), Some(3), "{:?}", salida(&o));
    assert!(salida(&o).1.contains("R0010"), "{:?}", salida(&o));
}
