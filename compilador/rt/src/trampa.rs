//! Trampas (fallos en ejecución, código 3) y la salida estándar con búfer.

use crate::{cad, Texto};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// El búfer de la salida: fijo, para que escribir no reserve memoria (F3.4: un programa sin `alloc` no reserva).
const TAM_SALIDA: usize = 1 << 16;
static SALIDA: Mutex<([u8; TAM_SALIDA], usize)> = Mutex::new(([0; TAM_SALIDA], 0));

/// Escribe todo `b` en el descriptor `fd`, sin búfer de por medio.
fn escribe_ya(fd: i32, mut b: &[u8]) {
    while !b.is_empty() {
        let n = unsafe { libc::write(fd, b.as_ptr() as *const libc::c_void, b.len()) };
        if n <= 0 {
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        b = &b[n as usize..];
    }
}
/// (nombre del archivo, líneas del fuente): para escribir el diagnóstico con su línea, como `pacto run`.
pub(crate) static FUENTE: OnceLock<(String, Vec<String>)> = OnceLock::new();

/// Los demás ficheros de un programa de varios módulos, por número (el 1 es el primero).
static OTROS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

/// Lo compilado cita la línea con el número de fichero en los bits altos (ver `pacto_llvm`).
const BITS_LINEA: u32 = 20;

/// Guarda otro fichero del programa (`n` desde 1), para citarlo en los diagnósticos.
///
/// # Safety
/// `ruta` y `fuente` apuntan a `rl` y `fl` bytes de UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_fichero(n: u32, ruta: *const u8, rl: u64, fuente: *const u8, fl: u64) {
    let mut o = OTROS.lock().unwrap_or_else(|e| e.into_inner());
    let i = n as usize - 1;
    if o.len() <= i {
        o.resize(i + 1, (String::new(), Vec::new()));
    }
    o[i] = (unsafe { cad(ruta, rl) }.to_string(), pacto_sintaxis::py::splitlines(unsafe { cad(fuente, fl) }));
}

/// Si lo que se escribe va a la salida de errores.
static A_ERRORES: AtomicBool = AtomicBool::new(false);

/// `print_error`: lo que se escriba hasta la llamada con 0 va a la salida de errores, detrás de lo ya escrito.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_a_errores(si: i32) {
    if si != 0 {
        vacia();
    }
    A_ERRORES.store(si != 0, Ordering::Relaxed);
}

/// Escribe en la salida estándar (con un búfer de 64 KiB), o en la de errores si toca, sin él.
pub fn escribe(b: &[u8]) {
    if A_ERRORES.load(Ordering::Relaxed) {
        return escribe_ya(2, b);
    }
    let mut s = SALIDA.lock().unwrap_or_else(|e| e.into_inner());
    let (buf, len) = &mut *s;
    if *len + b.len() > TAM_SALIDA {
        escribe_ya(1, &buf[..*len]);
        *len = 0;
    }
    if b.len() > TAM_SALIDA {
        escribe_ya(1, b);
    } else {
        buf[*len..*len + b.len()].copy_from_slice(b);
        *len += b.len();
    }
}

pub fn vacia() {
    let mut s = SALIDA.lock().unwrap_or_else(|e| e.into_inner());
    let (buf, len) = &mut *s;
    escribe_ya(1, &buf[..*len]);
    *len = 0;
}

/// Vacía la salida, escribe la cuenta de reservas si se pidió y sale.
pub fn salir(codigo: i32) -> ! {
    vacia();
    if std::env::var_os("PACTO_RT_CONTAR").is_some_and(|v| v == "1") {
        eprintln!("reservas vivas: {}", crate::reservas_vivas());
        eprintln!("reservas hechas: {}", crate::reservas_hechas());
    }
    std::process::exit(codigo)
}

/// El diagnóstico como `salida::texto` de `pacto run`, y sale con 3.
pub fn trampa(codigo: &str, mensaje: &str, linea: u32, col: u32, f: &str) -> ! {
    crate::par::espera_anteriores();
    vacia();
    let (fichero, linea) = (linea >> BITS_LINEA, linea & ((1 << BITS_LINEA) - 1));
    let otros = OTROS.lock().unwrap_or_else(|e| e.into_inner());
    let (archivo, lineas) = if fichero == 0 {
        FUENTE.get().map(|(a, l)| (a.as_str(), l.as_slice())).unwrap_or(("", &[]))
    } else {
        otros.get(fichero as usize - 1).map(|(a, l)| (a.as_str(), l.as_slice())).unwrap_or(("", &[]))
    };
    let en = if f.is_empty() { String::new() } else { format!(" (en {f})") };
    let mut s = format!("fallo en ejecución[{codigo}] {mensaje}\n  --> {archivo}:{linea}:{col}{en}\n");
    let l = linea as usize;
    if 0 < l && l <= lineas.len() {
        s += &format!("   | {}\n   | {}^\n", lineas[l - 1], " ".repeat((col as usize).saturating_sub(1)));
    }
    eprint!("{s}");
    salir(3)
}

/// R0009 cuando lo dice el sistema: la pila se ha llenado antes de llegar al máximo de llamadas. No se sabe en qué línea, y
/// quien la llenó puede haberse quedado a medias de reservar o de escribir: aquí ni se reserva ni se espera a un búfer.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn pila_llena() -> ! {
    crate::par::espera_anteriores();
    if let Ok(s) = SALIDA.try_lock() {
        escribe_ya(1, &s.0[..s.1]);
    }
    let m = "fallo en ejecución[R0009] la pila está llena: lo que guardan las llamadas anidadas no cabe en ella; mira el caso que \
             corta la recursión, o pasa a una List lo que más ocupa\n  --> ";
    escribe_ya(2, m.as_bytes());
    escribe_ya(2, FUENTE.get().map_or("", |f| f.0.as_str()).as_bytes());
    escribe_ya(2, b"\n");
    unsafe { libc::_exit(3) }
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
pub unsafe extern "C" fn pacto_trampa(c: *const u8, cl: u64, msg: *const Texto, linea: u32, col: u32, f: *const u8, fl: u64) -> ! {
    unsafe { trampa(cad(c, cl), (*msg).como_str(), linea, col, cad(f, fl)) }
}

/// Una trampa con un mensaje fijo del compilador.
///
/// # Safety
/// Cadenas fijas válidas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_fija(c: *const u8, cl: u64, m: *const u8, ml: u64, linea: u32, col: u32, f: *const u8, fl: u64) -> ! {
    unsafe { trampa(cad(c, cl), cad(m, ml), linea, col, cad(f, fl)) }
}

/// Un valor de 128 bits partido en dos mitades, escrito. El producto de dos `U64` ocupa los 128 y no lleva signo. Lo que es
/// negativo cabe en 65 bits si el tipo no lo lleva: su mitad alta es toda unos, y la de un producto nunca llega a serlo.
fn exacto(bajo: u64, alto: u64, con_signo: bool) -> String {
    let v = ((alto as u128) << 64) | bajo as u128;
    if con_signo || alto == u64::MAX { (v as i128).to_string() } else { v.to_string() }
}

/// Desbordamiento: el valor exacto (128 bits, partidos en dos mitades) se sale del tipo `bits`/`con_signo`. `con_signo` lleva un 2
/// si el valor tiene signo aunque el tipo no: sale de un `U64` y de uno que lo lleva.
///
/// # Safety
/// Cadena fija válida.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_desborde(bajo: u64, alto: u64, bits: u32, con_signo: i32, linea: u32, col: u32, f: *const u8, fl: u64) -> ! {
    let tipo = format!("{}{bits}", if con_signo & 1 != 0 { "I" } else { "U" });
    desborde_texto(&exacto(bajo, alto, con_signo != 0), &tipo, linea, col, unsafe { cad(f, fl) })
}

/// R0009: demasiadas llamadas anidadas.
///
/// # Safety
/// Cadenas fijas válidas.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_trampa_recursion(g: *const u8, gl: u64, n: u64, linea: u32, col: u32, f: *const u8, fl: u64) -> ! {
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
    crate::llaves::en_red(|r| r.acaba());
    vacia();
    eprintln!("main terminó con error: {}", unsafe { (*msg).como_str() });
    salir(1)
}

#[unsafe(no_mangle)]
pub extern "C" fn pacto_salir(codigo: i32) -> ! {
    crate::llaves::en_red(|r| r.acaba());
    salir(codigo)
}
