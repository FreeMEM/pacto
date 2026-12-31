//! `Key[Listen]`: un programa que atiende por la red hace lo mismo con `pacto run` que compilado, aguanta a muchos a la
//! vez y a quien no lee, no deja memoria sin soltar y no se concede sin `--allow Listen`.

#![cfg(target_os = "linux")]

mod puerta;

use puerta::libre;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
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

/// AddressSanitizer en todo, también en lo que sale de Pacto: LLVM solo mira las funciones que llevan el atributo.
const VIGILADO: &str = "-fsanitize=address -g -mllvm -force-attribute=sanitize_address";

/// Las carreras no se miran aquí: la red solo la toca el hilo principal (un efecto dentro de `par for` es E1203), y los
/// hilos de `par for` los mira `par_sin_carreras`.
#[test]
fn sin_fallos_de_memoria() {
    let (o, _) = muchos(compilado(&compila("muchos", "-asan", VIGILADO)), 100, true);
    assert!(String::from_utf8_lossy(&o.stdout).ends_with("abiertas: 101\n") && o.status.success(), "{}", dice(&o));
    let (o, _) = muchos(pacto(&["run", "compilador/oro/red/muchos.pacto"]), 100, false);
    assert!(String::from_utf8_lossy(&o.stdout).ends_with("abiertas: 101\n") && o.status.success(), "interpretado: {}", dice(&o));
}

/// Una respuesta de HTTP: lo de antes del cuerpo y el cuerpo, que mide lo que dice `Content-Length`.
fn respuesta(s: &mut TcpStream) -> (String, Vec<u8>) {
    let mut cabeza = vec![];
    while !cabeza.ends_with(b"\r\n\r\n") {
        cabeza.extend(lee(s, 1));
    }
    let cabeza = String::from_utf8(cabeza).unwrap();
    let largo = cabeza.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
    let cuerpo = lee(s, largo);
    (cabeza, cuerpo)
}

fn pide(ruta: &str) -> String {
    format!("GET {ruta} HTTP/1.1\r\nHost: aqui\r\n\r\n")
}

/// `bibliotecas/http.pacto` con clientes que hablan bien, mal, despacio y muchos a la vez.
#[test]
fn atiende_http() {
    let bin = compila("web", "", VIGILADO);
    // El intérprete va cientos de veces más despacio: con él, un cuerpo más pequeño.
    for (mut c, bytes) in [(pacto(&["run", "compilador/oro/red/web.pacto"]), 20_000), (compilado(&bin), 900_000)] {
        let p = libre();
        let h = lanza(&mut c, p);
        let mut s = conecta(p);
        s.set_nodelay(true).unwrap();
        for b in pide("/saluda?a=el+mar").bytes() {
            s.write_all(&[b]).unwrap();
        }
        let (cabeza, cuerpo) = respuesta(&mut s);
        assert!(cabeza.starts_with("HTTP/1.1 200 OK\r\n") && !cabeza.contains("Connection: close"), "{cabeza}");
        assert_eq!(cuerpo, b"hola, el mar\n");
        // Varias seguidas por la misma conexión, sin esperar: se contestan en orden.
        s.write_all((0..50).map(|n| pide(&format!("/saluda?a={n}"))).collect::<String>().as_bytes()).unwrap();
        for n in 0..50 {
            assert_eq!(respuesta(&mut s).1, format!("hola, {n}\n").as_bytes());
        }
        // Un cuerpo grande, con el que no cabe otra petición de por medio.
        let gordo: Vec<u8> = (0..bytes as u32).map(|n| (n * 7 % 251) as u8).collect();
        s.write_all(format!("POST /eco HTTP/1.1\r\nHost: aqui\r\nContent-Length: {}\r\n\r\n", gordo.len()).as_bytes()).unwrap();
        s.write_all(&gordo).unwrap();
        assert!(respuesta(&mut s).1 == gordo, "el cuerpo vuelve cambiado");
        // Una rota: se le dice y se cierra, y lo de detrás no se mira.
        s.write_all(format!("GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n{}", pide("/adios")).as_bytes()).unwrap();
        let t = String::from_utf8(todo(&mut s)).unwrap();
        assert!(t.starts_with("HTTP/1.1 400 Bad Request\r\n") && t.contains("Connection: close") && t.matches("HTTP/1.1").count() == 1, "{t}");
        // Una que no acaba de llegar, y otra que se va a medias.
        let mut lenta = conecta(p);
        lenta.write_all(b"GET / HT").unwrap();
        conecta(p).write_all(b"POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 100\r\n\r\nhola").unwrap();
        let mut todas: Vec<TcpStream> = (0..200).map(|_| conecta(p)).collect();
        for (n, s) in todas.iter_mut().enumerate() {
            s.write_all(pide(&format!("/saluda?a={n}")).as_bytes()).unwrap();
        }
        for (n, s) in todas.iter_mut().enumerate() {
            assert_eq!(respuesta(s).1, format!("hola, {n}\n").as_bytes());
        }
        let t = String::from_utf8(todo(&mut lenta)).unwrap();
        assert!(t.starts_with("HTTP/1.1 408 Request Timeout\r\n"), "{t}");
        con_curl(p, &gordo, bytes == 900_000);
        let mut s = conecta(p);
        s.write_all(pide("/adios").as_bytes()).unwrap();
        assert_eq!(respuesta(&mut s).1, "adiós\n".as_bytes());
        assert_eq!(dice(&h.wait_with_output().unwrap()), "--- stdout\n--- stderr\n--- código\n0\n");
    }
}

fn con_curl(p: u16, gordo: &[u8], pasa_del_tope: bool) {
    let sitio = format!("http://127.0.0.1:{p}");
    let curl = |args: &[&str]| Command::new("curl").arg("-s").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let da = |args: &[&str], entra: &[u8]| {
        let mut h = curl(args).unwrap();
        h.stdin.take().unwrap().write_all(entra).unwrap();
        h.wait_with_output().unwrap().stdout
    };
    if curl(&["--version"]).and_then(|h| h.wait_with_output()).is_err() {
        eprintln!("SALTADA: falta curl");
        return;
    }
    let eco = format!("{sitio}/eco");
    for otra in ["X-Nada: 1", "Transfer-Encoding: chunked", "Expect: 100-continue"] {
        assert!(da(&["-H", otra, "--data-binary", "@-", &eco], gordo) == gordo, "{otra}: el cuerpo vuelve cambiado");
    }
    if pasa_del_tope {
        assert_eq!(da(&["-w", "%{http_code}", "-o", "/dev/null", "--data-binary", "@-", &eco], &[gordo, gordo].concat()), b"413");
    }
    assert_eq!(da(&["-I", "-w", "%{size_download}", "-o", "/dev/null", &sitio], b""), b"0");
    assert_eq!(da(&["--path-as-is", &format!("{sitio}/../secreto")], b""), "esa ruta no vale\n".as_bytes());
    // Una cabecera con lo que manda el cliente dentro no puede colar otra.
    assert_eq!(da(&[&format!("{sitio}/malo?a%0d%0aSet-Cookie:%20x")], b""), b"500 Internal Server Error\n");
}

/// `ejemplos/web.pacto`: los ficheros de su carpeta y no los de fuera, y las notas. Dice dónde está antes de que le pidan nada.
#[test]
fn ejemplo_web() {
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ejemplo-web");
    let o = pacto(&["build", "ejemplos/web.pacto", "-o", bin.to_str().unwrap()]).env("PACTO_CLANG", VIGILADO).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for mut c in [pacto(&["run", "ejemplos/web.pacto"]), compilado(&bin)] {
        let p = libre();
        let mut h = c.args(["--allow", &format!("Listen={p}"), "--", &p.to_string(), "ejemplos/web"]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut dice = String::new();
        BufReader::new(h.stdout.as_mut().unwrap()).read_line(&mut dice).unwrap();
        assert_eq!(dice, format!("http://localhost:{p}/\n"));
        let mut s = conecta(p);
        let mut manda = |t: String| {
            s.write_all(t.as_bytes()).unwrap();
            let (cabeza, cuerpo) = respuesta(&mut s);
            (cabeza[9..12].to_string(), String::from_utf8(cuerpo).unwrap())
        };
        assert_eq!(manda(pide("/")), ("200".into(), std::fs::read_to_string(repo().join("ejemplos/web/index.html")).unwrap()));
        assert_eq!(manda(pide("/notas.js")).0, "200");
        for r in ["/nada", "/../web.pacto", "/%2e%2e/web.pacto", "/.git", "//etc/passwd", "/estilo.css/"] {
            assert_eq!(manda(pide(r)).0, "404", "{r}");
        }
        let nota = |t: &str| format!("POST /notas HTTP/1.1\r\nHost: a\r\nContent-Length: {}\r\n\r\n{t}", t.len());
        assert_eq!(manda(pide("/notas")).1, "[]");
        assert_eq!(manda(nota(" pan \"blanco\" y café ")).0, "201");
        assert_eq!(manda(nota("  ")).0, "400");
        assert_eq!(manda(pide("/notas")).1, "[\n \"pan \\\"blanco\\\" y café\"\n]");
        assert_eq!(manda("DELETE /notas HTTP/1.1\r\nHost: a\r\n\r\n".into()).0, "405");
        h.kill().unwrap();
        h.wait().unwrap();
    }
}

/// Cada petición de `oro/http/partes.pacto` da lo mismo partida por cualquier sitio, y 20.000 estropeadas al azar.
#[test]
fn http_partido_por_cualquier_sitio() {
    let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("http-partes");
    let o = pacto(&["build", "compilador/oro/http/partes.pacto", "-o", bin.to_str().unwrap()]).env("PACTO_CLANG", VIGILADO).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let esperado = std::fs::read_to_string(repo().join("compilador/oro/http/partes.esperado")).unwrap();
    let o = compilado(&bin).arg("todo").output().unwrap();
    assert_eq!(dice(&o), esperado.replace("--- stderr", "al azar: 3072 buenas o a medias y 16928 rotas\n--- stderr"));
}
