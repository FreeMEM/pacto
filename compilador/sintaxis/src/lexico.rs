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
    "<<=", ">>=", "+%=", "-%=", "*%=", "<<", ">>", "+%", "-%", "*%", "&=", "|=", "^=", "..", "->", "=>", "==", "!=",
    "<=", ">=", "+=", "-=", "*=", "{", "}", "(", ")", "[", "]", ",", ":", ";", ".", "=",
    "<", ">", "+", "-", "*", "/", "%", "?", "&", "|", "^", "~",
];

/// Símbolos de otros lenguajes que Pacto escribe con palabras.
const WORD_OPS: &[(&str, &str)] = &[("&&", "and"), ("||", "or"), ("!", "not")];

#[derive(Debug, Clone, PartialEq)]
pub enum Tk {
    Int(i128),
    /// Un número con decimales: `1.5`, `0.25`, `1.0e-9` (F3.2).
    Float(f64),
    Str(String),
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
            Tk::Float(x) => format!("{x:?}"),
            Tk::Str(s) | Tk::Ident(s) => crate::py::repr(s),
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
    let starts = |i: usize, p: &str| p.chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c));
    while i < n {
        let c = s[i];
        if c == '\n' {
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
            i = j;
            continue;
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
                    toks.push(Token { tk: Tk::Float(x), pos });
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
        if c.is_alphabetic() || c == '_' {
            let mut j = i;
            while j < n && (s[j].is_alphanumeric() || s[j] == '_') {
                j += 1;
            }
            let word: String = s[i..j].iter().collect();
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
            if j < n && (s[j].is_alphabetic() || s[j] == '_') {
                while j < n && (s[j].is_alphanumeric() || s[j] == '_') {
                    j += 1;
                }
                toks.push(Token { tk: Tk::Region(s[i + 1..j].iter().collect()), pos });
                col += (j - i) as u32;
                i = j;
                continue;
            }
            return Err(Diag::nuevo("E0001", "sintaxis", "una región se escribe con un apóstrofo y un nombre: 'a", pos));
        }
        if c == '"' {
            let mut j = i + 1;
            let mut buf = String::new();
            loop {
                if j >= n || s[j] == '\n' {
                    return Err(Diag::nuevo("E0001", "sintaxis", "texto sin cerrar", pos)
                        .con(vec![Arreglo::nuevo("cerrar_texto", "añade la comilla de cierre")]));
                }
                let ch = s[j];
                if ch == '"' {
                    break;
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
                            return Err(Diag::nuevo("E0001", "sintaxis", que, Pos { linea: line, columna: col + (j - i) as u32, fichero }).con(vec![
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
            toks.push(Token { tk: Tk::Str(buf), pos });
            col += (j + 1 - i) as u32;
            i = j + 1;
            continue;
        }
        match PUNCT.iter().find(|p| starts(i, p)) {
            Some(p) => {
                toks.push(Token { tk: Tk::P(p), pos });
                i += p.len();
                col += p.len() as u32;
            }
            None => {
                return Err(Diag::nuevo("E0001", "sintaxis", format!("carácter inesperado {}", crate::py::repr(&c.to_string())), pos));
            }
        }
    }
    toks.push(Token { tk: Tk::Eof, pos: Pos { linea: line, columna: col, fichero } });
    Ok((toks, docs))
}

/// Un literal entero. Python no tiene límite; aquí, uno más allá de i128 es un error de sintaxis.
fn entero(d: &[char], base: u32, pos: Pos) -> Result<i128, Diag> {
    let txt: String = d.iter().filter(|c| **c != '_').collect();
    i128::from_str_radix(&txt, base)
        .map_err(|_| Diag::nuevo("E0001", "sintaxis", format!("número no válido o demasiado grande: {txt}"), pos))
}
