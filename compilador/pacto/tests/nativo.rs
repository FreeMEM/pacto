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

#[test]
fn enteros_en_cada_anchura() {
    let bin = compilar("compilador/oro/nativo/enteros.pacto");
    let o = ejecutar(&bin, &[], b"", &[]);
    let (out, err, codigo) = esperado(&repo().join("compilador/oro/nativo/enteros.esperado"));
    assert_eq!(String::from_utf8_lossy(&o.stdout), out);
    assert_eq!(String::from_utf8_lossy(&o.stderr), err);
    assert_eq!(o.status.code(), Some(codigo));
}

/// Compara un programa compilado con el oro `run` del intérprete (stdout, stderr y código).
fn como_el_oro(programa: &str) -> Option<String> {
    let caso = repo().join("compilador/oro/casos").join(programa.replace('/', "__")).join("run");
    let bin = compilar(programa);
    let args: Vec<String> = std::fs::read_to_string(caso.join("args")).unwrap().lines().map(String::from).collect();
    // Los argumentos del oro son los de `pacto run`: el ejecutable toma solo --root y --deny.
    let mut nativos = Vec::new();
    let mut i = 2;
    while i < args.len() {
        if args[i] == "--root" || args[i] == "--deny" {
            nativos.push(args[i].as_str());
            nativos.push(args[i + 1].as_str());
        }
        i += if args[i].starts_with("--") { 2 } else { 1 };
    }
    let entrada = std::fs::read(caso.join("entrada")).unwrap_or_default();
    let o = ejecutar(&bin, &nativos, &entrada, &[]);
    let mut dif = Vec::new();
    for (que, real, oro) in [
        ("stdout", String::from_utf8_lossy(&o.stdout).into_owned(), std::fs::read_to_string(caso.join("stdout")).unwrap()),
        ("stderr", String::from_utf8_lossy(&o.stderr).into_owned(), std::fs::read_to_string(caso.join("stderr")).unwrap()),
        ("código", o.status.code().unwrap_or(-1).to_string(), std::fs::read_to_string(caso.join("codigo")).unwrap().trim().to_string()),
    ] {
        if real != oro {
            dif.push(format!("  {que}: se esperaba {oro:?}\n  {}llega {real:?}", " ".repeat(que.len())));
        }
    }
    (!dif.is_empty()).then(|| format!("{programa}\n{}", dif.join("\n")))
}

#[test]
fn fallos_en_ejecucion_como_el_interprete() {
    let fallos: Vec<String> = ["f09_requires_en_ejecucion", "f10_refinado_en_ejecucion", "f11_ensures_en_ejecucion", "f13_desbordamiento", "f15_recursion_sin_fin"]
        .iter().filter_map(|f| como_el_oro(&format!("fallos/{f}.pacto"))).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// Una trampa de enteros por programa. El código compilado comprueba cada operación en su tipo; el intérprete 0.1
/// solo en las fronteras (aquí `let y = x - 1` no tiene ninguna, así que sigue): es la diferencia documentada de
/// F2, y solo la división por cero se compara también con el intérprete.
#[test]
fn trampas_de_enteros() {
    let casos = [
        ("let x: I8 = -128;\n    let y = x - 1;", "desbordamiento: -129 se sale del rango de I8 (-128..127)"),
        ("let x: U8 = 255;\n    let y = x + 1;", "desbordamiento: 256 se sale del rango de U8 (0..255)"),
        ("let x: I64 = -9223372036854775808;\n    let y = x / -1;", "desbordamiento: 9223372036854775808 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: I64 = 7;\n    let z: I64 = 0;\n    let y = x / z;", "división por cero"),
        ("let x: U16 = 7;\n    let z: U16 = 0;\n    let y = x % z;", "división por cero"),
        ("let x: I32 = -2147483648;\n    let y = -x;", "desbordamiento: 2147483648 se sale del rango de I32 (-2147483648..2147483647)"),
    ];
    let dir = scratch();
    let mut mal = Vec::new();
    for (k, (cuerpo, msg)) in casos.iter().enumerate() {
        let f = dir.join(format!("trampa{k}.pacto"));
        std::fs::write(&f, format!("module t\nfn main() {{\n    {cuerpo}\n}}\n")).unwrap();
        let bin = compilar(f.to_str().unwrap());
        let o = ejecutar(&bin, &[], b"", &[]);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        let primera = err.lines().next().unwrap_or("").to_string();
        let codigo = if msg.starts_with("división") { "R0005" } else { "R0003" };
        let quiero = format!("fallo en ejecución[{codigo}] {msg}");
        if primera != quiero || o.status.code() != Some(3) {
            mal.push(format!("{cuerpo}\n  se esperaba {quiero:?}\n  llega {primera:?} (código {:?})", o.status.code()));
        }
        let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("run").arg(&f).output().unwrap();
        let ip = String::from_utf8_lossy(&interprete.stderr).lines().next().unwrap_or("").to_string();
        if codigo == "R0005" && ip != quiero {
            mal.push(format!("{cuerpo}\n  el intérprete dice {ip:?}"));
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}
