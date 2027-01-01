//! Léxico: convierte el fuente en tokens con su línea y columna, y recoge los comentarios `///`.

use crate::{Arreglo, Diag, Pos};
use std::collections::HashMap;

pub const KEYWORDS: &[&str] = &[
    "module", "level", "pub", "type", "enum", "fn", "let", "mut", "ref", "if", "else", "match", "for", "in", "while",
    "break", "continue", "return", "effects", "requires", "ensures", "where", "true", "false", "unsafe", "region", "trait", "impl", "use",
    "old", "result", "value", "and", "or", "not",
];

/// Reservadas para versiones futuras: el analizador las rechaza como nombres.
pub const RESERVED_FUTURE: &[&str] = &["unsafe", "region", "trait", "impl"];

const PUNCT: &[&str] = &[
    "<<=", ">>=", "+%=", "-%=", "*%=", "<<", ">>", "+%", "-%", "*%", "&=", "|=", "^=", "..=", "..", "->", "=>", "==", "!=",
    "<=", ">=", "+=", "-=", "*=", "/=", "%=", "{", "}", "(", ")", "[", "]", ",", ":", ";", ".", "=",
    "<", ">", "+", "-", "*", "/", "%", "?", "&", "|", "^", "~",
];

/// Símbolos de otros lenguajes que Pacto escribe con palabras.
const WORD_OPS: &[(&str, &str)] = &[("&&", "and"), ("||", "or"), ("!", "not")];

#[derive(Debug, Clone, PartialEq)]
pub enum Tk {
    Int(i128),
    /// Un número con decimales: `1.5`, `0.25`, `1.0e-9` (F3.2). Con él, cómo está escrito (sin los `_`).
    Float(f64, String),
    Str(String),
    /// Lo que sigue de un `f"…"` tras una `}`.
    Sigue(String),
    /// Cómo se escribe lo de delante: los `:.2` de `{x:.2}`, con sus dos puntos. En `{x:>{ancho}.2}` son dos, `:>` y `.2`.
    Como(String),
    Ident(String),
    /// Una región: `'a` (F3.3).
    Region(String),
    Kw(&'static str),
    P(&'static str),
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tk: Tk,
    pub pos: Pos,
}

impl Token {
    /// El valor del token tal como lo enseña el prototipo con `repr` en sus mensajes.
    pub fn repr(&self) -> String {
        match &self.tk {
            Tk::Int(n) => n.to_string(),
            Tk::Float(_, escrito) => escrito.clone(),
            Tk::Str(s) | Tk::Ident(s) => crate::py::repr(s),
            Tk::Como(s) if s.starts_with(':') => crate::py::repr(":"),
            Tk::Sigue(_) | Tk::Como(_) => crate::py::repr("}"),
            Tk::Region(r) => crate::py::repr(&format!("'{r}")),
            Tk::Kw(s) | Tk::P(s) => crate::py::repr(s),
            Tk::Eof => crate::py::repr("fin del archivo"),
        }
    }
}

/// Tokens y comentarios de documentación (línea -> texto).
pub fn tokenize(src: &str) -> Result<(Vec<Token>, HashMap<u32, String>), Diag> {
    tokenize_fichero(src, 0)
}

/// Como `tokenize`, con las posiciones marcadas con el número de fichero.
pub fn tokenize_fichero(src: &str, fichero: u16) -> Result<(Vec<Token>, HashMap<u32, String>), Diag> {
    let s: Vec<char> = src.chars().collect();
    let n = s.len();
    let (mut toks, mut docs) = (Vec::new(), HashMap::new());
    let (mut i, mut line, mut col) = (0usize, 1u32, 1u32);
    // Los `f"…"` abiertos: cuántas llaves hay abiertas dentro de su `{ }`, y dónde empezó.
    let mut efes: Vec<Abierto> = Vec::new();
    let starts = |i: usize, p: &str| p.chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c));
    while i < n {
        let c = s[i];
        if c == '\n' {
            if let Some(Abierto { inicio: pos, .. }) = efes.last() {
                return Err(sin_cerrar(*pos));
            }
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            col += 1;
            continue;
        }
        if starts(i, "//") {
            let mut j = i;
            while j < n && s[j] != '\n' {
                j += 1;
            }
            if starts(i, "///") {
                docs.insert(line, s[i + 3..j].iter().collect::<String>().trim().to_string());
            }
            // Sin un salto detrás, el fichero acaba donde acaba el comentario.
            col += (j - i) as u32;
            i = j;
            continue;
        }
        // `println!(…)` y `o!`, pegado a lo de antes, no es un `not`.
        if c == '!'
            && !starts(i, "!=")
            && matches!(toks.last(), Some(Token { tk: Tk::Ident(_) | Tk::P(")" | "]"), .. }))
            && !s[i - 1].is_whitespace()
        {
            let (mensaje, como) = if matches!(s.get(i + 1), Some('(' | '[' | '{')) {
                ("Pacto no tiene macros", "quita el '!': para escribir en pantalla, out.print(…); un texto con datos es f\"…{x}\", y una lista, [1, 2]")
            } else {
                ("un '!' detrás no es nada en Pacto", "para sacar lo que hay en un Option, o.unwrap_or(v), o let Some(x) = o else { … };")
            };
            return Err(Diag::nuevo("E0001", "sintaxis", mensaje, Pos { linea: line, columna: col, fichero })
                .con(vec![Arreglo::nuevo("como_en_pacto", como)]));
        }
        for (sym, word) in WORD_OPS {
            if starts(i, sym) && !(*sym == "!" && starts(i, "!=")) {
                return Err(Diag::nuevo("E0004", "simbolo_por_palabra", format!("Pacto escribe '{word}' en lugar de '{sym}'"),
                                       Pos { linea: line, columna: col, fichero })
                    .con(vec![Arreglo::nuevo("usar_palabra", format!("cambia '{sym}' por '{word}'"))]));
            }
        }
        let pos = Pos { linea: line, columna: col, fichero };
        if c.is_ascii_digit() {
            let mut j = i;
            let val = if starts(i, "0x") {
                j = i + 2;
                while j < n && (s[j].is_ascii_hexdigit() || s[j] == '_') {
                    j += 1;
                }
                entero(&s[i + 2..j], 16, pos)?
            } else {
                while j < n && (s[j].is_ascii_digit() || s[j] == '_') {
                    j += 1;
                }
                // Decimales: un punto seguido de un dígito (así `0..3` y `7.to_f64()` siguen siendo enteros), y un
                // exponente opcional si lleva dígitos detrás.
                if j + 1 < n && s[j] == '.' && s[j + 1].is_ascii_digit() {
                    j += 1;
                    while j < n && (s[j].is_ascii_digit() || s[j] == '_') {
                        j += 1;
                    }
                    if j < n && (s[j] == 'e' || s[j] == 'E') {
                        let k = if j + 1 < n && (s[j + 1] == '+' || s[j + 1] == '-') { j + 2 } else { j + 1 };
                        if k < n && s[k].is_ascii_digit() {
                            j = k;
                            while j < n && s[j].is_ascii_digit() {
                                j += 1;
                            }
                        }
                    }
                    let txt: String = s[i..j].iter().filter(|c| **c != '_').collect();
                    let x: f64 = txt.parse().map_err(|_| Diag::nuevo("E0001", "sintaxis", format!("número no válido: {txt}"), pos))?;
                    if !x.is_finite() {
                        return Err(Diag::nuevo("E0001", "sintaxis", format!("número demasiado grande: {txt}"), pos));
                    }
                    toks.push(Token { tk: Tk::Float(x, txt), pos });
                    col += (j - i) as u32;
                    i = j;
                    continue;
                }
                entero(&s[i..j], 10, pos)?
            };
            toks.push(Token { tk: Tk::Int(val), pos });
            col += (j - i) as u32;
            i = j;
            continue;
        }
        if es_letra(c) {
            let mut j = i;
            while j < n && (es_letra(s[j]) || s[j].is_ascii_digit()) {
                j += 1;
            }
            let word: String = s[i..j].iter().collect();
            if word == "f" && s.get(j) == Some(&'"') {
                toks.push(Token { tk: Tk::P(ABRE_F), pos });
                i = j + 1;
                col += 2;
                efes.push(Abierto { llaves: 0, grupos: 0, es_medida: false, inicio: pos, desde: 0 });
                texto_f(&s, &mut i, &mut col, pos, line, &mut toks, &mut efes, Tk::Str)?;
                continue;
            }
            if word == "b" && s.get(j) == Some(&'\'') {
                let (c, fin) = byte(&s, j + 1, pos)?;
                toks.push(Token { tk: Tk::Int(c as i128), pos });
                col += (fin - i) as u32;
                i = fin;
                continue;
            }
            if word == "b" && s.get(j) == Some(&'"') {
                return Err(Diag::nuevo("E0001", "sintaxis", "delante de un texto no va una b", pos)
                    .con(vec![Arreglo::nuevo("usar_bytes", "los bytes de un texto son \"…\".bytes(), y el de una letra, b'x'")]));
            }
            let tk = match KEYWORDS.iter().find(|k| **k == word) {
                Some(k) => Tk::Kw(k),
                None => Tk::Ident(word),
            };
            toks.push(Token { tk, pos });
            col += (j - i) as u32;
            i = j;
            continue;
        }
        if c == '\'' {
            let mut j = i + 1;
            // Una letra entre apóstrofos, como en otros lenguajes.
            let fin = if s.get(j) == Some(&'\\') { j + 2 } else { j + 1 };
            if s.get(fin) == Some(&'\'') && !matches!(s[j], '\'' | '\n') && s[fin - 1] != '\n' {
                let letra: String = s[i..=fin].iter().collect();
                return Err(Diag::nuevo("E0001", "sintaxis", format!("una letra no se escribe entre apóstrofos: {letra}"), pos)
                    .con(vec![if letra.bytes().all(|c| matches!(c, b' '..=b'~')) {
                        Arreglo::nuevo("usar_byte", format!("su byte es b{letra}, y como texto va entre comillas"))
                    } else {
                        Arreglo::nuevo("usar_comillas", "como texto, va entre comillas")
                    }]));
            }
            if j < n && es_letra(s[j]) {
                while j < n && (es_letra(s[j]) || s[j].is_ascii_digit()) {
                    j += 1;
                }
                toks.push(Token { tk: Tk::Region(s[i + 1..j].iter().collect()), pos });
                col += (j - i) as u32;
                i = j;
                continue;
            }
            return Err(Diag::nuevo("E0001", "sintaxis", "una región se escribe con un apóstrofo y un nombre: 'a", pos)
                .con(vec![Arreglo::nuevo("usar_comillas", "si es un texto, va entre comillas: \"…\"")]));
        }
        if c == '"' {
            let (buf, j) = trozo(&s, i + 1, false, pos, (i, pos))?;
            toks.push(Token { tk: Tk::Str(buf), pos });
            col += (j + 1 - i) as u32;
            i = j + 1;
            continue;
        }
        // Dentro de las llaves de un `f"…"`, las que abren y cierran bloques se cuentan: la que sobra devuelve al texto.
        if let Some(f) = efes.last_mut() {
            if c == '{' {
                f.llaves += 1;
            } else if c == '}' && f.llaves > 0 {
                f.llaves -= 1;
            } else if matches!(c, '(' | '[') {
                f.grupos += 1;
            } else if matches!(c, ')' | ']') {
                f.grupos = f.grupos.saturating_sub(1);
            } else if c == '}' || (c == ':' && f.grupos == 0 && f.llaves == 0 && !f.es_medida) {
                let (fpos, vacia, es_medida) = (f.inicio, f.desde == toks.len(), f.es_medida);
                if c == '}' {
                    i += 1;
                    col += 1;
                }
                if vacia {
                    return Err(Diag::nuevo("E0001", "sintaxis", "unas llaves vacías no dicen qué escribir", Pos { columna: col, ..pos })
                        .con(vec![Arreglo::nuevo("escapar_llave", "para escribir una llave en un texto con f, ponla dos veces: '{{'")]));
                }
                if es_medida {
                    efes.pop();
                }
                // Detrás de la expresión puede decir cómo se escribe, y ahí puede haber otra.
                if c == ':' || es_medida {
                    let pos = Pos { columna: col, ..pos };
                    let hasta = s[i..].iter().position(|c| matches!(c, '{' | '}' | '"' | '\n')).map_or(n, |k| i + k);
                    toks.push(Token { tk: Tk::Como(s[i..hasta].iter().collect()), pos });
                    col += (hasta - i) as u32;
                    i = hasta;
                    if !matches!(s.get(i), Some('{' | '}')) {
                        return Err(Diag::nuevo("E0001", "sintaxis", "falta la '}' de detrás de cómo se escribe", Pos { columna: col, ..pos })
                            .con(vec![Arreglo::nuevo("cerrar_llave", "ciérrala antes de que acabe el texto: {x:.2}")]));
                    }
                    i += 1;
                    col += 1;
                    if s[i - 1] == '{' {
                        efes.push(Abierto { llaves: 0, grupos: 0, es_medida: true, inicio: fpos, desde: toks.len() });
                        continue;
                    }
                }
                texto_f(&s, &mut i, &mut col, fpos, line, &mut toks, &mut efes, Tk::Sigue)?;
                continue;
            }
        }
        match PUNCT.iter().find(|p| starts(i, p)) {
            Some(p) => {
                toks.push(Token { tk: Tk::P(p), pos });
                i += p.len();
                col += p.len() as u32;
            }
            None => {
                return Err(Diag::nuevo("E0001", "sintaxis", format!("carácter inesperado {}", crate::py::repr(&c.to_string())), pos)
                    .con(signo_de_otros(c).map(|como| Arreglo::nuevo("como_en_pacto", como)).into_iter().collect()));
            }
        }
    }
    if let Some(Abierto { inicio: pos, .. }) = efes.last() {
        return Err(sin_cerrar(*pos));
    }
    toks.push(Token { tk: Tk::Eof, pos: Pos { linea: line, columna: col, fichero } });
    Ok((toks, docs))
}

/// Una letra de un nombre: de los alfabetos latino, griego y cirílico, o '_'.
fn es_letra(c: char) -> bool {
    match c as u32 {
        0..128 => c.is_ascii_alphabetic() || c == '_',
        170 | 181 | 186 => true,
        n => ((192..706).contains(&n) && n != 215 && n != 247) || ((880..1328).contains(&n) && n != 894 && n != 1154),
    }
}

/// Si una letra de esas es mayúscula. Del latino, hasta la 'ſ'; del griego y del cirílico, las del alfabeto.
pub(crate) fn es_mayuscula(c: char) -> bool {
    match c as u32 {
        0..128 => c.is_ascii_uppercase(),
        // Van por parejas, la mayúscula delante, salvo en dos tramos, donde cae en los impares.
        n @ 256..383 => n != 312 && n != 329 && (n == 376 || (n % 2 == 1) == matches!(n, 313..=328 | 377..=382)),
        192..=222 => c != '×',
        904..=939 => !matches!(c as u32, 907 | 909 | 912 | 930),
        n => n == 902 || (1024..=1071).contains(&n),
    }
}

/// Para qué es en otros lenguajes un signo que Pacto no tiene, y cómo se hace aquí.
fn signo_de_otros(c: char) -> Option<&'static str> {
    Some(match c {
        '#' => "un comentario empieza por //, y no hay atributos ni #include",
        '@' => "quítalo: no hay decoradores ni atributos",
        '$' | '`' => "un texto con datos dentro es f\"hola {nombre}\"",
        '“' | '”' | '«' | '»' | '‘' | '’' => "las comillas de un texto son las rectas: \"…\"",
        _ => return None,
    })
}

/// `f"hola {nombre}"` son estos tokens: `ABRE_F`, el texto "hola ", los de la expresión, el texto "" (`Tk::Sigue`) y `CIERRA_F`.
pub const ABRE_F: &str = "f\"";
pub const CIERRA_F: &str = "\"";

/// Un `f"…"` a medias: las llaves, y los paréntesis y corchetes, abiertos dentro de su `{ }`, dónde empezó y cuántos tokens había al abrir esa `{`.
struct Abierto {
    llaves: u32,
    grupos: u32,
    /// Si es un ancho o unos decimales: `{x:>{ancho}}`.
    es_medida: bool,
    inicio: Pos,
    desde: usize,
}

fn sin_cerrar(pos: Pos) -> Diag {
    Diag::nuevo("E0001", "sintaxis", "texto sin cerrar", pos).con(vec![Arreglo::nuevo("cerrar_texto", "añade la comilla de cierre")])
}

/// Un trozo de texto desde `j` hasta su comilla o, si es de un `f"…"`, hasta su `{`: lo que dice y dónde acaba. `inicio`
/// es dónde empieza el texto; `desde`, un sitio de esa línea y su posición, para las de los errores.
fn trozo(s: &[char], mut j: usize, es_f: bool, inicio: Pos, desde: (usize, Pos)) -> Result<(String, usize), Diag> {
    let mut buf = String::new();
    let en = |j: usize| Pos { columna: desde.1.columna + (j - desde.0) as u32, ..desde.1 };
    loop {
        if j >= s.len() || s[j] == '\n' {
            return Err(sin_cerrar(inicio));
        }
        let ch = s[j];
        if ch == '"' {
            return Ok((buf, j));
        }
        if es_f && (ch == '{' || ch == '}') {
            if s.get(j + 1) == Some(&ch) {
                buf.push(ch);
                j += 2;
                continue;
            }
            if ch == '{' {
                return Ok((buf, j));
            }
            return Err(Diag::nuevo("E0001", "sintaxis", "esta '}' no cierra nada", en(j))
                .con(vec![Arreglo::nuevo("escapar_llave", "para escribir una llave en un texto con f, ponla dos veces: '}}'")]));
        }
        if ch == '\\' {
            match s.get(j + 1) {
                Some('n') => buf.push('\n'),
                Some('t') => buf.push('\t'),
                Some('r') => buf.push('\r'),
                Some('0') => buf.push('\0'),
                Some(e @ ('"' | '\\')) => buf.push(*e),
                // Cambiarla por la letra a secas escondería la errata.
                otra => {
                    let que = match otra {
                        Some(e) if !e.is_control() => format!("'\\{e}' no quiere decir nada en un texto"),
                        _ => "una barra '\\' al final de la línea no quiere decir nada en un texto".to_string(),
                    };
                    return Err(Diag::nuevo("E0001", "sintaxis", que, en(j)).con(vec![
                        Arreglo::nuevo("escapar_barra", "valen \\n, \\r, \\t, \\0, \\\" y \\\\: para una barra de verdad, escribe dos"),
                    ]));
                }
            }
            j += 2;
            continue;
        }
        buf.push(ch);
        j += 1;
    }
}

/// `b'x'`: el byte de la letra que empieza en `j`, y dónde acaba, con su apóstrofo de cierre.
fn byte(s: &[char], j: usize, pos: Pos) -> Result<(u8, usize), Diag> {
    let mal = |que: &str, arreglo: &str| Err(Diag::nuevo("E0001", "sintaxis", que, pos).con(vec![Arreglo::nuevo("usar_byte", arreglo)]));
    let letra = s.get(j).copied().unwrap_or('\n');
    let (c, fin) = match (letra, s.get(j + 1)) {
        ('\'', _) => return mal("en b'…' falta la letra", "el de un apóstrofo es b'\\''"),
        ('\\', Some('n')) => (b'\n', j + 2),
        ('\\', Some('t')) => (b'\t', j + 2),
        ('\\', Some('r')) => (b'\r', j + 2),
        ('\\', Some('0')) => (0, j + 2),
        ('\\', Some(e @ ('\'' | '"' | '\\'))) => (*e as u8, j + 2),
        ('\\', _) => return mal("esa barra '\\' no quiere decir nada en b'…'", "valen \\n, \\r, \\t, \\0, \\' y \\\\: el de una barra es b'\\\\'"),
        (' '..='~', _) => (letra as u8, j + 1),
        ('\u{a0}'.., _) => return mal("esa letra ocupa más de un byte, y b'…' es uno solo", "escríbela como texto: \"…\".bytes() da todos los suyos"),
        _ => return mal("en b'…' va una letra que se vea", "para las demás, \\n, \\r, \\t y \\0, o su número"),
    };
    if s.get(fin) != Some(&'\'') {
        let de_barra = letra == '\\' && c == b'\'';
        return mal("b'…' es una sola letra entre apóstrofos", if de_barra { "el de una barra es b'\\\\'" } else { "los bytes de varias son \"…\".bytes()" });
    }
    Ok((c, fin + 1))
}

/// Sigue un `f"…"` desde `i`: su trozo de texto (`es`: el primero o lo que va tras una `}`) y, si acaba ahí, su cierre; si no, se queda detrás de la `{`.
#[allow(clippy::too_many_arguments)]
fn texto_f(s: &[char], i: &mut usize, col: &mut u32, inicio: Pos, linea: u32, toks: &mut Vec<Token>, efes: &mut Vec<Abierto>, es: fn(String) -> Tk) -> Result<(), Diag> {
    let pos = Pos { linea, columna: *col, fichero: inicio.fichero };
    let (buf, j) = trozo(s, *i, true, inicio, (*i, pos))?;
    toks.push(Token { tk: es(buf), pos });
    *col += (j - *i) as u32;
    if s[j] == '"' {
        toks.push(Token { tk: Tk::P(CIERRA_F), pos: Pos { columna: *col, ..pos } });
        efes.pop();
    } else if let Some(f) = efes.last_mut() {
        f.desde = toks.len();
        f.grupos = 0;
    }
    *i = j + 1;
    *col += 1;
    Ok(())
}

/// Un literal entero: como mucho, el mayor `U64`.
fn entero(d: &[char], base: u32, pos: Pos) -> Result<i128, Diag> {
    let txt: String = d.iter().filter(|c| **c != '_').collect();
    i128::from_str_radix(&txt, base).ok().filter(|n| *n <= u64::MAX as i128)
        .ok_or_else(|| Diag::nuevo("E0001", "sintaxis", format!("número no válido o demasiado grande: {txt}"), pos))
}
