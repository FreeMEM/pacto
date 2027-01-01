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

/// AddressSanitizer en todo, también en lo que sale de Pacto: LLVM solo mira las funciones que llevan el atributo.
const VIGILADO: &str = "-fsanitize=address -g -mllvm -force-attribute=sanitize_address";

/// AddressSanitizer (con el buscador de fugas) no dice nada: cada recurso se cierra una vez y nada se lee de más.
#[test]
fn sin_fugas_ni_dobles_cierres() {
    for p in ["tipos", "recursos", "genericos", "abrir", "bucles", "saca_de_match", "sale_a_medias"] {
        let programa = format!("compilador/oro/externo/{p}.pacto");
        let bien = pacto(&["run", &programa], &[]);
        let o = pacto(&["run", &programa], &[("PACTO_CLANG", VIGILADO)]);
        assert_eq!(o.status.code(), Some(0), "{p}: {:?}", salida(&o));
        assert_eq!(salida(&o), salida(&bien), "{p}");
    }
}

/// Ningún programa de `oro` acaba con memoria sin soltar. El que se para con un error de ejecución no suelta nada: la recupera el
/// sistema. Aparte van los que esperan a la red y los que no compilan.
#[test]
fn nada_queda_sin_soltar() {
    let d = carpeta("fugas");
    let mut programas: Vec<String> = vec![];
    for c in std::fs::read_dir(repo().join("compilador/oro")).unwrap().map(|c| c.unwrap().file_name().into_string().unwrap()) {
        if c.ends_with("-mal") || ["extra", "red", "avisos"].contains(&c.as_str()) {
            continue;
        }
        let Ok(suyos) = std::fs::read_dir(repo().join("compilador/oro").join(&c)) else { continue };
        // En `casos` son carpetas.
        programas.extend(suyos.map(|p| p.unwrap()).filter(|p| p.path().is_file()).map(|p| p.file_name().into_string().unwrap()).filter(|p| p.ends_with(".pacto")).map(|p| format!("{c}/{p}")));
    }
    assert!(programas.len() > 150, "faltan programas: {}", programas.len());
    let por_hacer = std::sync::Mutex::new(programas);
    let mal = std::sync::Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                loop {
                    let Some(p) = por_hacer.lock().unwrap().pop() else { return };
                    let bin = d.join(p.replace('/', "-"));
                    let o = pacto(&["build", &format!("compilador/oro/{p}"), "-o", bin.to_str().unwrap()], &[("PACTO_CLANG", VIGILADO)]);
                    if !o.status.success() {
                        mal.lock().unwrap().push(format!("{p} no se construye: {}", String::from_utf8_lossy(&o.stderr)));
                        continue;
                    }
                    // Cada uno en su carpeta, que alguno escribe ficheros. Y uno pide a propósito más memoria de la que hay.
                    let suya = bin.with_extension("d");
                    std::fs::create_dir_all(&suya).unwrap();
                    let o = Command::new(&bin).env("ASAN_OPTIONS", "allocator_may_return_null=1").current_dir(&suya).stdin(std::process::Stdio::null()).output().unwrap();
                    let dice = String::from_utf8_lossy(&o.stderr).to_string();
                    if dice.contains("Sanitizer") && !dice.contains("fallo en ejecución") {
                        mal.lock().unwrap().push(format!("{p}: {dice}"));
                    }
                    let _ = std::fs::remove_file(&bin);
                }
            });
        }
    });
    let mal = mal.into_inner().unwrap();
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// `ruta_c` da la ruta de un fichero que puede faltar, pero su carpeta tiene que estar: así se pregunta si hay que crearla. Lo mismo
/// tiene que dar `rt/ppc/apoyo.c`; si está `PACTO_GCC_PPC`, con un gcc de PowerPC para Linux, y `qemu-ppc`, se mira.
#[test]
fn ruta_c_pide_que_la_carpeta_exista() {
    let d = carpeta("ruta");
    for f in ["prueba.c", "pacto.toml"] {
        std::fs::copy(repo().join("compilador/oro/externo").join(f), d.join(f)).unwrap();
    }
    std::fs::create_dir(d.join("hay")).unwrap();
    let programa = d.join("ruta.pacto");
    std::fs::write(&programa, r#"module ruta level 1
extern "C" lib "prueba" { fn cajas_abiertas() -> I32; }
fn dice(k: ref Key[FsWrite], ruta: Text) -> Text effects { fs.write, alloc } {
    match unsafe "solo se mira" { k.ruta_c(ruta.copy()) } { Ok(_) => ruta + ": bien", Err(e) => f"{ruta}: {e}" }
}
fn main(out: ref Key[Console], k: ref Key[FsWrite]) effects { console.print, fs.write, alloc } {
    for r in ["falta", "falta/x", "falta/y/x", "ruta.pacto", "ruta.pacto/x", "hay", "hay/x", "hay/..", ""] { out.print(dice(ref k, r.copy())); }
}
"#).unwrap();
    let da = "falta: bien\nfalta/x: IoError.NotFound\nfalta/y/x: IoError.NotFound\nruta.pacto: bien\nruta.pacto/x: IoError.Invalid(\"Not a directory\")\n\
        hay: IoError.Invalid(\"Is a directory\")\nhay/x: bien\nhay/..: IoError.Invalid(\"la ruta no acaba en el nombre de un fichero\")\n\
        : IoError.Invalid(\"la ruta no acaba en el nombre de un fichero\")\n";
    let p = programa.to_str().unwrap();
    let hecho = d.join("hecho");
    for destino in [&[][..], &["--target", "powerpc"]] {
        if !destino.is_empty() && std::env::var_os("PACTO_GCC_PPC").is_none() { continue; }
        let o = pacto(&[&["build", p, "-o", hecho.to_str().unwrap()][..], destino].concat(), &[]);
        assert!(o.status.success(), "{:?}", salida(&o));
        let mut c = if destino.is_empty() { Command::new(&hecho) } else { Command::new("qemu-ppc") };
        if !destino.is_empty() { c.args(["-cpu", "440epb"]).arg(&hecho); }
        let o = c.current_dir(&d).output().unwrap();
        assert_eq!(salida(&o), (da.to_string(), String::new()), "{destino:?}");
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

fn hay_sqlite() -> bool {
    let hay = Command::new("pkg-config").args(["--atleast-version=3.37", "sqlite3"]).status().is_ok_and(|s| s.success());
    if !hay {
        eprintln!("SALTADA: falta SQLite 3.37 o más nuevo con su cabecera (libsqlite3-dev, sqlite)");
    }
    hay
}

/// `ejemplos/gastos_sqlite.pacto` guarda entre una ejecución y otra, y no pierde memoria.
#[test]
fn sqlite_guarda_y_suma() {
    if !hay_sqlite() {
        return;
    }
    let d = carpeta("gastos");
    for total in ["1515", "3030"] {
        let o = pacto(&["run", "ejemplos/gastos_sqlite.pacto", "--root", d.to_str().unwrap()], &[("PACTO_CLANG", VIGILADO)]);
        let (out, err) = salida(&o);
        assert_eq!((o.status.code(), err.as_str()), (Some(0), ""), "{out}");
        assert!(out.ends_with(&format!("Total: {total} céntimos\n")), "{out}");
    }
}

/// Una base de datos no sale de la carpeta de su llave: ni por un enlace, ni con '..', ni con ATTACH o VACUUM INTO.
#[test]
fn sqlite_no_sale_de_la_carpeta() {
    if !hay_sqlite() {
        return;
    }
    let (d, fuera) = (carpeta("encierro"), carpeta("fuera"));
    std::fs::create_dir(d.join("sub")).unwrap();
    std::os::unix::fs::symlink(&fuera, d.join("carpeta_enlace")).unwrap();
    std::os::unix::fs::symlink(fuera.join("a.db"), d.join("enlace.db")).unwrap();
    let o = pacto(&["run", "compilador/oro/sqlite/encierro.pacto", "--root", d.to_str().unwrap()], &[("PACTO_CLANG", VIGILADO)]);
    let (out, err) = salida(&o);
    let quiero = std::fs::read_to_string(repo().join("compilador/oro/sqlite/encierro.salida")).unwrap();
    assert_eq!((out, err.as_str(), o.status.code()), (quiero, "", Some(0)));
    assert_eq!(std::fs::read_dir(&fuera).unwrap().count(), 0, "se ha escrito fuera de la carpeta");
    for n in ["otra.db", "copia.db"] {
        assert!(!repo().join(n).exists(), "{n}");
    }
}

/// `pacto enlazar` escribe un bloque que coincide con la cabecera de la que sale.
#[test]
fn enlazar_escribe_lo_que_compila() {
    let d = carpeta("enlazar");
    std::fs::write(d.join("pacto.toml"), "[biblioteca.x]\nnivel = \"c\"\ncabecera = \"x.h\"\ntrozos = [\"x.c\"]\nmotivo = \"prueba\"\n").unwrap();
    std::fs::write(d.join("x.h"), "#pragma once\n#include <stdint.h>\ntypedef struct S S; typedef uint16_t Id;\n\
        S *abre(const char *match, Id id); double *media(float **v, long n, _Bool); void di(const char *f, ...);\n").unwrap();
    std::fs::write(d.join("x.c"), "#include \"x.h\"\nS *abre(const char *m, Id i) { (void)m; (void)i; return 0; }\n\
        double *media(float **v, long n, _Bool b) { (void)v; (void)n; (void)b; return 0; }\n").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["enlazar", "x", "abre", "media", "di"]).current_dir(&d).output().unwrap();
    let (bloque, err) = salida(&o);
    assert_eq!((o.status.code(), err.as_str()), (Some(0), ""), "{bloque}");
    assert!(bloque.contains("fn abre(a_match: CPtr[U8], id: U16) -> CPtr[()];"), "{bloque}");
    assert!(bloque.contains("'di' necesita un trozo en C"), "{bloque}");
    let p = d.join("x.pacto");
    std::fs::write(&p, format!("module x level 1\n{bloque}\nfn main() -> () {{}}\n")).unwrap();
    let o = pacto(&["run", p.to_str().unwrap()], &[]);
    assert_eq!(o.status.code(), Some(0), "{:?}\n{bloque}", salida(&o));
}
