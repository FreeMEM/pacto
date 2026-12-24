//! Lo que se escribe detrás del programa llega a `main` igual con `pacto run` que compilado, y `--root` y `--deny`
//! siguen siendo del sistema solo si van delante.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const PROGRAMA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../oro/opciones/saluda.pacto");

fn pacto(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pacto")).args(args).env("PACTO_RT", biblioteca()).output().unwrap()
}

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (como en `nativo.rs`).
fn biblioteca() -> &'static Path {
    static RT: OnceLock<PathBuf> = OnceLock::new();
    RT.get_or_init(|| {
        let compilador = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let destino = compilador.join("target/rt-pruebas");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
            .current_dir(&compilador).output().unwrap();
        assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
        destino.join("release/libpacto_rt.a")
    })
}

/// Un programa sin `args`, para ver que lo que sobra es un error.
const SIN: &str = "module sin level 1\nfn main(c: Key[Console]) effects { console.print } { c.print(1); }\n";

#[test]
fn lo_mismo_interpretado_que_compilado() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (con, sin, sin_pacto) = (d.join("opciones-con"), d.join("opciones-sin"), d.join("sin.pacto"));
    std::fs::write(&sin_pacto, SIN).unwrap();
    let sin_pacto = sin_pacto.to_str().unwrap();
    for (p, b) in [(PROGRAMA, &con), (sin_pacto, &sin)] {
        let o = pacto(&["build", p, "-o", b.to_str().unwrap()]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let casos: [(&str, &Path, &[&str], &str, i32); 7] = [
        (PROGRAMA, &con, &[], "0\n", 0),
        (PROGRAMA, &con, &["a", "b c", "ñandú", ""], "4\na\nb c\nñandú\n\n", 0),
        (PROGRAMA, &con, &["--root", ".", "-x", "--deny", "Console"], "3\n-x\n--deny\nConsole\n", 0),
        (PROGRAMA, &con, &["--", "--root"], "1\n--root\n", 0),
        (PROGRAMA, &con, &["--deny", "Console", "a"], "", 3),
        (sin_pacto, &sin, &["--root", "."], "1\n", 0),
        (sin_pacto, &sin, &["a", "--deny", "Console"], "", 2),
    ];
    for (p, b, args, out, codigo) in casos {
        for o in [pacto(&[&["run", p], args].concat()), Command::new(b).args(args).output().unwrap()] {
            assert_eq!((String::from_utf8_lossy(&o.stdout).as_ref(), o.status.code()), (out, Some(codigo)), "{args:?} {}", String::from_utf8_lossy(&o.stderr));
        }
    }
}

#[test]
fn una_sola_lista() {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join("dos_listas.pacto");
    for firma in ["a: List[Text], b: List[Text]", "a: List[U64]", "a: ref List[Text]", "a: Text"] {
        std::fs::write(&p, format!("module dos_listas level 1\nfn main({firma}) {{ }}\n")).unwrap();
        let o = pacto(&["check", p.to_str().unwrap()]);
        assert!(String::from_utf8_lossy(&o.stderr).contains("E0801") && !o.status.success(), "{firma}");
    }
}
