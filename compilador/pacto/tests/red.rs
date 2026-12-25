//! `Key[Listen]`: un programa que atiende por la red hace lo mismo con `pacto run` que compilado, aguanta a muchos a la
//! vez y a quien no lee, no deja memoria sin soltar y no se concede sin `--allow Listen`.

#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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

fn pacto(args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pacto"));
    c.args(args).env("PACTO_RT", biblioteca()).current_dir(repo());
    c
}

/// Compila `oro/red/N.pacto`, con esas opciones para `clang`.
fn compila(n: &str, como: &str, clang: &str) -> PathBuf {
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("red-{n}{como}"));
    let o = pacto(&["build", &format!("compilador/oro/red/{n}.pacto"), "-o", bin.to_str().unwrap()]).env("PACTO_CLANG", clang).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    bin
}

fn compilado(bin: &Path) -> Command {
    let mut c = Command::new(bin);
    c.current_dir(repo());
    c
}

/// Una puerta que nadie usa ahora mismo.
fn libre() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn lanza(c: &mut Command, p: u16) -> Child {
    c.args(["--allow", &format!("Listen={p}"), &p.to_string()]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}

fn conecta(p: u16) -> TcpStream {
    let fin = Instant::now() + Duration::from_secs(20);
    loop {
        match TcpStream::connect(("127.0.0.1", p)) {
            Ok(s) => {
                s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
                s.set_write_timeout(Some(Duration::from_secs(20))).unwrap();
                return s;
            }
            Err(e) => assert!(Instant::now() < fin, "no abre la puerta: {e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn lee(s: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut v = vec![0; n];
    s.read_exact(&mut v).unwrap();
    v
}

fn todo(s: &mut TcpStream) -> Vec<u8> {
    let mut v = vec![];
    s.read_to_end(&mut v).unwrap();
    v
}

#[test]
fn lo_mismo_interpretado_que_compilado() {
    let ruta = "compilador/oro/red/eco.pacto";
    let bin = compila("eco", "", "");
    let esperado = std::fs::read_to_string(repo().join("compilador/oro/red/eco.esperado")).unwrap();
    for mut c in [pacto(&["run", ruta]), compilado(&bin)] {
        let p = libre();
        let h = lanza(&mut c, p);
        let mut s = conecta(p);
        s.write_all(b"hola!").unwrap();
        assert_eq!(lee(&mut s, 5), b"hola!");
        s.shutdown(Shutdown::Write).unwrap();
        assert_eq!(todo(&mut s), b"");
        let mut s = conecta(p);
        s.write_all(b"fin").unwrap();
        assert_eq!(todo(&mut s), b"fin", "lo último sale aunque el programa acabe");
        assert_eq!(dice(&h.wait_with_output().unwrap()), esperado);
    }
    for args in [&[][..], &["--allow", "Listen", "--deny", "Listen"], &["--allow", "Run"]] {
        for o in [pacto(&[&["run", ruta], args].concat()).output().unwrap(), compilado(&bin).args(args).output().unwrap()] {
            let e = String::from_utf8_lossy(&o.stderr);
            assert!(o.stdout.is_empty() && o.status.code() == Some(3) && e.contains("R0007") && e.contains("--allow Listen=8080"), "{args:?}: {e}");
        }
    }
    for mal in ["Listen=", "Listen=0", "Listen=hola:80"] {
        for o in [pacto(&["run", ruta, "--allow", mal]).output().unwrap(), compilado(&bin).args(["--allow", mal]).output().unwrap()] {
            assert!(o.stdout.is_empty() && o.status.code() == Some(2) && !o.stderr.is_empty(), "{mal}: {}", dice(&o));
        }
    }
}

#[test]
fn sin_red_de_verdad() {
    for n in ["amplia", "negativo"] {
        let bin = compila(n, "", "");
        let esperado = std::fs::read_to_string(repo().join(format!("compilador/oro/red/{n}.esperado"))).unwrap();
        for o in [pacto(&["run", &format!("compilador/oro/red/{n}.pacto"), "--allow", "Listen"]).output().unwrap(), compilado(&bin).args(["--allow", "Listen"]).output().unwrap()] {
            assert_eq!(dice(&o), esperado, "{n}");
        }
    }
    let o = pacto(&["run", "compilador/oro/red-mal/reglas.pacto"]).output().unwrap();
    assert_eq!(dice(&o), std::fs::read_to_string(repo().join("compilador/oro/red-mal/reglas.esperado")).unwrap());
}

/// Muchas conexiones abiertas a la vez y, si `con_sordo`, alguien en medio que manda sin parar y no lee nunca.
fn muchos(mut c: Command, cuantas: usize, con_sordo: bool) -> (Output, u64) {
    let p = libre();
    let h = lanza(c.env("PACTO_RT_CONTAR", "1"), p);
    let mut todas: Vec<TcpStream> = (0..cuantas).map(|_| conecta(p)).collect();
    let sordo = conecta(p);
    sordo.set_nonblocking(true).unwrap();
    let trozo = vec![7; 1 << 16];
    let fin = Instant::now() + Duration::from_secs(20);
    let mut mandado = 0;
    // Hasta que el programa le cierre: contestarle más de lo que lee no puede llenar la memoria.
    while con_sordo {
        match (&sordo).write(&trozo) {
            Ok(n) => mandado += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(1)),
            Err(_) => break,
        }
        assert!(Instant::now() < fin, "nadie corta al que no lee, y ha mandado {mandado}");
    }
    for vuelta in 0..3 {
        for (i, s) in todas.iter_mut().enumerate() {
            s.write_all(format!("{vuelta}-{i:05}").as_bytes()).unwrap();
        }
        for (i, s) in todas.iter_mut().enumerate() {
            let v: Vec<u8> = format!("{vuelta}-{i:05}").bytes().rev().collect();
            assert_eq!(lee(s, 7), v);
        }
    }
    let gasta = std::fs::read_to_string(format!("/proc/{}/status", h.id())).unwrap();
    let kb = gasta.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap().trim().trim_end_matches(" kB").parse().unwrap();
    todas[0].write_all(b"fin").unwrap();
    assert_eq!(todo(&mut todas[0]), b"nif");
    (h.wait_with_output().unwrap(), kb)
}

#[test]
fn mil_a_la_vez() {
    let bin = compila("muchos", "", "");
    let (o, kb) = muchos(compilado(&bin), 1000, true);
    let (s, e) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert!(s.ends_with("abiertas: 1001\n") && o.status.success() && e.contains("reservas vivas: 0\n"), "{}", dice(&o));
    assert!(kb < 64 << 10, "ha llegado a gastar {kb} KB");
}

/// Las carreras no se miran aquí: la red solo la toca el hilo principal (un efecto dentro de `par for` es E1203), y los
/// hilos de `par for` los mira `par_sin_carreras`.
#[test]
fn sin_fallos_de_memoria() {
    let (o, _) = muchos(compilado(&compila("muchos", "-asan", "-fsanitize=address")), 100, true);
    assert!(String::from_utf8_lossy(&o.stdout).ends_with("abiertas: 101\n") && o.status.success(), "{}", dice(&o));
    let (o, _) = muchos(pacto(&["run", "compilador/oro/red/muchos.pacto"]), 100, false);
    assert!(String::from_utf8_lossy(&o.stdout).ends_with("abiertas: 101\n") && o.status.success(), "interpretado: {}", dice(&o));
}
