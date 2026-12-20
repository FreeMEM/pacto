//! Reservas, con la cuenta de las vivas (`PACTO_RT_CONTAR=1` la escribe al salir; debe ser 0).

use crate::Lista;
use std::sync::atomic::{AtomicIsize, Ordering};

/// El programa compilado tiene un solo hilo: la cuenta se lee y se escribe sin operaciones atómicas de
/// lectura-modificación-escritura (que en x86-64 son `lock xadd`, caras en cada reserva).
/// Exportada con su nombre: el código compilado libera en línea (sin llamar a `pacto_libera`) y la descuenta
/// él mismo.
#[unsafe(no_mangle)]
pub static pacto_vivas: AtomicIsize = AtomicIsize::new(0);
use pacto_vivas as VIVAS;

/// Cuántas reservas se han hecho en total (F3.4: un programa sin `alloc` acaba con 0).
static HECHAS: AtomicIsize = AtomicIsize::new(0);

pub fn reservas_hechas() -> isize {
    HECHAS.load(Ordering::Relaxed)
}

fn suma_vivas(d: isize) {
    VIVAS.store(VIVAS.load(Ordering::Relaxed) + d, Ordering::Relaxed);
}

pub fn reservas_vivas() -> isize {
    VIVAS.load(Ordering::Relaxed)
}

/// Reserva `n` bytes (nulo si `n` es 0). Sin memoria, para con un mensaje y el código 3.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_reserva(n: usize) -> *mut u8 {
    if n == 0 {
        return std::ptr::null_mut();
    }
    let p = unsafe { libc::malloc(n) } as *mut u8;
    if p.is_null() {
        crate::trampa::sin_memoria();
    }
    suma_vivas(1);
    HECHAS.store(HECHAS.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
    p
}

/// Libera lo que dio `pacto_reserva` (nulo no hace nada).
///
/// # Safety
/// `p` es nulo o salió de `pacto_reserva`/`pacto_lista_crece` y no se ha liberado.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_libera(p: *mut u8) {
    if !p.is_null() {
        suma_vivas(-1);
        unsafe { libc::free(p as *mut libc::c_void) };
    }
}

/// Hace sitio para al menos un elemento más de `tam` bytes (dobla la capacidad, mínimo 4).
///
/// # Safety
/// `l` apunta a una lista válida.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_lista_crece(l: *mut Lista, tam: usize) {
    let l = unsafe { &mut *l };
    let cap = (l.cap * 2).max(4);
    let n = cap.checked_mul(tam).unwrap_or_else(|| crate::trampa::sin_memoria());
    if l.ptr.is_null() {
        l.ptr = pacto_reserva(n.max(1));
    } else {
        let p = unsafe { libc::realloc(l.ptr as *mut libc::c_void, n.max(1)) } as *mut u8;
        if p.is_null() {
            crate::trampa::sin_memoria();
        }
        l.ptr = p;
    }
    l.cap = cap;
}
