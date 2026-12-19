//! Los métodos de texto, como en el intérprete.

use crate::{cad, pacto_libera, pacto_reserva, trampa, Lista, Texto};

/// `str.isspace` de Python: los espacios de Unicode y también los separadores de 0x1c a 0x1f.
pub fn es_espacio(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `int(texto.strip())` de Python (copia de `parse_int` del intérprete): None si no es un número; Err con el número
/// exacto si no cabe en i128.
pub fn parse_int(s: &str) -> Option<Result<i128, String>> {
    let t = s.trim_matches(es_espacio);
    let (neg, cuerpo) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if cuerpo.is_empty() || cuerpo.starts_with('_') || cuerpo.ends_with('_') || cuerpo.contains("__") {
        return None;
    }
    if !cuerpo.chars().all(|c| c.is_ascii_digit() || c == '_') {
        return None;
    }
    let cifras: String = cuerpo.chars().filter(|c| *c != '_').collect();
    match cifras.parse::<i128>() {
        Ok(v) => Some(Ok(if neg { -v } else { v })),
        Err(_) => {
            let sin_ceros = cifras.trim_start_matches('0');
            Some(Err(format!("{}{}", if neg { "-" } else { "" }, sin_ceros)))
        }
    }
}

unsafe fn st<'a>(t: *const Texto) -> &'a str {
    unsafe { (*t).como_str() }
}

/// # Safety
/// `out` es escribible y `p` apunta a `n` bytes UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_lit(out: *mut Texto, p: *const u8, n: usize) {
    let b = if n == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(p, n) } };
    unsafe { out.write(Texto::de(b)) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_copia(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::de((*t).bytes())) };
}

/// # Safety
/// `t` es un texto propio que no se vuelve a usar.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_libera(t: *const Texto) {
    unsafe { pacto_libera((*t).ptr) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_concat(out: *mut Texto, a: *const Texto, b: *const Texto) {
    let (a, b) = unsafe { ((*a).bytes(), (*b).bytes()) };
    let n = a.len() + b.len();
    let r = if n == 0 {
        Texto::VACIO
    } else {
        let p = pacto_reserva(n);
        unsafe {
            std::ptr::copy_nonoverlapping(a.as_ptr(), p, a.len());
            std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(a.len()), b.len());
        }
        Texto { ptr: p, len: n, cap: n }
    };
    unsafe { out.write(r) };
}

/// Añade bytes al final de un texto propio (para escribir valores compuestos).
///
/// # Safety
/// `t` es un texto propio; `p` apunta a `n` bytes UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_empuja(t: *mut Texto, p: *const u8, n: usize) {
    if n == 0 {
        return;
    }
    let t = unsafe { &mut *t };
    if t.len + n > t.cap {
        let cap = (t.len + n).max(t.cap * 2).max(16);
        let q = pacto_reserva(cap);
        unsafe {
            if t.len > 0 {
                std::ptr::copy_nonoverlapping(t.ptr, q, t.len);
            }
            pacto_libera(t.ptr);
        }
        t.ptr = q;
        t.cap = cap;
    }
    unsafe { std::ptr::copy_nonoverlapping(p, t.ptr.add(t.len), n) };
    t.len += n;
}

/// # Safety
/// `t` es un texto propio y `s` un texto válido distinto.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_empuja_t(t: *mut Texto, s: *const Texto) {
    let s = unsafe { *s };
    unsafe { pacto_texto_empuja(t, s.ptr, s.len) };
}

/// Añade un entero escrito en decimal.
///
/// # Safety
/// `t` es un texto propio.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_empuja_entero(t: *mut Texto, v: i64, sin_signo: i32) {
    let s = if sin_signo != 0 { (v as u64).to_string() } else { v.to_string() };
    unsafe { pacto_texto_empuja(t, s.as_ptr(), s.len()) };
}

/// # Safety
/// `t` válido.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_len_chars(t: *const Texto) -> u64 {
    unsafe { st(t) }.chars().count() as u64
}

/// -1, 0 o 1 por orden de puntos de código (el de los bytes en UTF-8), como `<` de Python.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_cmp(a: *const Texto, b: *const Texto) -> i32 {
    match unsafe { (*a).bytes().cmp((*b).bytes()) } {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_contains(t: *const Texto, s: *const Texto) -> i32 {
    unsafe { st(t).contains(st(s)) as i32 }
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_starts_with(t: *const Texto, s: *const Texto) -> i32 {
    unsafe { st(t).starts_with(st(s)) as i32 }
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_trim(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::de(st(t).trim_matches(es_espacio).as_bytes())) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_upper(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::de(st(t).to_uppercase().as_bytes())) };
}

/// `split(sep)`: un separador vacío es R0099, como en el intérprete.
///
/// # Safety
/// Punteros válidos; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_split(out: *mut Lista, t: *const Texto, sep: *const Texto, linea: u32, col: u32, f: *const u8, fl: usize) {
    let sep = unsafe { st(sep) };
    if sep.is_empty() {
        trampa::trampa("R0099", "separador vacío", linea, col, unsafe { cad(f, fl) });
    }
    let v = unsafe { st(t) }.split(sep).map(|s| Texto::de(s.as_bytes())).collect();
    unsafe { out.write(Lista::de_textos(v)) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_lines(out: *mut Lista, t: *const Texto) {
    let v = pacto_sintaxis::py::splitlines(unsafe { st(t) }).iter().map(|s| Texto::de(s.as_bytes())).collect();
    unsafe { out.write(Lista::de_textos(v)) };
}

/// `parse_int`: 1 y el valor en `out` si es un número de I64, 0 si no es un número; si no cabe, R0003.
///
/// # Safety
/// Punteros válidos; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_parse_int(t: *const Texto, out: *mut i64, linea: u32, col: u32, f: *const u8, fl: usize) -> i32 {
    match parse_int(unsafe { st(t) }) {
        None => 0,
        Some(Ok(v)) if i64::try_from(v).is_ok() => {
            unsafe { out.write(v as i64) };
            1
        }
        Some(Ok(v)) => trampa::desborde_texto(&v.to_string(), "I64", linea, col, unsafe { cad(f, fl) }),
        Some(Err(g)) => trampa::desborde_texto(&g, "I64", linea, col, unsafe { cad(f, fl) }),
    }
}
