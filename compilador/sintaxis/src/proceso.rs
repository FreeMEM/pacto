//! Lanzar otro programa, para la llave `Key[Run]`: lo mismo interpretado (`ejecutar`) que compilado (`rt`).

use std::path::Path;
use std::process::{Command, Stdio};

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
/// `carpeta`. No lee nada del teclado.
pub fn lanza(programa: &str, args: &[String], carpeta: &Path) -> Fin {
    let cual = if programa.contains('/') { carpeta.join(programa) } else { programa.into() };
    let r = Command::new(cual).args(args).current_dir(carpeta).stdin(Stdio::null()).output();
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

#[cfg(unix)]
fn codigo(s: &std::process::ExitStatus) -> u8 {
    use std::os::unix::process::ExitStatusExt;
    s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)) as u8
}

#[cfg(not(unix))]
fn codigo(s: &std::process::ExitStatus) -> u8 {
    s.code().unwrap_or(1) as u8
}
