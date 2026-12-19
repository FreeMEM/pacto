//! Trampas (fallos en ejecución, código 3) y la salida estándar con búfer.

use crate::{cad, Texto};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

static SALIDA: Mutex<Vec<u8>> = Mutex::new(Vec::new());
/// (nombre del archivo, líneas del fuente): para escribir el diagnóstico con su línea, como `pacto run`.
pub(crate) static FUENTE: OnceLock<(String, Vec<String>)> = OnceLock::new();

/// Escribe en la salida estándar (con búfer; se vacía al pasar de 64 KiB).
pub fn escribe(b: &[u8]) {
    let mut s = SALIDA.lock().unwrap_or_else(|e| e.into_inner());
    s.extend_from_slice(b);
    if s.len() >= 1 << 16 {
        let _ = std::io::stdout().write_all(&s);
        s.clear();
    }
}

pub fn vacia() {
    let mut s = SALIDA.lock().unwrap_or_else(|e| e.into_inner());
    let mut o = std::io::stdout();
    let _ = o.write_all(&s);
    let _ = o.flush();
    s.clear();
}

/// Vacía la salida, escribe la cuenta de reservas si se pidió y sale.
pub fn salir(codigo: i32) -> ! {
    vacia();
    if std::env::var_os("PACTO_RT_CONTAR").is_some_and(|v| v == "1") {
        eprintln!("reservas vivas: {}", crate::reservas_vivas());
    }
    std::process::exit(codigo)
}

/// El diagnóstico como `salida::texto` de `pacto run`, y sale con 3.
pub fn trampa(codigo: &str, mensaje: &str, linea: u32, col: u32, f: &str) -> ! {
    vacia();
    let (archivo, lineas) = FUENTE.get().map(|(a, l)| (a.as_str(), l.as_slice())).unwrap_or(("", &[]));
    let en = if f.is_empty() { String::new() } else { format!(" (en {f})") };
    let mut s = format!("fallo en ejecución[{codigo}] {mensaje}\n  --> {archivo}:{linea}:{col}{en}\n");
    let l = linea as usize;
    if 0 < l && l <= lineas.len() {
        s += &format!("   | {}\n   | {}^\n", lineas[l - 1], " ".repeat((col as usize).saturating_sub(1)));
    }
    eprint!("{s}");
    salir(3)
}

pub fn rango(tipo: &str) -> (i128, i128) {
    let bits: u32 = tipo[1..].parse().unwrap_or(64);
    if tipo.starts_with('I') {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    }
}

/// `desbordamiento: {v} se sale del rango de {T} ({lo}..{hi})`, R0003.
pub fn desborde_texto(v: &str, tipo: &str, linea: u32, col: u32, f: &str) -> ! {
    let (lo, hi) = rango(tipo);
    trampa("R0003", &format!("desbordamiento: {v} se sale del rango de {tipo} ({lo}..{hi})"), linea, col, f)
}

pub(crate) fn sin_memoria() -> ! {
    vacia();
    eprintln!("fallo en ejecución: no queda memoria");
    std::process::exit(3)
}

/// Una trampa con su código y mensaje.
///
/// # Safety
/// Cadenas fijas válidas y `msg` un texto válido.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa(c: *const u8, cl: usize, msg: *const Texto, linea: u32, col: u32, f: *const u8, fl: usize) -> ! {
    unsafe { trampa(cad(c, cl), (*msg).como_str(), linea, col, cad(f, fl)) }
}

/// Una trampa con un mensaje fijo del compilador.
///
/// # Safety
/// Cadenas fijas válidas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_fija(c: *const u8, cl: usize, m: *const u8, ml: usize, linea: u32, col: u32, f: *const u8, fl: usize) -> ! {
    unsafe { trampa(cad(c, cl), cad(m, ml), linea, col, cad(f, fl)) }
}

/// Desbordamiento: el valor exacto (en i128, partido en dos mitades) se sale del tipo `bits`/`con_signo`.
///
/// # Safety
/// Cadena fija válida.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_desborde(bajo: u64, alto: u64, bits: u32, con_signo: i32, linea: u32, col: u32, f: *const u8, fl: usize) -> ! {
    let v = (((alto as u128) << 64) | bajo as u128) as i128;
    let tipo = format!("{}{bits}", if con_signo != 0 { "I" } else { "U" });
    desborde_texto(&v.to_string(), &tipo, linea, col, unsafe { cad(f, fl) })
}

/// R0009: demasiadas llamadas anidadas.
///
/// # Safety
/// Cadenas fijas válidas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_recursion(g: *const u8, gl: usize, n: u64, linea: u32, col: u32, f: *const u8, fl: usize) -> ! {
    let g = unsafe { cad(g, gl) };
    let m = format!("'{g}' va por {n} llamadas anidadas, el máximo; mira el caso que corta la recursión");
    trampa("R0009", &m, linea, col, unsafe { cad(f, fl) })
}

/// `main` devolvió `Err`: lo dice en la salida de errores y sale con 1.
///
/// # Safety
/// `msg` es un texto válido.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_error_main(msg: *const Texto) -> ! {
    vacia();
    eprintln!("main terminó con error: {}", unsafe { (*msg).como_str() });
    salir(1)
}

#[unsafe(no_mangle)]
pub extern "C" fn pacto_salir(codigo: i32) -> ! {
    salir(codigo)
}
