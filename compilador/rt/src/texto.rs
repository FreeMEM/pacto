//! Los métodos de texto, como en el intérprete.

use crate::{cad, pacto_libera, pacto_reserva, trampa, Lista, Texto};
#[cfg(test)]
use pacto_sintaxis::py;

/// `str.isspace` de Python: los espacios de Unicode y también los separadores de 0x1c a 0x1f.
pub fn es_espacio(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()` de Python: quita `es_espacio` por los dos lados. Mira los bytes ASCII sin decodificar y solo
/// decodifica si en un borde hay un carácter que no es ASCII.
pub fn recorta(s: &str) -> &str {
    let b = s.as_bytes();
    let espacio_ascii = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | 0x1c..=0x1f);
    let mut a = 0;
    while a < b.len() && espacio_ascii(b[a]) {
        a += 1;
    }
    let mut z = b.len();
    while z > a && espacio_ascii(b[z - 1]) {
        z -= 1;
    }
    // Un borde que no es ASCII puede ser un espacio de Unicode (U+00A0, U+3000…): camino lento.
    if (a < z && b[a] >= 0x80) || (z > a && b[z - 1] >= 0x80) {
        return s[a..z].trim_matches(es_espacio);
    }
    &s[a..z]
}

/// `int(texto.strip())` de Python (copia de `parse_int` del intérprete): None si no es un número o si no
/// cabe en i128, que tampoco cabe en ningún tipo.
pub fn parse_int(s: &str) -> Option<i128> {
    let t = recorta(s);
    // Camino rápido: signo opcional y hasta 18 cifras ASCII, sin guiones bajos (cabe en i64 sin comprobar).
    let (neg, c) = match t.as_bytes().first() {
        Some(b'-') => (true, &t.as_bytes()[1..]),
        Some(b'+') => (false, &t.as_bytes()[1..]),
        _ => (false, t.as_bytes()),
    };
    if !c.is_empty() && c.len() <= 18 && c.iter().all(u8::is_ascii_digit) {
        let v = c.iter().fold(0i128, |a, d| a * 10 + (d - b'0') as i128);
        return Some(if neg { -v } else { v });
    }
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
    cifras.parse::<i128>().ok().map(|v| if neg { -v } else { v })
}

/// Un número con decimales o sin ellos: signo, cifras con guiones bajos entre ellas, punto y exponente. None si no lo es o si es
/// tan grande que no cabe: lo que se lee nunca es infinito ni NaN.
pub fn parse_float(s: &str) -> Option<f64> {
    let t = recorta(s);
    let b = t.as_bytes();
    let cifra = |k: usize| b.get(k).is_some_and(u8::is_ascii_digit);
    // Pasa las cifras que hay desde `k`; un `_`, solo entre dos.
    let cifras = |k: &mut usize| {
        let de = *k;
        while cifra(*k) || (*k > de && b.get(*k) == Some(&b'_') && cifra(*k - 1) && cifra(*k + 1)) {
            *k += 1;
        }
        *k > de
    };
    let mut k = usize::from(matches!(b.first(), Some(b'-' | b'+')));
    let mut hay = cifras(&mut k);
    if b.get(k) == Some(&b'.') {
        k += 1;
        hay |= cifras(&mut k);
    }
    if hay && matches!(b.get(k), Some(b'e' | b'E')) {
        k += 1;
        k += usize::from(matches!(b.get(k), Some(b'-' | b'+')));
        hay = cifras(&mut k);
    }
    if !hay || k < b.len() {
        return None;
    }
    let x: f64 = if t.contains('_') { t.replace('_', "").parse() } else { t.parse() }.ok()?;
    x.is_finite().then_some(x)
}

unsafe fn st<'a>(t: *const Texto) -> &'a str {
    unsafe { (*t).como_str() }
}

/// # Safety
/// `out` es escribible y `p` apunta a `n` bytes UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_lit(out: *mut Texto, p: *const u8, n: u64) {
    let b = if n == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(p, n as usize) } };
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
    // `cap` 0: vacío o un literal en memoria estática, que no es de nadie.
    if unsafe { (*t).cap } > 0 {
        unsafe { pacto_libera((*t).ptr) };
    }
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
        let p = pacto_reserva(n as u64);
        unsafe {
            std::ptr::copy_nonoverlapping(a.as_ptr(), p, a.len());
            std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(a.len()), b.len());
        }
        Texto { ptr: p, len: n as u64, cap: n as u64 }
    };
    unsafe { out.write(r) };
}

/// Un texto vacío donde ya caben `n` bytes.
///
/// # Safety
/// `out` es escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_con_sitio(out: *mut Texto, n: u64) {
    unsafe { out.write(if n == 0 { Texto::VACIO } else { Texto { ptr: pacto_reserva(n), len: 0, cap: n } }) };
}

/// Añade bytes al final de un texto, sin rehacerlo si caben. Si es una vista (`cap` 0), pasa a ser propio.
///
/// # Safety
/// `t` es válido; `p` apunta a `n` bytes UTF-8, que pueden ser suyos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_empuja(t: *mut Texto, p: *const u8, n: u64) {
    if n == 0 {
        return;
    }
    let t = unsafe { &mut *t };
    if t.len + n > t.cap {
        let cap = (t.len + n).max(t.cap * 2).max(16);
        let q = pacto_reserva(cap);
        unsafe {
            if t.len > 0 {
                std::ptr::copy_nonoverlapping(t.ptr, q, t.len as usize);
            }
            // Antes de soltar lo de antes: `p` puede ser un trozo suyo.
            std::ptr::copy_nonoverlapping(p, q.add(t.len as usize), n as usize);
            if t.cap > 0 {
                pacto_libera(t.ptr);
            }
        }
        t.ptr = q;
        t.cap = cap;
    } else {
        unsafe { std::ptr::copy_nonoverlapping(p, t.ptr.add(t.len as usize), n as usize) };
    }
    t.len += n;
}

/// # Safety
/// Textos válidos; `s` puede ser el mismo, o una vista de él.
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
    unsafe { pacto_texto_empuja(t, s.as_ptr(), s.len() as u64) };
}

/// El texto de un decimal, como el intérprete: el `{:?}` de Rust (`1.0`, `0.1`, `1e-7`, `inf`, `NaN`), en `f32` si
/// `bits` es 32.
///
/// # Safety
/// `t` es un texto propio.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_empuja_flotante(t: *mut Texto, x: f64, bits: i32) {
    let s = if bits == 32 { format!("{:?}", x as f32) } else { format!("{x:?}") };
    unsafe { pacto_texto_empuja(t, s.as_ptr(), s.len() as u64) };
}

/// Un número con `n` decimales, redondeado al más cercano y, si hay dos, al par. Un F64 no tiene más de 1.074: los demás son ceros.
///
/// # Safety
/// `out` escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_con_decimales(out: *mut Texto, x: f64, n: u64) {
    let s = format!("{x:.*}", n.min(1074) as usize);
    unsafe { out.write(Texto::de(s.as_bytes())) };
    if x.is_finite() && n > 1074 {
        unsafe { rellena(&mut *out, (*out).len, n - 1074, b'0') };
    }
}

/// Un entero en base 16 (`x`, o `X` con las letras mayúsculas) o en base 2 (`b`), con su signo.
///
/// # Safety
/// `out` escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_en_base(out: *mut Texto, v: i64, sin_signo: i32, letra: i32) {
    let (signo, n) = if sin_signo == 0 && v < 0 { ("-", v.unsigned_abs()) } else { ("", v as u64) };
    let s = match letra as u8 {
        b'x' => format!("{signo}{n:x}"),
        b'X' => format!("{signo}{n:X}"),
        _ => format!("{signo}{n:b}"),
    };
    unsafe { out.write(Texto::de(s.as_bytes())) };
}

/// Rellena un texto hasta que tenga `ancho` letras: con espacios detrás (`<`) o delante (`>`), o con ceros entre su signo y sus
/// cifras (`0`; los que no tienen cifras, `inf` y `NaN`, con espacios delante).
///
/// # Safety
/// `t` es un texto propio.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_ajusta(t: *mut Texto, ancho: u64, lado: i32) {
    let s = unsafe { st(t) };
    let hay = s.chars().count() as u64;
    if hay >= ancho {
        return;
    }
    let signo = s.starts_with('-') as u64;
    let (en, con) = match lado as u8 {
        b'<' => (s.len() as u64, b' '),
        b'0' if s.as_bytes().get(signo as usize).is_some_and(u8::is_ascii_hexdigit) => (signo, b'0'),
        _ => (0, b' '),
    };
    unsafe { rellena(&mut *t, en, ancho - hay, con) };
}

/// Mete `n` veces el byte `con` en el byte `en` de un texto propio.
unsafe fn rellena(t: &mut Texto, en: u64, n: u64, con: u8) {
    let hay = t.len;
    if t.cap.saturating_sub(hay) < n {
        let cap = hay.saturating_add(n);
        let q = pacto_reserva(cap);
        unsafe {
            if hay > 0 {
                std::ptr::copy_nonoverlapping(t.ptr, q, hay as usize);
            }
            if t.cap > 0 {
                pacto_libera(t.ptr);
            }
        }
        (t.ptr, t.cap) = (q, cap);
    }
    unsafe {
        let p = t.ptr.add(en as usize);
        std::ptr::copy(p, p.add(n as usize), (hay - en) as usize);
        p.write_bytes(con, n as usize);
    }
    t.len += n;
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
    let (a, b) = unsafe { ((*a).bytes(), (*b).bytes()) };
    // Con uno vacío basta con los largos: comparar cero bytes que están en un puntero nulo es muy lento con AVX-512.
    match if a.is_empty() || b.is_empty() { a.len().cmp(&b.len()) } else { a.cmp(b) } {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_contains(t: *const Texto, s: *const Texto) -> i32 {
    unsafe { contiene((*t).bytes(), (*s).bytes()) as i32 }
}

/// `aguja` está en `pajar`. Sobre UTF-8 válido da lo mismo que `str::contains`, porque una aguja válida solo
/// coincide en un límite de carácter. En x86-64 busca de 16 en 16 posiciones las que tienen el primer y el último
/// byte de la aguja (SSE2, que todo x86-64 tiene) y solo en ellas compara el resto: con pajares cortos, como una
/// línea, `str::contains` gasta más en preparar su buscador que en buscar.
pub fn contiene(pajar: &[u8], aguja: &[u8]) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let n = aguja.len();
        if n >= 2 && pajar.len() >= n - 1 + 16 {
            return unsafe { contiene_sse2(pajar, aguja) };
        }
    }
    unsafe { std::str::from_utf8_unchecked(pajar).contains(std::str::from_utf8_unchecked(aguja)) }
}

/// # Safety
/// `aguja.len() >= 2` y `pajar.len() >= aguja.len() - 1 + 16`.
#[cfg(target_arch = "x86_64")]
unsafe fn contiene_sse2(pajar: &[u8], aguja: &[u8]) -> bool {
    use std::arch::x86_64::*;
    let n = aguja.len();
    // Las posiciones posibles van de 0 a `ultima`; cada bloque mira 16. El último bloque se solapa con el anterior
    // para no leer fuera del pajar.
    let ultima = pajar.len() - n;
    let (pa, pz) = unsafe { (_mm_set1_epi8(aguja[0] as i8), _mm_set1_epi8(aguja[n - 1] as i8)) };
    let medio = &aguja[1..n - 1];
    let mut i = 0;
    loop {
        let i0 = i.min(ultima + 1 - 16);
        let mut m = unsafe {
            let a = _mm_loadu_si128(pajar.as_ptr().add(i0) as *const __m128i);
            let z = _mm_loadu_si128(pajar.as_ptr().add(i0 + n - 1) as *const __m128i);
            _mm_movemask_epi8(_mm_and_si128(_mm_cmpeq_epi8(a, pa), _mm_cmpeq_epi8(z, pz))) as u32
        };
        while m != 0 {
            let k = i0 + m.trailing_zeros() as usize;
            // El medio suele ser corto: compararlo aquí sale más barato que llamar a `bcmp`.
            let cand = unsafe { pajar.get_unchecked(k + 1..k + n - 1) };
            if medio.iter().zip(cand).all(|(a, b)| a == b) {
                return true;
            }
            m &= m - 1;
        }
        if i0 + 16 > ultima {
            return false;
        }
        i += 16;
    }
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
pub unsafe extern "C" fn pacto_texto_ends_with(t: *const Texto, s: *const Texto) -> i32 {
    unsafe { st(t).ends_with(st(s)) as i32 }
}

/// `join(sep)`: los textos de una lista en uno, con `sep` entre cada dos. Reserva una vez.
///
/// # Safety
/// Punteros válidos; `l` es una lista de textos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_join(out: *mut Texto, l: *const Lista, sep: *const Texto) {
    let (l, sep) = unsafe { (&*l, (*sep).bytes()) };
    let todos = if l.len == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(l.ptr as *const Texto, l.len as usize) } };
    let n = todos.iter().map(|t| t.len).sum::<u64>() + sep.len() as u64 * l.len.saturating_sub(1);
    if n == 0 {
        unsafe { out.write(Texto::VACIO) };
        return;
    }
    let p = pacto_reserva(n);
    let mut va = 0;
    let mut pon = |b: &[u8]| {
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p.add(va), b.len()) };
        va += b.len();
    };
    for (i, t) in todos.iter().enumerate() {
        if i > 0 {
            pon(sep);
        }
        pon(unsafe { t.bytes() });
    }
    unsafe { out.write(Texto { ptr: p, len: n, cap: n }) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_trim(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::vista(recorta(st(t)).as_bytes())) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_upper(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::de(st(t).to_uppercase().as_bytes())) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_lower(out: *mut Texto, t: *const Texto) {
    unsafe { out.write(Texto::de(st(t).to_lowercase().as_bytes())) };
}

/// `split(sep)`: un separador vacío es R0099, como en el intérprete.
///
/// # Safety
/// Punteros válidos; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_split(out: *mut Lista, t: *const Texto, sep: *const Texto, linea: u32, col: u32, f: *const u8, fl: u64) {
    let sep = unsafe { st(sep) };
    if sep.is_empty() {
        trampa::trampa("R0099", "separador vacío", linea, col, unsafe { cad(f, fl) });
    }
    let mut l = Lista::VACIA;
    if let [b] = sep.as_bytes() {
        // Un separador de un byte (ASCII): partir los bytes, sin buscar subcadenas.
        for s in unsafe { (*t).bytes() }.split(|c| c == b) {
            l.empuja_texto(Texto::vista(s));
        }
    } else {
        for s in unsafe { st(t) }.split(sep) {
            l.empuja_texto(Texto::vista(s.as_bytes()));
        }
    }
    unsafe { out.write(l) };
}

/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_lines(out: *mut Lista, t: *const Texto) {
    let mut l = Lista::VACIA;
    lineas(unsafe { (*t).bytes() }, |s| l.empuja_texto(Texto::vista(s)));
    unsafe { out.write(l) };
}

/// Los bytes que pueden empezar un salto de línea de Python (`\n`, `\r`, `\x0b`, `\x0c`, `\x1c`–`\x1e`, y los
/// primeros bytes de U+0085, U+2028 y U+2029).
const PUEDE_CORTAR: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    let bytes = [b'\n', b'\r', 0x0b, 0x0c, 0x1c, 0x1d, 0x1e, 0xc2, 0xe2];
    while i < bytes.len() {
        t[bytes[i] as usize] = true;
        i += 1;
    }
    t
};

/// `str.splitlines()` de Python sobre los bytes UTF-8, sin copiar: los mismos cortes que `py::splitlines`
/// (`\n`, `\r`, `\r\n`, `\x0b`, `\x0c`, `\x1c`–`\x1e`, U+0085, U+2028 y U+2029) y sin línea vacía al final. Da
/// cada línea a `cada`.
pub fn lineas<'a>(b: &'a [u8], mut cada: impl FnMut(&'a [u8])) {
    let (mut ini, mut i) = (0, 0);
    while i < b.len() {
        if !PUEDE_CORTAR[b[i] as usize] {
            i += 1;
            continue;
        }
        let corte = match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\n' | b'\r' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e => 1,
            0xc2 if b.get(i + 1) == Some(&0x85) => 2,
            0xe2 if b.get(i + 1) == Some(&0x80) && matches!(b.get(i + 2), Some(0xa8 | 0xa9)) => 3,
            _ => 0,
        };
        if corte > 0 {
            cada(&b[ini..i]);
            i += corte;
            ini = i;
        } else {
            i += 1;
        }
    }
    if ini < b.len() {
        cada(&b[ini..]);
    }
}

/// `parse_int`, `parse_u16`…: 1 y el valor en `out` si es un número que cabe en un entero de `bits`, con signo o sin él; si no, 0.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_entero(t: *const Texto, out: *mut i64, bits: u32, signo: i32) -> i32 {
    let (menor, mayor) = if signo != 0 { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
    let Some(v) = parse_int(unsafe { st(t) }).filter(|v| (menor..=mayor).contains(v)) else { return 0 };
    unsafe { out.write(v as i64) };
    1
}

/// `parse_float`: 1 y el valor en `out` si es un número que cabe en F64; si no, 0.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_parse_float(t: *const Texto, out: *mut f64) -> i32 {
    let Some(x) = parse_float(unsafe { st(t) }) else { return 0 };
    unsafe { out.write(x) };
    1
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lineas_como_splitlines() {
        for s in ["a\r\nb\n\nc", "x\ry\u{85}z\u{2028}w\u{2029}", "\n\n", "", "sin salto", "a\x0bb\x0cc\x1cd\x1de\x1ef\r", "ñ\u{2027}é\n"] {
            let mut mias = Vec::new();
            lineas(s.as_bytes(), |b| mias.push(String::from_utf8(b.to_vec()).unwrap()));
            assert_eq!(mias, py::splitlines(s), "{s:?}");
        }
    }

    #[test]
    fn contiene_como_str_contains() {
        let largo = "p36 p73 p25 p113 p182 ñandú é p7 p999 xyz abcabd aaab".repeat(3);
        let pajares = ["", "a", "p1 p12 p123", "ñandú é", "aaab", "abcabd", "xyz", "p36 p73 p25 p113 p182", "0123456789abcdefgh", "0123456789abcdefg", &largo];
        let agujas = ["", "a", "p12", "p1234", "ú", "dú é", "aab", "abd", "z", "xyzw", "é", "p18", "p182", "p25 ", "gh", "fgh", "01", "0123456789abcdefgh", "aaab p36", "p999 x"];
        for p in pajares {
            for a in agujas {
                assert_eq!(contiene(p.as_bytes(), a.as_bytes()), p.contains(a), "{p:?} {a:?}");
            }
        }
    }

    #[test]
    fn recorta_como_strip() {
        for s in ["", "  ", " a ", "\t\x1c a b \x1f\r\n", "\u{a0}x\u{3000}", " \u{a0} y \u{2028}", "ñ", " é ", "\u{85}"] {
            assert_eq!(recorta(s), s.trim_matches(es_espacio), "{s:?}");
        }
    }

    #[test]
    fn split_de_un_byte_como_str_split() {
        for (t, sep) in [("a;b;;c;", ";"), ("", ";"), (";", ";"), ("ñ;é", ";"), ("x", ";"), ("a, b", ", ")] {
            let tt = Texto::de(t.as_bytes());
            let ss = Texto::de(sep.as_bytes());
            let mut l = Lista::VACIA;
            unsafe { pacto_texto_split(&mut l, &tt, &ss, 0, 0, std::ptr::null(), 0) };
            let mias: Vec<String> = (0..l.len as usize).map(|i| unsafe { (*(l.ptr as *const Texto).add(i)).como_str().to_string() }).collect();
            let suyas: Vec<String> = t.split(sep).map(String::from).collect();
            assert_eq!(mias, suyas, "{t:?} {sep:?}");
        }
    }

    /// `lines`, `split` y `trim` dan vistas: `cap` 0 (nadie las libera) y los bytes son los del original.
    #[test]
    fn vistas_apuntan_al_original() {
        let t = Texto::de(" a;b \nc".as_bytes());
        let dentro = |x: &Texto| x.cap == 0 && x.ptr as usize >= t.ptr as usize && x.ptr as usize + x.len as usize <= t.ptr as usize + t.len as usize;
        let elems = |l: &Lista| (0..l.len as usize).map(|i| unsafe { std::ptr::read((l.ptr as *const Texto).add(i)) }).collect::<Vec<_>>();
        let mut r = Texto::VACIO;
        unsafe { pacto_texto_trim(&mut r, &t) };
        assert!(dentro(&r) && unsafe { r.como_str() } == "a;b \nc");
        let mut l = Lista::VACIA;
        unsafe { pacto_texto_lines(&mut l, &t) };
        assert!(elems(&l).iter().all(dentro));
        let sep = Texto::de(b";");
        let mut l = Lista::VACIA;
        unsafe { pacto_texto_split(&mut l, &t, &sep, 0, 0, std::ptr::null(), 0) };
        let e = elems(&l);
        assert!(e.iter().all(dentro) && e.len() == 2 && unsafe { e[1].como_str() } == "b \nc");
    }

    #[test]
    fn parse_int_rapido_y_lento_iguales() {
        for s in ["0", "-0", "+5", "123456789012345678", "1234567890123456789", "-9223372036854775808", " 7 ", "1_000", "", "-", "+", "12a", "٣"] {
            let rapido = parse_int(s);
            let t = recorta(s);
            let lento = if t.contains('_') || t.len() > 18 || t.is_empty() { rapido.clone() } else { t.parse::<i128>().ok() };
            assert_eq!(rapido, lento, "{s:?}");
        }
    }
}

// --- Con C (F7) ---

/// `t.con_cero()`: una copia acabada en un byte cero, o 0 si ya lleva uno dentro (C lo tomaría por el final).
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_con_cero(t: *const Texto, out: *mut Texto) -> i32 {
    let b = unsafe { (*t).bytes() };
    if b.contains(&0) {
        return 0;
    }
    let n = b.len() as u64 + 1;
    let p = pacto_reserva(n);
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        p.add(b.len()).write(0);
        out.write(Texto { ptr: p, len: n, cap: n });
    }
    1
}

/// `Text.de_c(p)`: una copia de la cadena de C (hasta su cero), o 0 si es nula o no es UTF-8.
///
/// # Safety
/// `p` es nulo o apunta a una cadena de C.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_de_c(p: *const u8, out: *mut Texto) -> i32 {
    if p.is_null() {
        return 0;
    }
    let b = unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) }.to_bytes();
    copia_utf8(b, out)
}

/// `Text.de_c_n(p, n)`: una copia de `n` bytes, o 0 si no son UTF-8 (o `p` es nulo y `n` no es 0).
///
/// # Safety
/// `p` apunta a `n` bytes, o es nulo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_de_c_n(p: *const u8, n: u64, out: *mut Texto) -> i32 {
    if n == 0 {
        return copia_utf8(&[], out);
    }
    if p.is_null() || n > isize::MAX as u64 {
        return 0;
    }
    copia_utf8(unsafe { std::slice::from_raw_parts(p, n as usize) }, out)
}

/// `t.bytes()`: una lista nueva con los bytes del texto.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_bytes(t: *const Texto, out: *mut Texto) {
    unsafe { out.write(Texto::de((*t).bytes())) };
}

/// `b.utf8()`: un texto con esos bytes, o 0 si no son UTF-8. Una `List[U8]` se lee como un `Texto`: son iguales.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_bytes_utf8(l: *const Texto, out: *mut Texto) -> i32 {
    copia_utf8(unsafe { (*l).bytes() }, out)
}

/// `t.bytes()` cuando `t` ya no se usa más: su memoria pasa a la lista, y `t` queda vacío. Si no es suya, se copia.
///
/// # Safety
/// Punteros válidos y distintos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_texto_bytes_suyos(t: *mut Texto, out: *mut Texto) {
    unsafe {
        if (*t).cap == 0 {
            pacto_texto_bytes(t, out);
        } else {
            out.write(t.replace(Texto::de(&[])));
        }
    }
}

/// `b.utf8()` cuando `b` ya no se usa más: lo mismo. Si no son UTF-8, `b` queda como estaba.
///
/// # Safety
/// Punteros válidos y distintos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_bytes_utf8_suyos(l: *mut Texto, out: *mut Texto) -> i32 {
    unsafe {
        if std::str::from_utf8((*l).bytes()).is_err() {
            return 0;
        }
        pacto_texto_bytes_suyos(l, out);
    }
    1
}

fn copia_utf8(b: &[u8], out: *mut Texto) -> i32 {
    if std::str::from_utf8(b).is_err() {
        return 0;
    }
    unsafe { out.write(Texto::de(b)) };
    1
}
