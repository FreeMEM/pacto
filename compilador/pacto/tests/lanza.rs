//! `Key[Run]`: lanzar programas da lo mismo con `pacto run` que compilado, no deja memoria sin soltar y no se concede sin
//! `--allow Run`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn biblioteca() -> PathBuf {
    let compilador = repo().join("compilador");
    let destino = compilador.join("target/rt-pruebas");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
        .current_dir(&compilador).output().unwrap();
    assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
    destino.join("release/libpacto_rt.a")
}

fn dice(o: &Output) -> String {
    format!("--- stdout\n{}--- stderr\n{}--- código\n{}\n", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr), o.status.code().unwrap())
}

#[test]
fn lo_mismo_interpretado_que_compilado() {
    let rt = biblioteca();
    let pacto = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_pacto")).args(args).env("PACTO_RT", &rt).current_dir(repo()).output().unwrap();
    for n in ["lanza", "amplia", "bien"] {
        let p = format!("compilador/oro/lanza/{n}.pacto");
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("lanza-{n}"));
        let o = pacto(&["build", &p, "-o", bin.to_str().unwrap()]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let compilado = |args: &[&str]| Command::new(&bin).args(args).current_dir(repo()).env("PACTO_RT_CONTAR", "0").output().unwrap();
        let esperado = std::fs::read_to_string(repo().join(p.replace(".pacto", ".esperado"))).unwrap();
        assert_eq!(dice(&pacto(&["run", &p, "--allow", "Run"])), esperado, "{n}");
        assert_eq!(dice(&compilado(&["--allow", "Run"])), esperado, "{n}, compilado");
        for args in [&[][..], &["--allow", "Run", "--deny", "Run"], &["--allow", "Console"]] {
            for o in [pacto(&[&["run", &p], args].concat()), compilado(args)] {
                let e = String::from_utf8_lossy(&o.stderr);
                assert!(o.stdout.is_empty() && o.status.code() == Some(3) && e.contains("R0007") && e.contains("--allow Run"), "{n} {args:?}: {e}");
            }
        }
        if n == "bien" {
            let o = Command::new(&bin).args(["--allow", "Run"]).current_dir(repo()).env("PACTO_RT_CONTAR", "1").output().unwrap();
            assert!(String::from_utf8_lossy(&o.stderr).contains("reservas vivas: 0\n"), "{}", String::from_utf8_lossy(&o.stderr));
        }
    }
    let o = pacto(&["run", "compilador/oro/lanza-mal/reglas.pacto"]);
    assert_eq!(dice(&o), std::fs::read_to_string(repo().join("compilador/oro/lanza-mal/reglas.esperado")).unwrap());
}

/// Trabaja en la carpeta de `--root`, y una ruta con `/` sale de ahí.
#[test]
fn en_la_carpeta_de_root() {
    use std::os::unix::fs::PermissionsExt;
    let rt = biblioteca();
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lanza-raiz");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("dice.sh"), "#!/bin/sh\necho \"$1\"; ls dice.sh\n").unwrap();
    std::fs::set_permissions(d.join("dice.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(d.join("no.txt"), "nada").unwrap();
    let p = d.join("p.pacto");
    std::fs::write(&p, "module p\nfn main(c: Key[Console], r: Key[Run]) effects { alloc, console.print, process.run } {\n    \
        c.print(r.run(\"./dice.sh\", [\"uno\"]));\n    c.print(r.run(\"./no.txt\", []));\n}\n").unwrap();
    let (p, raiz, bin) = (p.to_str().unwrap(), d.to_str().unwrap(), d.join("p"));
    let pacto = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_pacto")).args(args).env("PACTO_RT", &rt).output().unwrap();
    assert!(pacto(&["build", p, "-o", bin.to_str().unwrap()]).status.success());
    let args = ["--root", raiz, "--allow", "Run"];
    for o in [pacto(&[&["run", p], &args[..]].concat()), Command::new(&bin).args(args).output().unwrap()] {
        let s = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(s.starts_with("Ok(\"uno\ndice.sh\n\")\nErr(RunError.Invalid(\"") && o.status.success(), "{s}");
    }
}
