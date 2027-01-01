//! Valores del intérprete, con la semántica de los objetos de Python del prototipo: listas y registros se
//! comparten (varias celdas apuntan al mismo), y se copian a fondo solo donde el prototipo hace `deepcopy`.

use pacto_sintaxis::ast::Arg;
use pacto_sintaxis::medidas::{self, Cuanto};
use std::cell::RefCell;
use std::fmt::{self, Write};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Debug)]
pub struct Rec {
    pub nombre: String,
    pub campos: Vec<(String, Valor)>,
}

impl Rec {
    pub fn campo(&self, n: &str) -> Option<&Valor> {
        self.campos.iter().find(|(k, _)| k == n).map(|(_, v)| v)
    }
}

#[derive(Debug)]
pub struct EnumV {
    pub enumeracion: String,
    pub variante: String,
    pub vals: Vec<Valor>,
}

#[derive(Debug)]
pub struct KeyV {
    pub kind: String,
    pub root: PathBuf,
    /// El único programa que lanza una llave `Run` limitada.
    pub solo: Option<String>,
    /// La única puerta que abre una llave `Listen` limitada, como la da `red::limita`: 0, cualquiera.
    pub puerta: i32,
}

#[derive(Debug, Clone)]
pub enum Valor {
    Int(i128),
    /// Un número con decimales; `true` si es `F32` (se redondea a 32 bits tras cada operación). Un literal que aún no
    /// tiene tipo va como `F64` y se redondea al encontrarse con un `F32`.
    Float(f64, bool),
    Bool(bool),
    Str(String),
    Unit,
    List(Rc<RefCell<Vec<Valor>>>),
    Rec(Rc<RefCell<Rec>>),
    Enum(Rc<EnumV>),
    Key(Rc<KeyV>),
}

pub fn lista(v: Vec<Valor>) -> Valor {
    Valor::List(Rc::new(RefCell::new(v)))
}

pub fn enumv(e: &str, v: &str, vals: Vec<Valor>) -> Valor {
    Valor::Enum(Rc::new(EnumV { enumeracion: e.into(), variante: v.into(), vals }))
}

pub fn some(v: Valor) -> Valor {
    enumv("Option", "Some", vec![v])
}

pub fn none() -> Valor {
    enumv("Option", "None", vec![])
}

pub fn ok(v: Valor) -> Valor {
    enumv("Result", "Ok", vec![v])
}

pub fn err(v: Valor) -> Valor {
    enumv("Result", "Err", vec![v])
}

impl Valor {
    /// `copy.deepcopy`: las llaves no se copian.
    pub fn copia(&self) -> Valor {
        match self {
            Valor::List(l) => lista(l.borrow().iter().map(Valor::copia).collect()),
            Valor::Rec(r) => {
                let r = r.borrow();
                Valor::Rec(Rc::new(RefCell::new(Rec { nombre: r.nombre.clone(), campos: r.campos.iter().map(|(k, v)| (k.clone(), v.copia())).collect() })))
            }
            Valor::Enum(e) => enumv(&e.enumeracion, &e.variante, e.vals.iter().map(Valor::copia).collect()),
            v => v.clone(),
        }
    }

    /// Verdad de Python (`bool(v)`).
    pub fn verdad(&self) -> bool {
        match self {
            Valor::Bool(b) => *b,
            Valor::Int(n) => *n != 0,
            Valor::Float(x, _) => *x != 0.0,
            Valor::Str(s) => !s.is_empty(),
            Valor::List(l) => !l.borrow().is_empty(),
            _ => true,
        }
    }

    /// El tipo de Python, para `type(a) is type(b)`.
    pub fn clase(&self) -> u8 {
        match self {
            Valor::Int(_) => 0,
            Valor::Bool(_) => 1,
            Valor::Str(_) => 2,
            Valor::Unit => 3,
            Valor::List(_) => 4,
            Valor::Rec(_) => 5,
            Valor::Enum(_) => 6,
            Valor::Key(_) => 7,
            Valor::Float(..) => 8,
        }
    }

    pub fn variante(&self) -> Option<&str> {
        match self {
            Valor::Enum(e) => Some(&e.variante),
            _ => None,
        }
    }
}

/// `==` de Python: igualdad profunda, con `True == 1`; las llaves solo son iguales a sí mismas.
pub fn igual(a: &Valor, b: &Valor) -> bool {
    match (a, b) {
        (Valor::Int(x), Valor::Int(y)) => x == y,
        (Valor::Float(..), Valor::Float(..)) => {
            let (x, y) = a_par(a, b);
            x == y
        }
        (Valor::Bool(x), Valor::Bool(y)) => x == y,
        (Valor::Int(x), Valor::Bool(y)) | (Valor::Bool(y), Valor::Int(x)) => *x == *y as i128,
        (Valor::Str(x), Valor::Str(y)) => x == y,
        (Valor::Unit, Valor::Unit) => true,
        (Valor::List(x), Valor::List(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| igual(p, q))
        }
        (Valor::Rec(x), Valor::Rec(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            x.nombre == y.nombre && x.campos.len() == y.campos.len()
                && x.campos.iter().all(|(k, v)| y.campo(k).is_some_and(|w| igual(v, w)))
        }
        (Valor::Enum(x), Valor::Enum(y)) => {
            x.enumeracion == y.enumeracion && x.variante == y.variante && x.vals.len() == y.vals.len()
                && x.vals.iter().zip(&y.vals).all(|(p, q)| igual(p, q))
        }
        (Valor::Key(x), Valor::Key(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}

/// Dos decimales listos para operar: si alguno es `F32`, los dos redondeados a 32 bits (un literal junto a un `F32` es
/// un `F32`, como en lo compilado).
pub fn a_par(a: &Valor, b: &Valor) -> (f64, f64) {
    match (a, b) {
        (Valor::Float(x, fx), Valor::Float(y, fy)) if *fx || *fy => (*x as f32 as f64, *y as f32 as f64),
        (Valor::Float(x, _), Valor::Float(y, _)) => (*x, *y),
        _ => (f64::NAN, f64::NAN),
    }
}

/// `<` de Python entre dos valores del mismo tipo (enteros, textos, booleanos o listas).
pub fn menor(a: &Valor, b: &Valor) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Valor::Int(x), Valor::Int(y)) => Some(x.cmp(y)),
        (Valor::Bool(x), Valor::Bool(y)) => Some(x.cmp(y)),
        (Valor::Str(x), Valor::Str(y)) => Some(x.cmp(y)),
        // Los de dentro de una lista: un NaN no es mayor ni menor, y ahí se queda la comparación.
        (Valor::Float(..), Valor::Float(..)) => {
            let (x, y) = a_par(a, b);
            Some(x.partial_cmp(&y).unwrap_or(Equal))
        }
        (Valor::List(x), Valor::List(y)) => {
            let (x, y) = (x.borrow(), y.borrow());
            for (p, q) in x.iter().zip(y.iter()) {
                if !igual(p, q) {
                    return menor(p, q);
                }
            }
            Some(x.len().cmp(&y.len()))
        }
        _ => None,
    }
}

/// `show` del prototipo: cómo se escribe un valor.
pub fn show(v: &Valor) -> String {
    let mut s = String::new();
    let _ = escribe(v, &mut s);
    s
}

/// `n` veces la misma letra, o None si no caben en la memoria.
fn repite(c: &str, n: usize) -> Option<String> {
    String::new().try_reserve_exact(n).ok().map(|()| c.repeat(n))
}

/// Lo que da el método `COMO`: un valor escrito como dicen `args`, que valen `dados`. None si no queda memoria.
pub fn con_forma(v: &Valor, args: &[Arg], dados: &[Valor]) -> Option<String> {
    let (como, ..) = medidas::abre(args)?;
    let mut dadas = dados.iter().skip(1).step_by(2).map(|d| if let Valor::Int(n) = d { *n as usize } else { 0 });
    let mut medida = |m: Cuanto| match m {
        Cuanto::Nada => None,
        Cuanto::Escrita(n) => Some(n as usize),
        Cuanto::Dada => dadas.next(),
    };
    let (ancho, decimales) = (medida(como.ancho).unwrap_or(0), medida(como.decimales));
    let s = match (v, decimales, como.base) {
        // De los 1.074 en adelante son todo ceros.
        (Valor::Float(x, _), Some(n), _) => {
            let ceros = if x.is_finite() { n.saturating_sub(1074) } else { 0 };
            format!("{x:.*}{}", n.min(1074), repite("0", ceros)?)
        }
        (Valor::Int(n), _, Some(b)) => {
            let signo = if *n < 0 { "-" } else { "" };
            let n = n.unsigned_abs();
            match b {
                'x' => format!("{signo}{n:x}"),
                'X' => format!("{signo}{n:X}"),
                _ => format!("{signo}{n:b}"),
            }
        }
        _ => show(v),
    };
    let falta = ancho.saturating_sub(s.chars().count());
    let es_numero = matches!(v, Valor::Int(_) | Valor::Float(..));
    Some(match como.lado.unwrap_or(if es_numero { '>' } else { '<' }) {
        '<' => s + &repite(" ", falta)?,
        // `inf` y `NaN` no tienen cifras.
        '0' if s.trim_start_matches('-').starts_with(|c: char| c.is_ascii_hexdigit()) => {
            let (signo, cifras) = s.split_at(s.starts_with('-') as usize);
            format!("{signo}{}{cifras}", repite("0", falta)?)
        }
        _ => repite(" ", falta)? + &s,
    })
}

pub fn show_inner(v: &Valor) -> String {
    let mut s = String::new();
    let _ = escribe_dentro(v, &mut s);
    s
}

fn escribe(v: &Valor, s: &mut dyn Write) -> fmt::Result {
    fn varios(v: &[Valor], s: &mut dyn Write) -> fmt::Result {
        for (i, x) in v.iter().enumerate() {
            if i > 0 {
                s.write_str(", ")?;
            }
            escribe_dentro(x, s)?;
        }
        Ok(())
    }
    match v {
        Valor::Bool(b) => write!(s, "{b}"),
        Valor::Int(n) => write!(s, "{n}"),
        Valor::Float(x, true) => write!(s, "{:?}", *x as f32),
        Valor::Float(x, false) => write!(s, "{x:?}"),
        Valor::Str(t) => s.write_str(t),
        Valor::Unit => s.write_str("()"),
        Valor::List(l) => {
            s.write_str("[")?;
            varios(&l.borrow(), s)?;
            s.write_str("]")
        }
        Valor::Rec(r) => {
            let r = r.borrow();
            write!(s, "{} {{ ", r.nombre)?;
            for (i, (k, x)) in r.campos.iter().enumerate() {
                write!(s, "{}{k}: ", if i > 0 { ", " } else { "" })?;
                escribe_dentro(x, s)?;
            }
            s.write_str(" }")
        }
        Valor::Enum(e) => {
            if e.enumeracion != "Option" && e.enumeracion != "Result" {
                write!(s, "{}.", e.enumeracion)?;
            }
            s.write_str(&e.variante)?;
            if e.vals.is_empty() {
                return Ok(());
            }
            s.write_str("(")?;
            varios(&e.vals, s)?;
            s.write_str(")")
        }
        Valor::Key(k) => write!(s, "<llave {}>", k.kind),
    }
}

fn escribe_dentro(v: &Valor, s: &mut dyn Write) -> fmt::Result {
    match v {
        Valor::Str(t) => write!(s, "\"{t}\""),
        v => escribe(v, s),
    }
}

/// `short(show_inner(v))`, sin escribir lo que se va a recortar: un evento por cada `push` a una lista larga la escribiría
/// entera cada vez.
pub fn corto(v: &Valor) -> String {
    struct Hasta(String, usize);
    impl Write for Hasta {
        fn write_str(&mut self, t: &str) -> fmt::Result {
            for c in t.chars() {
                if self.1 == 91 {
                    return Err(fmt::Error);
                }
                self.0.push(c);
                self.1 += 1;
            }
            Ok(())
        }
    }
    let mut h = Hasta(String::new(), 0);
    let _ = escribe_dentro(v, &mut h);
    short(h.0)
}

/// Recorta a 90 caracteres, como `short` del prototipo.
pub fn short(s: String) -> String {
    if s.chars().count() <= 90 {
        s
    } else {
        let mut t: String = s.chars().take(89).collect();
        t.push('…');
        t
    }
}

/// ¿Lleva una llave dentro, a cualquier profundidad? Segunda capa de E0302 y E0304.
pub fn has_key(v: &Valor) -> bool {
    match v {
        Valor::Key(_) => true,
        Valor::List(l) => l.borrow().iter().any(has_key),
        Valor::Enum(e) => e.vals.iter().any(has_key),
        Valor::Rec(r) => r.borrow().campos.iter().any(|(_, v)| has_key(v)),
        _ => false,
    }
}
