//! Lo que vale cada constante del programa (`const RELOJ: U64 = 3579545;`). Se calcula al cargarlo, con los nombres ya
//! completos, y `modulos.rs` pone ese número, ya con su tipo, en cada sitio que la usa.
//!
//! Las cuentas entre enteros se hacen exactas, del menor I64 al mayor U64, y las de decimales, en F64: el tipo de la
//! constante solo dice dónde tiene que caber el resultado. En Pacto es `propio/constantes.pacto`.

use crate::ast::*;
use crate::formato::fmt_tipo;
use crate::{Arreglo, Diag, Pos};
use std::collections::HashMap;

/// Las constantes ya calculadas, por su nombre completo.
pub(crate) type Constantes = HashMap<String, Hecha>;

pub(crate) struct Hecha {
    pub tipo: Tipo,
    vale: Vale,
}

#[derive(Debug, Clone, PartialEq)]
enum Vale {
    Int(i128),
    Dec(f64),
    Bool(bool),
    Texto(String),
}

impl Vale {
    fn clase(&self) -> &'static str {
        match self {
            Vale::Int(_) => "un número entero",
            Vale::Dec(_) => "un número con decimales",
            Vale::Bool(_) => "Bool",
            Vale::Texto(_) => "Text",
        }
    }
}

impl Hecha {
    pub fn entero(&self) -> Option<i128> {
        if let Vale::Int(n) = self.vale { Some(n) } else { None }
    }

    /// Como caso de un `match`, donde no hay decimales.
    pub fn literal(&self) -> Option<Lit> {
        match &self.vale {
            Vale::Int(n) => Some(Lit::Int(*n)),
            Vale::Dec(_) => None,
            Vale::Bool(b) => Some(Lit::Bool(*b)),
            Vale::Texto(s) => Some(Lit::Str(s.clone())),
        }
    }

    /// Su valor, como si se hubiera escrito en `pos`.
    pub fn escrita(&self, pos: Pos) -> Expr {
        let menos = |k| ExprK::Unary { op: "-", expr: Box::new(Expr { k, pos }) };
        let k = match &self.vale {
            Vale::Int(n) if *n < 0 => menos(ExprK::Int(-n)),
            Vale::Int(n) => ExprK::Int(*n),
            Vale::Dec(x) if x.is_sign_negative() => menos(ExprK::Float(-x)),
            Vale::Dec(x) => ExprK::Float(*x),
            Vale::Bool(b) => ExprK::Bool(*b),
            Vale::Texto(s) => ExprK::Str(s.clone()),
        };
        Expr { k, pos }
    }
}

/// Lo que se sabe de una constante mientras se calculan.
enum Va {
    Falta,
    /// Se está calculando: si alguien la pide, depende de ella misma.
    Dentro,
    Vale(Option<Vale>),
}

struct Calcula<'a> {
    suyas: HashMap<String, Constante>,
    van: HashMap<String, Va>,
    errores: &'a mut Vec<Diag>,
}

/// Calcula las constantes, cada una con su nombre completo y si los que usa están bien: si no, ya está dicho. De dos que se llaman igual vale la primera: que están
/// repetidas lo dice el comprobador.
pub(crate) fn calcula(todas: Vec<(String, Constante, bool)>, errores: &mut Vec<Diag>) -> Constantes {
    let mut c = Calcula { suyas: HashMap::new(), van: HashMap::new(), errores };
    let mut orden = Vec::new();
    for (n, una, bien) in todas {
        if !c.suyas.contains_key(&n) {
            c.van.insert(n.clone(), if bien { Va::Falta } else { Va::Vale(None) });
            c.suyas.insert(n.clone(), una);
            orden.push(n);
        }
    }
    let mut da = HashMap::new();
    for n in orden {
        if let Some(vale) = c.de(&n) {
            da.insert(n.clone(), Hecha { tipo: c.suyas[&n].tipo.clone(), vale });
        }
    }
    da
}

fn rango(tipo: &str) -> Option<(i128, i128)> {
    let bits: u32 = tipo.get(1..)?.parse().ok().filter(|b| [8, 16, 32, 64].contains(b))?;
    match &tipo[..1] {
        "U" => Some((0, (1 << bits) - 1)),
        "I" => Some((-(1 << (bits - 1)), (1 << (bits - 1)) - 1)),
        _ => None,
    }
}

impl Calcula<'_> {
    fn mal(&mut self, codigo: &'static str, tipo: &'static str, msg: String, pos: Pos) {
        self.errores.push(Diag::nuevo(codigo, tipo, msg, pos));
    }

    /// Lo que vale una constante. `None` si no se ha podido saber, y ya está dicho.
    fn de(&mut self, n: &str) -> Option<Vale> {
        match self.van.get(n) {
            Some(Va::Vale(v)) => return v.clone(),
            Some(Va::Dentro) => {
                let pos = self.suyas[n].pos;
                self.mal("E0714", "constante_circular", format!("el valor de '{n}' depende de él mismo"), pos);
                return None;
            }
            _ => {}
        }
        self.van.insert(n.to_string(), Va::Dentro);
        let c = self.suyas[n].clone();
        let t = c.tipo.nombre.as_str();
        let v = if c.tipo.args.is_empty() && (rango(t).is_some() || ["F32", "F64", "Bool", "Text"].contains(&t)) {
            self.vale(&c.valor).and_then(|(v, escrito)| self.en_su_tipo(n, &c, v, escrito))
        } else {
            self.mal("E0713", "valor_de_constante", format!("una constante es un número, un Bool o un Text, y {} no lo es", fmt_tipo(&c.tipo)), c.tipo.pos);
            None
        };
        self.van.insert(n.to_string(), Va::Vale(v.clone()));
        v
    }

    /// Lo que vale, en el tipo que se le ha escrito.
    fn en_su_tipo(&mut self, n: &str, c: &Constante, v: Vale, escrito: bool) -> Option<Vale> {
        let t = c.tipo.nombre.as_str();
        match v {
            Vale::Int(x) if let Some((menor, mayor)) = rango(t) => {
                if x < menor || x > mayor {
                    self.mal("E0707", "tipos_incompatibles", format!("{x} no cabe en {t} ({menor}..{mayor})"), c.valor.pos);
                    return None;
                }
                Some(Vale::Int(x))
            }
            Vale::Int(x) if t == "F64" && escrito => Some(Vale::Dec(x as f64)),
            Vale::Int(x) if t == "F32" && escrito => Some(Vale::Dec(x as f64 as f32 as f64)),
            Vale::Dec(x) if t == "F64" => Some(Vale::Dec(x)),
            Vale::Dec(x) if t == "F32" => {
                let x = x as f32 as f64;
                if x.is_infinite() {
                    self.mal("E0707", "tipos_incompatibles", "no cabe en F32".into(), c.valor.pos);
                    return None;
                }
                Some(Vale::Dec(x))
            }
            Vale::Bool(_) if t == "Bool" => Some(v),
            Vale::Texto(_) if t == "Text" => Some(v),
            _ => {
                self.mal("E0707", "tipos_incompatibles", format!("'{n}': se esperaba {t} y llega {}", v.clase()), c.valor.pos);
                None
            }
        }
    }

    /// Un número entero, si no se sale de los que hay.
    fn entero(&mut self, x: Option<i128>, pos: Pos) -> Option<Vale> {
        match x {
            Some(x) if (i64::MIN as i128..=u64::MAX as i128).contains(&x) => Some(Vale::Int(x)),
            _ => {
                self.mal("E0707", "tipos_incompatibles", "esta cuenta no cabe en 64 bits".into(), pos);
                None
            }
        }
    }

    fn decimal(&mut self, x: f64, pos: Pos) -> Option<Vale> {
        if !x.is_finite() {
            self.mal("E0707", "tipos_incompatibles", "esta cuenta no da un número".into(), pos);
            return None;
        }
        Some(Vale::Dec(x))
    }

    /// Lo que vale una expresión, y si está hecha solo de números escritos: un entero de esos vale también de decimal.
    fn vale(&mut self, e: &Expr) -> Option<(Vale, bool)> {
        match &e.k {
            ExprK::Int(n) => Some((Vale::Int(*n), true)),
            ExprK::Float(x) => Some((Vale::Dec(*x), true)),
            ExprK::Str(s) => Some((Vale::Texto(s.clone()), true)),
            ExprK::Bool(b) => Some((Vale::Bool(*b), true)),
            ExprK::Var(n) if self.suyas.contains_key(n) => self.de(n).map(|v| (v, false)),
            ExprK::Var(n) => {
                self.mal("E0101", "nombre_no_definido", format!("'{n}' no es una constante"), e.pos);
                None
            }
            ExprK::Unary { op: "-", expr } => {
                let (v, escrito) = self.vale(expr)?;
                let v = match v {
                    Vale::Int(n) => self.entero(Some(-n), e.pos)?,
                    Vale::Dec(x) => Vale::Dec(-x),
                    v => {
                        self.mal("E0707", "tipos_incompatibles", format!("'-' necesita un número y llega {}", v.clase()), expr.pos);
                        return None;
                    }
                };
                Some((v, escrito))
            }
            ExprK::Bin { op, izq, der } if matches!(op.as_str(), "+" | "-" | "*" | "/" | "%" | "<<" | ">>" | "&" | "|" | "^") => {
                let (a, b) = (self.vale(izq), self.vale(der));
                let ((a, ea), (b, eb)) = (a?, b?);
                let v = match (a, b) {
                    (Vale::Int(a), Vale::Int(b)) => self.de_enteros(op, a, b, e.pos),
                    (Vale::Dec(a), Vale::Dec(b)) => self.de_decimales(op, a, b, e.pos),
                    (Vale::Int(a), Vale::Dec(b)) if ea => self.de_decimales(op, a as f64, b, e.pos),
                    (Vale::Dec(a), Vale::Int(b)) if eb => self.de_decimales(op, a, b as f64, e.pos),
                    (a, b) => {
                        self.mal("E0707", "tipos_incompatibles", format!("'{op}' en una constante no va entre {} y {}", a.clase(), b.clase()), e.pos);
                        None
                    }
                }?;
                Some((v, ea && eb))
            }
            _ => {
                self.errores.push(Diag::nuevo("E0713", "valor_de_constante", "el valor de una constante se calcula al compilar, y esto no se puede", e.pos)
                    .con(vec![Arreglo::nuevo("escribir_valor", "usa números, textos, true, false, otras constantes y cuentas entre ellos (+ - * / % << >> & | ^)")]));
                None
            }
        }
    }

    fn de_enteros(&mut self, op: &str, a: i128, b: i128, pos: Pos) -> Option<Vale> {
        if matches!(op, "/" | "%") && b == 0 {
            self.mal("E0712", "entre_cero", "dividir entre 0 falla siempre".into(), pos);
            return None;
        }
        if matches!(op, "<<" | ">>") && !(0..64).contains(&b) {
            self.mal("E0708", "desplazamiento_fuera", format!("desplazar {b} se sale de los 64 bits"), pos);
            return None;
        }
        if matches!(op, "&" | "|" | "^") && (a < 0 || b < 0) {
            self.mal("E0707", "tipos_incompatibles", format!("'{op}' en una constante no va con números negativos"), pos);
            return None;
        }
        let v = match op {
            "+" => Some(a + b),
            "-" => Some(a - b),
            "*" => a.checked_mul(b),
            "/" => Some(a / b),
            "%" => Some(a % b),
            "<<" => a.checked_mul(1 << b),
            ">>" => Some(a >> b),
            "&" => Some(a & b),
            "|" => Some(a | b),
            _ => Some(a ^ b),
        };
        self.entero(v, pos)
    }

    fn de_decimales(&mut self, op: &str, a: f64, b: f64, pos: Pos) -> Option<Vale> {
        let v = match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            _ => {
                self.mal("E0707", "tipos_incompatibles", format!("'{op}' solo va entre enteros"), pos);
                return None;
            }
        };
        self.decimal(v, pos)
    }
}
