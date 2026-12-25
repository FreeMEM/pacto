//! Lanzar otro programa, para la llave `Key[Run]`: lo mismo interpretado (`ejecutar`) que compilado (`rt`).

use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};

/// Cómo acabó un programa lanzado.
pub enum Fin {
    /// Con código 0, y esto escribió en su salida.
    Bien(String),
    NoEsta,
    /// Con otro código (128 más la señal, si lo mató una): lo que escribió en la salida y en la de errores.
    Mal(u8, String, String),
    /// No se pudo lanzar, o lo que escribió no es texto.
    NoVale(String),
}

/// Lanza `programa` en `carpeta` y espera a que acabe. Sin `/` en el nombre se busca en `PATH`; con ella, es una ruta desde
/// `carpeta`. Por su entrada le llega `entrada`, o nada: no lee del teclado.
pub fn lanza(programa: &str, args: &[String], entrada: Option<&str>, carpeta: &Path) -> Fin {
    let cual = if programa.contains('/') { carpeta.join(programa) } else { programa.into() };
    let mut c = Command::new(cual);
    c.args(args).current_dir(carpeta).stdin(if entrada.is_some() { Stdio::piped() } else { Stdio::null() });
    let r = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().and_then(|h| espera(h, entrada));
    let o = match r {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Fin::NoEsta,
        Err(e) => {
            let s = e.to_string();
            return Fin::NoVale(s.rfind(" (os error").map_or(s.clone(), |i| s[..i].to_string()));
        }
    };
    if o.status.success() {
        return String::from_utf8(o.stdout).map_or_else(|_| Fin::NoVale("lo que ha escrito no es UTF-8".into()), Fin::Bien);
    }
    let texto = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    Fin::Mal(codigo(&o.status), texto(&o.stdout), texto(&o.stderr))
}

/// Le da lo suyo por la entrada mientras se lee lo que escribe: si no, los dos podrían quedarse esperando.
fn espera(mut h: Child, entrada: Option<&str>) -> std::io::Result<Output> {
    let suya = h.stdin.take();
    std::thread::scope(|s| {
        if let (Some(mut e), Some(t)) = (suya, entrada) {
            s.spawn(move || {
                calla_sigpipe();
                // Si acaba sin leerlo todo, no pasa nada: lo que cuenta es cómo acaba.
                let _ = e.write_all(t.as_bytes());
            });
        }
        h.wait_with_output()
    })
}

/// En lo compilado, escribir a un programa que ya no lee mataría a quien escribe. Solo en este hilo, que acaba enseguida.
#[cfg(unix)]
fn calla_sigpipe() {
    unsafe {
        let mut s: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut s);
        libc::sigaddset(&mut s, libc::SIGPIPE);
        libc::pthread_sigmask(libc::SIG_BLOCK, &s, std::ptr::null_mut());
    }
}

#[cfg(not(unix))]
fn calla_sigpipe() {}

#[cfg(unix)]
fn codigo(s: &std::process::ExitStatus) -> u8 {
    use std::os::unix::process::ExitStatusExt;
    s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)) as u8
}

#[cfg(not(unix))]
fn codigo(s: &std::process::ExitStatus) -> u8 {
    s.code().unwrap_or(1) as u8
}
