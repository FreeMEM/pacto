//! `pacto build`: comprueba, tipa, baja a la MIR, escribe LLVM IR y lo compila con `clang -O2` enlazando
//! `libpacto_rt.a`. El ejecutable acepta `--root` y `--deny` como `pacto run`.

use crate::{frente, salida};
use pacto_llvm::Destino;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Dónde está `libpacto_rt.a` para este destino: `PACTO_RT`, o el primero de `candidatos` que exista, o None.
fn biblioteca(destino: Destino) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PACTO_RT") {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    candidatos(exe.parent()?, destino).into_iter().find(|p| p.is_file())
}

/// Dónde buscar `libpacto_rt.a` desde la carpeta `dir` del binario `pacto`, en orden. Para el nativo, junto al binario
/// y en la carpeta `release` hermana (lo que deja `cargo build --release -p pacto-rt`, también para el `pacto` de
/// depuración); para cualquier destino, en `target/<triple>/release`.
fn candidatos(dir: &Path, destino: Destino) -> Vec<PathBuf> {
    let triple = destino.de_cargo();
    let mut cand = Vec::new();
    if destino == Destino::nativo() {
        cand.push(dir.join("libpacto_rt.a"));
        cand.push(dir.join("../release/libpacto_rt.a"));
    }
    cand.push(dir.join("..").join(triple).join("release/libpacto_rt.a"));
    cand.push(dir.join("../../target").join(triple).join("release/libpacto_rt.a"));
    cand
}

/// El nombre de la carpeta de la libc cruzada en Debian y Ubuntu (`/usr/<esto>`).
pub fn sysroot_gnu(destino: Destino) -> &'static str {
    match destino {
        Destino::Aarch64 => "aarch64-linux-gnu",
        Destino::X86_64 => "x86_64-linux-gnu",
        Destino::Wasm32 => "wasm32-wasip1",
    }
}

/// La libc de WASI: `PACTO_WASI_SYSROOT` (un sysroot de wasi-sdk o de wasi-libc), la del sistema si está, o la
/// que trae el destino `wasm32-wasip1` de Rust (`rustup target add wasm32-wasip1`). Devuelve la carpeta donde están
/// `crt1-command.o` y `libc.a`.
fn libc_wasi() -> Option<PathBuf> {
    let en = |raiz: PathBuf| [raiz.join("lib/wasm32-wasip1"), raiz.join("lib/wasm32-wasi"), raiz.clone()]
        .into_iter().find(|d| d.join("crt1-command.o").is_file() && d.join("libc.a").is_file());
    if let Some(p) = std::env::var_os("PACTO_WASI_SYSROOT") {
        return en(PathBuf::from(p));
    }
    if let Some(d) = en(PathBuf::from("/usr/share/wasi-sysroot")) {
        return Some(d);
    }
    let o = Command::new("rustc").args(["--print", "target-libdir", "--target", "wasm32-wasip1"]).output().ok()?;
    en(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()).join("self-contained"))
}

pub fn build(argv: &[String]) -> ExitCode {
    let Some(path) = argv.get(1) else {
        eprintln!("{}", crate::USO);
        return ExitCode::from(2);
    };
    let (mut salida_a, mut destino, mut emitir) = (None, Destino::nativo(), false);
    let mut i = 2;
    while i < argv.len() {
        match argv[i].as_str() {
            "-o" => {
                salida_a = argv.get(i + 1).cloned();
                i += 2;
            }
            "--target" => {
                let n = argv.get(i + 1).cloned().unwrap_or_default();
                let Some(d) = Destino::de_nombre(&n) else {
                    eprintln!("destino desconocido '{n}': usa x86_64, aarch64 o wasm32-wasip1");
                    return ExitCode::from(2);
                };
                destino = d;
                i += 2;
            }
            "--emit-llvm" => {
                emitir = true;
                i += 1;
            }
            otro => {
                eprintln!("opción desconocida '{otro}'\n{}", crate::USO);
                return ExitCode::from(2);
            }
        }
    }
    let fuente = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("no puedo leer {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let f = frente(path, fuente);
    if !f.errores.is_empty() {
        salida::informe(&f.ficheros, &f.errores, &f.avisos, false, None);
        return ExitCode::from(1);
    }
    // Los avisos, como los escribe `pacto run` antes de ejecutar: aquí, al compilar.
    if !f.avisos.is_empty() {
        salida::informe(&f.ficheros, &[], &f.avisos, false, None);
    }
    let prog = f.prog.as_ref().expect("sin errores hay programa");
    let tipado = match pacto_comprobar::tipado::tipar(prog) {
        Ok(t) => t,
        Err(errores) => {
            salida::informe(&f.ficheros, &errores, &[], false, None);
            return ExitCode::from(1);
        }
    };
    let mut mir = pacto_mir::bajar(&tipado);
    // Las comprobaciones que nunca fallan, fuera (el intérprete las sigue haciendo todas).
    pacto_mir::demostrar(&mut mir);
    let otros: Vec<(String, String)> = f.ficheros[1..].iter().map(|x| (x.ruta.clone(), x.fuente.clone())).collect();
    let ll = pacto_llvm::generar(&mir, &f.fuente, path, &otros, destino);
    let base = Path::new(path).with_extension("");
    if emitir {
        let destino_ll = salida_a.map(PathBuf::from).unwrap_or_else(|| base.with_extension("ll"));
        if let Err(e) = std::fs::write(&destino_ll, ll) {
            eprintln!("no puedo escribir {}: {e}", destino_ll.display());
            return ExitCode::from(1);
        }
        return ExitCode::from(0);
    }
    let salida_a = salida_a.map(PathBuf::from).unwrap_or(base);
    if Command::new("clang").arg("--version").output().is_err() {
        eprintln!("pacto build necesita clang (con soporte para {}): instálalo y vuelve a probar", destino.triple());
        return ExitCode::from(2);
    }
    let Some(rt) = biblioteca(destino) else {
        let t = if destino == Destino::nativo() { String::new() } else { format!(" --target {}", destino.de_cargo()) };
        eprintln!("no encuentro libpacto_rt.a para {}: constrúyela con 'cargo build --release -p pacto-rt{t}' (o indica su ruta en PACTO_RT)", destino.triple());
        return ExitCode::from(2);
    };
    let tmp = std::env::temp_dir().join(format!("pacto-build-{}-{}.ll", std::process::id(), salida_a.file_name().and_then(|s| s.to_str()).unwrap_or("prog")));
    if let Err(e) = std::fs::write(&tmp, &ll) {
        eprintln!("no puedo escribir {}: {e}", tmp.display());
        return ExitCode::from(1);
    }
    let mut cmd = Command::new("clang");
    cmd.arg("-O2").arg(format!("--target={}", destino.triple())).arg("-Wno-override-module").arg(&tmp).arg(&rt).arg("-o").arg(&salida_a);
    if destino == Destino::Wasm32 {
        // WASI: la libc va a mano (clang no sabe dónde está la de Rust) y sin las bibliotecas de clang: las
        // funciones de ayuda que pida LLVM (aritmética de 128 bits) las trae libpacto_rt.a. La pila, 8 MB. Sin la
        // información de depuración de la biblioteca estándar de Rust: 77 KB en vez de 2 MB.
        let Some(libc) = libc_wasi() else {
            eprintln!("para compilar para wasm32-wasip1 falta la libc de WASI: 'rustup target add wasm32-wasip1', el paquete wasi-libc o PACTO_WASI_SYSROOT");
            let _ = std::fs::remove_file(&tmp);
            return ExitCode::from(2);
        };
        cmd.args(["-nostdlib", "-Wl,-z,stack-size=8388608", "-Wl,--strip-debug"]).arg(libc.join("crt1-command.o")).arg(libc.join("libc.a"));
    } else if destino != Destino::nativo() {
        // Compilación cruzada: la libc del destino y lld, que enlaza para cualquier arquitectura. Con los paquetes
        // de Debian/Ubuntu, clang encuentra solo la libc (/usr/<triple>) y el GCC cruzado (/usr/lib/gcc-cross);
        // con --sysroot dejaría de ver el segundo (crtbeginS.o, libgcc). PACTO_SYSROOT es para otra libc.
        let propio = std::env::var("PACTO_SYSROOT").ok();
        let sysroot = propio.clone().unwrap_or_else(|| format!("/usr/{}", sysroot_gnu(destino)));
        if !Path::new(&sysroot).is_dir() {
            let paquete = match destino {
                Destino::Aarch64 => "gcc-aarch64-linux-gnu libc6-dev-arm64-cross",
                Destino::X86_64 => "gcc-x86-64-linux-gnu libc6-dev-amd64-cross",
                Destino::Wasm32 => unreachable!(),
            };
            eprintln!("para compilar para {} falta su libc en {sysroot}: instala {paquete} (o indica otra en PACTO_SYSROOT)", destino.triple());
            let _ = std::fs::remove_file(&tmp);
            return ExitCode::from(2);
        }
        if propio.is_some() {
            cmd.arg(format!("--sysroot={sysroot}"));
        }
        cmd.arg("-fuse-ld=lld");
    }
    if let Ok(extra) = std::env::var("PACTO_CLANG") {
        cmd.args(extra.split_whitespace());
    }
    if destino != Destino::Wasm32 {
        cmd.args(["-lm", "-ldl", "-lpthread"]);
    }
    let r = cmd.output();
    let _ = std::fs::remove_file(&tmp);
    match r {
        Ok(o) if o.status.success() => ExitCode::from(0),
        Ok(o) => {
            eprintln!("clang no pudo compilar {path}:\n{}", String::from_utf8_lossy(&o.stderr));
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("no puedo lanzar clang: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn otro(d: Destino) -> Destino {
        if d == Destino::Aarch64 { Destino::X86_64 } else { Destino::Aarch64 }
    }

    #[test]
    fn desde_debug_busca_en_release_para_el_nativo() {
        // `cargo build --release -p pacto-rt` deja la biblioteca en target/release/: el pacto de depuración
        // (target/debug/pacto) tiene que mirar ahí, justo después de junto a sí mismo.
        let dir = Path::new("/x/target/debug");
        let nativo = candidatos(dir, Destino::nativo());
        let release = dir.join("../release/libpacto_rt.a");
        assert_eq!(nativo[0], dir.join("libpacto_rt.a"));
        assert_eq!(nativo[1], release, "{nativo:?}");
        // Para otra arquitectura no vale la del nativo.
        let cruzado = candidatos(dir, otro(Destino::nativo()));
        assert!(!cruzado.contains(&release), "{cruzado:?}");
        assert!(!cruzado.contains(&dir.join("libpacto_rt.a")), "{cruzado:?}");
    }
}
