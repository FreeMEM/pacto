//! `pacto build`: los programas compilados dan lo mismo que el intérprete y no pierden memoria.
//!
//! Necesitan `clang`: si no está, fallan diciéndolo (no se saltan en silencio). `libpacto_rt.a` se construye una vez
//! en su propia carpeta de destino, para no esperar al cerrojo del `cargo test` que las lanza.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("pacto-nativo-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (una vez por proceso de pruebas).
fn biblioteca() -> &'static Path {
    static RT: OnceLock<PathBuf> = OnceLock::new();
    RT.get_or_init(|| {
        assert!(Command::new("clang").arg("--version").output().is_ok(), "las pruebas de pacto build necesitan clang y no está");
        let compilador = repo().join("compilador");
        let destino = compilador.join("target/rt-pruebas");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
            .current_dir(&compilador).output().unwrap();
        assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
        destino.join("release/libpacto_rt.a")
    })
}

/// Compila `programa` (ruta relativa al repositorio) y devuelve el ejecutable.
pub fn compilar(programa: &str) -> PathBuf {
    let nombre = programa.replace('/', "__");
    let salida = scratch().join(nombre.trim_end_matches(".pacto"));
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", programa, "-o"]).arg(&salida)
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "pacto build {programa} falló:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    salida
}

/// Ejecuta un binario desde la raíz del repositorio con estos argumentos, entrada y variables.
pub fn ejecutar(bin: &Path, args: &[&str], entrada: &[u8], vars: &[(&str, &str)]) -> Output {
    use std::io::Write;
    let mut c = Command::new(bin);
    c.args(args).current_dir(repo()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in vars {
        c.env(k, v);
    }
    let mut h = c.spawn().unwrap();
    h.stdin.take().unwrap().write_all(entrada).unwrap();
    h.wait_with_output().unwrap()
}

#[test]
fn hola_compilado() {
    let bin = compilar("ejemplos/hola.pacto");
    let o = ejecutar(&bin, &[], b"", &[]);
    let oro = repo().join("compilador/oro/casos/ejemplos__hola.pacto/run");
    assert_eq!(String::from_utf8_lossy(&o.stdout), std::fs::read_to_string(oro.join("stdout")).unwrap());
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn propiedad_sin_fugas() {
    let programa = "compilador/oro/nativo/propiedad.pacto";
    let bin = compilar(programa);
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa]).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&interprete.stdout), "la salida compilada no es la del intérprete");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\n");
    assert_eq!(o.status.code(), Some(0));
    if Command::new("valgrind").arg("--version").output().is_ok() {
        let v = Command::new("valgrind").args(["--error-exitcode=9", "--leak-check=full", "-q"]).arg(&bin).current_dir(repo()).output().unwrap();
        assert_eq!(v.status.code(), Some(0), "valgrind: {}", String::from_utf8_lossy(&v.stderr));
    }
}
