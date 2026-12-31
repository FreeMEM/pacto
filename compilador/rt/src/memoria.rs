//! Reservas, con la cuenta de las vivas (`PACTO_RT_CONTAR=1` la escribe al salir; debe ser 0).

use crate::Lista;
use std::sync::atomic::{AtomicI64, Ordering};

/// El programa compilado tiene un solo hilo: la cuenta se lee y se escribe sin operaciones atómicas de
/// lectura-modificación-escritura (que en x86-64 son `lock xadd`, caras en cada reserva).
/// Exportada con su nombre: el código compilado libera en línea (sin llamar a `pacto_libera`) y la descuenta
/// él mismo.
#[unsafe(no_mangle)]
pub static pacto_vivas: AtomicI64 = AtomicI64::new(0);
use pacto_vivas as VIVAS;

/// Cuántas reservas se han hecho en total (F3.4: un programa sin `alloc` acaba con 0).
static HECHAS: AtomicI64 = AtomicI64::new(0);

pub fn reservas_hechas() -> i64 {
    HECHAS.load(Ordering::Relaxed)
}

#[cfg(not(target_family = "wasm"))]
thread_local! {
    /// Lo que ha reservado (vivas, hechas) este hilo dentro de un `par for`: se suma al acabar cada trozo, para que
    /// los hilos no se peleen por la misma cuenta en cada reserva.
    static CUENTAS: std::cell::Cell<(i64, i64)> = const { std::cell::Cell::new((0, 0)) };
}

/// Suma a las cuentas del programa las de este hilo.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn vuelca_cuentas() {
    let (v, h) = CUENTAS.replace((0, 0));
    if v != 0 || h != 0 {
        VIVAS.fetch_add(v, Ordering::Relaxed);
        HECHAS.fetch_add(h, Ordering::Relaxed);
    }
}

fn suma_vivas(d: i64) {
    #[cfg(not(target_family = "wasm"))]
    if crate::par::dentro() {
        let (v, h) = CUENTAS.get();
        return CUENTAS.set((v + d, h));
    }
    VIVAS.store(VIVAS.load(Ordering::Relaxed) + d, Ordering::Relaxed);
}

pub fn reservas_vivas() -> i64 {
    VIVAS.load(Ordering::Relaxed)
}

/// Reserva `n` bytes (nulo si `n` es 0). Sin memoria, para con un mensaje y el código 3.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_reserva(n: u64) -> *mut u8 {
    if n == 0 {
        return std::ptr::null_mut();
    }
    // Con punteros de 32 bits, lo que no cabe en ellos no se recorta.
    let p = usize::try_from(n).map_or(std::ptr::null_mut(), |n| unsafe { libc::malloc(n) }) as *mut u8;
    if p.is_null() {
        crate::trampa::sin_memoria();
    }
    suma_vivas(1);
    #[cfg(not(target_family = "wasm"))]
    if crate::par::dentro() {
        let (v, h) = CUENTAS.get();
        CUENTAS.set((v, h + 1));
        return p;
    }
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
pub unsafe extern "C" fn pacto_lista_crece(l: *mut Lista, tam: u64) {
    let l = unsafe { &mut *l };
    let cap = (l.cap * 2).max(4);
    let n = cap.checked_mul(tam).unwrap_or_else(|| crate::trampa::sin_memoria());
    if l.ptr.is_null() {
        l.ptr = pacto_reserva(n.max(1));
    } else {
        let p = unsafe { libc::realloc(l.ptr as *mut libc::c_void, n.max(1) as usize) } as *mut u8;
        if p.is_null() {
            crate::trampa::sin_memoria();
        }
        l.ptr = p;
    }
    l.cap = cap;
}

/// Los bytes de `n` elementos de `tam`.
fn bytes(n: u64, tam: u64) -> usize {
    n.checked_mul(tam).unwrap_or_else(|| crate::trampa::sin_memoria()) as usize
}

/// `a + b` entre listas de cosas que se copian sin reservar: una nueva, con los elementos de las dos.
///
/// # Safety
/// `a` y `b` son listas válidas de elementos de `tam` bytes; `out` es escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_lista_junta(out: *mut Lista, a: *const Lista, b: *const Lista, tam: u64) {
    let mut l = Lista::VACIA;
    unsafe {
        let n = (*a).len + (*b).len;
        if n > 0 {
            l.ptr = pacto_reserva(bytes(n, tam).max(1) as u64);
            l.cap = n;
        }
        pacto_lista_anade(&mut l, a, tam);
        pacto_lista_anade(&mut l, b, tam);
        out.write(l);
    }
}

/// `l[a..b]`: una lista nueva con una copia de los `n` elementos que hay desde `p`.
///
/// # Safety
/// `p` apunta a `n` elementos de `tam` bytes que se copian sin reservar, o `n` es 0; `out` es escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_lista_trozo(out: *mut Lista, p: *const u8, n: u64, tam: u64) {
    let mut l = Lista::VACIA;
    if n > 0 {
        l = Lista { ptr: pacto_reserva(bytes(n, tam).max(1) as u64), len: n, cap: n };
        unsafe { std::ptr::copy_nonoverlapping(p, l.ptr, bytes(n, tam)) };
    }
    unsafe { out.write(l) };
}

/// `l += otra`: añade sus elementos al final, sin rehacer `l` si caben y, si no, con el doble de sitio.
///
/// # Safety
/// `l` y `otra` son listas válidas de elementos de `tam` bytes que se copian sin reservar; pueden ser la misma.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_lista_anade(l: *mut Lista, otra: *const Lista, tam: u64) {
    let (p, n) = unsafe { ((*otra).ptr, (*otra).len) };
    if n == 0 {
        return;
    }
    let l = unsafe { &mut *l };
    let hay = l.len + n;
    let en = bytes(l.len, tam);
    if hay > l.cap {
        let cap = hay.max(l.cap * 2).max(4);
        let q = pacto_reserva(bytes(cap, tam).max(1) as u64);
        unsafe {
            if l.len > 0 {
                std::ptr::copy_nonoverlapping(l.ptr, q, en);
            }
            // Antes de soltar lo de antes: `otra` puede ser la misma lista.
            std::ptr::copy_nonoverlapping(p, q.add(en), bytes(n, tam));
            pacto_libera(l.ptr);
        }
        l.ptr = q;
        l.cap = cap;
    } else {
        unsafe { std::ptr::copy_nonoverlapping(p, l.ptr.add(en), bytes(n, tam)) };
    }
    l.len = hay;
}
