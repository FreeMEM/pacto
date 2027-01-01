//! Cómo se escribe un valor en un `f"…"`: lo que va detrás de los dos puntos en `{x:.2}`.
//!
//! Primero el ancho, con `<` si va a la izquierda, `>` si va a la derecha o un 0 si lo que falta son ceros. Detrás, cuántos
//! decimales (`.2`) o en qué base (`x`, `X` o `b`). Los dos números pueden ser una expresión entre llaves: `{x:>{ancho}}`.

use crate::ast::{Arg, ExprK};

/// Un ancho o unos decimales.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cuanto {
    Nada,
    Escrita(u64),
    /// La de la expresión que va entre llaves.
    Dada,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Como {
    /// `<`, `>` o `0`.
    pub lado: Option<char>,
    pub ancho: Cuanto,
    pub decimales: Cuanto,
    /// `x`, `X` o `b`.
    pub base: Option<char>,
}

/// Un número sin ceros delante, o una expresión, que aquí es `{}`.
fn medida(s: &mut &str) -> Option<Cuanto> {
    if let Some(r) = s.strip_prefix("{}") {
        *s = r;
        return Some(Cuanto::Dada);
    }
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 {
        return Some(Cuanto::Nada);
    }
    let (cifras, r) = s.split_at(n);
    *s = r;
    if n > 1 && cifras.starts_with('0') { None } else { cifras.parse().ok().map(Cuanto::Escrita) }
}

/// Lo que va detrás de los dos puntos, con `{}` donde haya una expresión.
pub fn lee(s: &str) -> Option<Como> {
    let lado = s.chars().next().filter(|c| matches!(c, '<' | '>' | '0'));
    let mut r = &s[lado.map_or(0, char::len_utf8)..];
    let ancho = medida(&mut r)?;
    let mut decimales = Cuanto::Nada;
    let mut base = None;
    if let Some(d) = r.strip_prefix('.') {
        r = d;
        decimales = medida(&mut r).filter(|d| *d != Cuanto::Nada)?;
    } else if matches!(r, "x" | "X" | "b") {
        base = r.chars().next();
        r = "";
    }
    let sin_ancho = matches!(ancho, Cuanto::Nada | Cuanto::Escrita(0));
    if !r.is_empty() || (sin_ancho && (lado.is_some() || (decimales == Cuanto::Nada && base.is_none()))) {
        return None;
    }
    Some(Como { lado, ancho, decimales, base })
}

/// Qué escribir en lugar de algo que no se entiende.
pub fn consejo(s: &str) -> String {
    let junto: String = s.chars().filter(|c| *c != ' ').collect();
    if junto.len() < s.len() && lee(&junto).is_some() {
        return format!("va sin espacios: ':{junto}'");
    }
    if s.ends_with('?') {
        return "los valores de cualquier tipo se escriben igual: {x}".into();
    }
    if s.contains('#') {
        return "el 0x se escribe delante: 0x{n:x}".into();
    }
    if s.contains('^') {
        return "al centro no se puede: con '<' va a la izquierda y con '>' a la derecha".into();
    }
    if let Some(r) = s.strip_prefix(['<', '>']).filter(|r| r.starts_with('0') && lee(r).is_some()) {
        return format!("con ceros delante siempre va a la derecha: ':{r}'");
    }
    if s.len() == 1 && s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return "para escribirlo como es, basta {x}".into();
    }
    if let Some((k, c)) = s.char_indices().last()
        && !c.is_ascii_digit()
        && lee(&s[..k]).is_some()
    {
        return format!("sobra '{c}': basta ':{}'", &s[..k]);
    }
    "detrás de los dos puntos va el ancho y los decimales, {x:8.2}, {n:03}, {t:<10} o {t:>10}, o la base: {n:x}, {n:X} o {n:b}".into()
}

/// Lo que dicen los argumentos del método `COMO`: los trozos escritos y, entre cada dos, una expresión.
pub fn junta(args: &[Arg]) -> String {
    args.iter().enumerate().map(|(k, a)| if let (0, ExprK::Str(s)) = (k % 2, &a.expr.k) { s } else { "{}" }).collect::<String>()
}

/// Cómo escribirlo, el ancho y los decimales, si son expresiones.
pub fn abre(args: &[Arg]) -> Option<(Como, Option<&Arg>, Option<&Arg>)> {
    let como = lee(junta(args).strip_prefix(':')?)?;
    let mut dadas = args.iter().skip(1).step_by(2);
    let ancho = if como.ancho == Cuanto::Dada { dadas.next() } else { None };
    Some((como, ancho, dadas.next()))
}
