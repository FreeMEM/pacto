//! Lo que vale cada constante del programa (`const RELOJ: U64 = 3579545;`). Se calcula al cargarlo, con los nombres ya
//! completos, y `modulos.rs` pone ese número, ya con su tipo, en cada sitio que la usa.
//!
//! Las cuentas entre enteros se hacen exactas, del menor I64 al mayor U64, y las de decimales, en F64: el tipo de la
//! constante solo dice dónde tiene que caber el resultado. Un registro, un caso de una enumeración, con sus datos o sin
//! ellos, y una lista de ellos se quedan como están escritos, con las cuentas de dentro hechas: los mira el comprobador. En Pacto es
//! `propio/constantes.pacto`.

use crate::ast::*;
use crate::formato::fmt_tipo;
use crate::{Arreglo, Diag, Pos};
use std::collections::HashMap;
use std::sync::Arc;

/// Los elementos que lleva un `Array` como mucho: los mismos que en la pila (`comprobar/src/tipos.rs`).
pub const TOPE_DE_ARRAY: u64 = 65536;

/// Las constantes ya calculadas, por su nombre completo.
pub(crate) type Constantes = HashMap<String, Hecha>;

pub(crate) struct Hecha {
    pub tipo: Tipo,
    vale: Vale,
    /// De una `List`, ella escrita: la misma en todos sus usos.
    una: Option<Arc<Expr>>,
}

#[derive(Debug, Clone)]
enum Vale {
    Int(i128),
    Dec(f64),
    Bool(bool),
    Texto(String),
    /// Lo de un `Array` o una `List`, cada uno ya en su tipo.
    Lista(Vec<Vale>),
    /// Un registro, un caso de una enumeración o una lista de ellos: lo escrito, con las cuentas hechas. Es el mismo en todos
    /// sus usos.
    Compuesta(Arc<Expr>),
}

impl Vale {
    fn clase(&self) -> &'static str {
        match self {
            Vale::Int(_) => "un número entero",
            Vale::Dec(_) => "un número con decimales",
            Vale::Bool(_) => "Bool",
            Vale::Texto(_) => "Text",
            Vale::Lista(_) => "una lista",
            Vale::Compuesta(e) => match &e.escrito().k {
                ExprK::List(_) => "una lista de otra cosa",
                ExprK::RecordLit { .. } => "un registro",
                ExprK::Field { .. } | ExprK::Method { .. } | ExprK::Call { .. } | ExprK::Var(_) => "un caso de una enumeración",
                // Un número, un Bool o un texto en el sitio de uno de esos.
                _ => "otra cosa",
            },
        }
    }

    /// Como si se hubiera escrito en `pos`. Lo compuesto, donde lo está: lo que se apunta de cada parte va por su sitio.
    fn escrita(&self, pos: Pos) -> Expr {
        let menos = |k| ExprK::Unary { op: "-", expr: Box::new(Expr { k, pos }) };
        let k = match self {
            Vale::Int(n) if *n < 0 => menos(ExprK::Int(-n)),
            Vale::Int(n) => ExprK::Int(*n),
            Vale::Dec(x) if x.is_sign_negative() => menos(ExprK::Float(-x)),
            Vale::Dec(x) => ExprK::Float(*x),
            Vale::Bool(b) => ExprK::Bool(*b),
            Vale::Texto(s) => ExprK::Str(s.clone()),
            Vale::Lista(v) => ExprK::List(v.iter().map(|x| x.escrita(pos)).collect()),
            Vale::Compuesta(e) => return (**e).clone(),
        };
        Expr { k, pos }
    }

    /// Lo mismo, para un `ExprK::Cte`.
    fn en_uso(&self, pos: Pos) -> Arc<Expr> {
        if let Vale::Compuesta(e) = self { e.clone() } else { Arc::new(self.escrita(pos)) }
    }
}

impl Hecha {
    pub fn entero(&self) -> Option<i128> {
        if let Vale::Int(n) = self.vale { Some(n) } else { None }
    }

    /// Como caso de un `match`, donde solo hay enteros, `Bool` y textos: si no vale, por qué.
    pub fn literal(&self) -> Result<Lit, String> {
        match &self.vale {
            Vale::Int(n) => Ok(Lit::Int(*n)),
            Vale::Dec(_) => Err("lleva decimales".into()),
            Vale::Bool(b) => Ok(Lit::Bool(*b)),
            Vale::Texto(s) => Ok(Lit::Str(s.clone())),
            v => Err(format!("es {}", v.clase())),
        }
    }

    /// Lo que queda de un registro o de una lista de ellos, para que lo mire el comprobador.
    pub fn compuesta(&self) -> Option<&Expr> {
        if let Vale::Compuesta(e) = &self.vale { Some(e) } else { None }
    }

    /// Su valor, como si se hubiera escrito en `pos`.
    pub fn escrita(&self, pos: Pos) -> Arc<Expr> {
        self.una.clone().unwrap_or_else(|| self.vale.en_uso(pos))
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

/// Calcula las constantes, cada una con su nombre completo y si los que usa están bien: si no, ya está dicho. De dos que
/// se llaman igual vale la primera: que están repetidas lo dice el comprobador.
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
            let suya = &c.suyas[&n];
            let una = (suya.tipo.nombre == "List").then(|| vale.en_uso(suya.valor.pos));
            da.insert(n.clone(), Hecha { tipo: suya.tipo.clone(), vale, una });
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

fn es_texto(t: &Tipo) -> bool {
    t.args.is_empty() && t.nombre == "Text"
}

/// Si lo que hay dentro de un `Array` puede ser constante, o una constante suelta que no sea un texto.
fn es_suelto(t: &Tipo) -> bool {
    t.args.is_empty() && (rango(&t.nombre).is_some() || ["F32", "F64", "Bool"].contains(&t.nombre.as_str()))
}

/// Por qué no vale un tipo.
pub fn no_es_constante(t: &Tipo) -> String {
    format!("una constante es un número, un Bool, un Text, un registro, un caso de una enumeración, un Option, un Result o una lista de ellos, y {} no lo es", fmt_tipo(t))
}

/// Lo que hay en `pos` no se sabe hasta ejecutar.
pub fn no_se_calcula(pos: Pos) -> Diag {
    Diag::nuevo("E0713", "valor_de_constante", "el valor de una constante se calcula al compilar, y esto no se puede", pos)
        .con(vec![Arreglo::nuevo("escribir_valor", "usa números, textos, true, false, otras constantes y cuentas entre ellos (+ - * / % << >> & | ^)")])
}

/// Si puede ir dentro de una constante que no es solo números y textos. De un nombre, el comprobador dirá si es un registro.
fn va_dentro(t: &Tipo) -> bool {
    match &t.args[..] {
        [] => !["()", "List", "Array", "Option", "Result", "Key", "CPtr"].contains(&t.nombre.as_str()),
        [x] => (t.nombre == "List" || t.nombre == "Option") && va_dentro(x),
        [x, y] => t.nombre == "Result" && va_dentro(x) && va_dentro(y),
        _ => false,
    }
}

/// Si lo que vale una constante de este tipo lo mira el comprobador: un registro, un caso de una enumeración o una lista de
/// ellos. Lo demás ya queda mirado aquí.
pub fn es_compuesta(t: &Tipo) -> bool {
    let suyo = if t.nombre == "List" { t.args.first().unwrap_or(t) } else { t };
    va_dentro(t) && !es_suelto(suyo) && !es_texto(suyo)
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
        let quien = format!("'{n}'");
        let v = if es_suelto(&c.tipo) || es_texto(&c.tipo) {
            self.vale(&c.valor).and_then(|(v, escrito)| self.en_su_tipo(&quien, &c.tipo.nombre, v, escrito, c.valor.pos))
        } else if c.tipo.nombre == "Array" && c.tipo.args.first().is_none_or(es_suelto) {
            self.tamano(n, &c.tipo).and_then(|n| self.tabla(&quien, &c.tipo.args[0].nombre, Some(n), &c.valor))
        } else if let ("List", [t]) = (c.tipo.nombre.as_str(), &c.tipo.args[..]) && (es_suelto(t) || es_texto(t)) {
            self.tabla(&quien, &t.nombre, None, &c.valor)
        } else if es_compuesta(&c.tipo) {
            self.compuesta(&c.valor).map(|e| Vale::Compuesta(Arc::new(e)))
        } else {
            let a = match &c.tipo.args[..] {
                [t, _] if c.tipo.nombre == "Array" && es_texto(t) => vec![Arreglo::nuevo("usar_lista", "escribe List[Text]")],
                _ => vec![],
            };
            let msg = no_es_constante(&c.tipo);
            self.errores.push(Diag::nuevo("E0713", "valor_de_constante", msg, c.tipo.pos).con(a));
            None
        };
        self.van.insert(n.to_string(), Va::Vale(v.clone()));
        v
    }

    /// Cuántos lleva la constante `n`, un `Array`. Su tamaño puede ser otra constante: en su tipo pasa a ser un número.
    fn tamano(&mut self, n: &str, tipo: &Tipo) -> Option<usize> {
        let tam = match &tipo.args[..] {
            [_, t] if t.args.is_empty() && self.suyas.contains_key(&t.nombre) => match self.de(&t.nombre)? {
                Vale::Int(x) => u64::try_from(x).ok(),
                _ => None,
            },
            [_, t] if t.args.is_empty() => t.nombre.parse().ok(),
            _ => None,
        };
        let Some(tam) = tam.filter(|x| *x > 0) else {
            self.mal("E0702", "tipo_desconocido", "Array lleva un tipo y un tamaño, un número mayor que 0: Array[U64, 16]".into(), tipo.pos);
            return None;
        };
        if tam > TOPE_DE_ARRAY {
            self.mal("E0702", "tipo_desconocido", format!("un Array lleva como mucho {TOPE_DE_ARRAY} elementos, no {tam}"), tipo.pos);
            return None;
        }
        if let Some(c) = self.suyas.get_mut(n) {
            c.tipo.args[1].nombre = tam.to_string();
        }
        Some(tam as usize)
    }

    /// Los `n` elementos de un `Array`, o los que haya en una `List`, escritos o de otra constante, cada uno en su tipo.
    fn tabla(&mut self, quien: &str, t: &str, n: Option<usize>, e: &Expr) -> Option<Vale> {
        let llegan: Vec<(Option<(Vale, bool)>, Pos)> = match &e.k {
            ExprK::List(v) => v.iter().map(|x| (self.vale(x), x.pos)).collect(),
            _ => match self.vale(e)?.0 {
                Vale::Lista(v) => v.into_iter().map(|x| (Some((x, false)), e.pos)).collect(),
                v => {
                    let pide = n.map_or(format!("List[{t}]"), |n| format!("Array[{t}, {n}]"));
                    self.mal("E0707", "tipos_incompatibles", format!("{quien}: se esperaba {pide} y llega {}", v.clase()), e.pos);
                    return None;
                }
            },
        };
        let hay = llegan.len();
        let mut da = Vec::with_capacity(hay);
        for (x, pos) in llegan {
            da.extend(x.and_then(|(v, escrito)| self.en_su_tipo("el elemento", t, v, escrito, pos)));
        }
        if let Some(n) = n.filter(|n| *n != hay) {
            self.mal("E0707", "tipos_incompatibles", format!("este Array lleva {n} elementos y la lista tiene {hay}"), e.pos);
            return None;
        }
        (da.len() == hay).then_some(Vale::Lista(da))
    }

    /// Lo que lleva un registro, un caso de una enumeración o una lista de ellos, con las cuentas hechas y las constantes en
    /// su sitio. Los tipos los mira el comprobador.
    fn compuesta(&mut self, e: &Expr) -> Option<Expr> {
        let k = match &e.k {
            ExprK::List(v) => ExprK::List(v.iter().map(|x| self.compuesta(x)).collect::<Vec<_>>().into_iter().collect::<Option<_>>()?),
            ExprK::RecordLit { nombre, campos } => {
                let suyos: Vec<_> = campos.iter().map(|(n, x, p)| Some((n.clone(), self.compuesta(x)?, *p))).collect();
                ExprK::RecordLit { nombre: nombre.clone(), campos: suyos.into_iter().collect::<Option<_>>()? }
            }
            ExprK::Field { base, .. } if matches!(&base.k, ExprK::Var(n) if !self.suyas.contains_key(n)) => e.k.clone(),
            ExprK::Var(n) if n == "None" => e.k.clone(),
            ExprK::Method { recv, nombre, args } if e.con_datos().is_some_and(|(en, ..)| !self.suyas.contains_key(en)) => {
                ExprK::Method { recv: recv.clone(), nombre: nombre.clone(), args: self.datos(args)? }
            }
            ExprK::Call { callee, args } if e.con_datos().is_some_and(|(en, ..)| !self.suyas.contains_key(en)) => {
                ExprK::Call { callee: callee.clone(), args: self.datos(args)? }
            }
            ExprK::Var(n) if self.suyas.contains_key(n) => match self.de(n)? {
                v @ (Vale::Lista(_) | Vale::Compuesta(_)) => ExprK::Cte { nombre: n.clone(), tipo: self.suyas[n].tipo.clone(), valor: v.en_uso(e.pos) },
                v => return Some(v.escrita(e.pos)),
            },
            _ => return Some(self.vale(e)?.0.escrita(e.pos)),
        };
        Some(Expr { k, pos: e.pos })
    }

    /// Los datos de un caso de una enumeración.
    fn datos(&mut self, args: &[Arg]) -> Option<Vec<Arg>> {
        let suyos: Vec<_> = args.iter().map(|a| Some(Arg { modo: a.modo, expr: self.compuesta(&a.expr)?, pos: a.pos })).collect();
        suyos.into_iter().collect()
    }

    /// Lo que vale, en el tipo `t`, el que se le ha escrito.
    fn en_su_tipo(&mut self, quien: &str, t: &str, v: Vale, escrito: bool, pos: Pos) -> Option<Vale> {
        match v {
            Vale::Int(x) if let Some((menor, mayor)) = rango(t) => {
                if x < menor || x > mayor {
                    self.mal("E0707", "tipos_incompatibles", format!("{x} no cabe en {t} ({menor}..{mayor})"), pos);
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
                    self.mal("E0707", "tipos_incompatibles", "no cabe en F32".into(), pos);
                    return None;
                }
                Some(Vale::Dec(x))
            }
            Vale::Bool(_) if t == "Bool" => Some(v),
            Vale::Texto(_) if t == "Text" => Some(v),
            _ => {
                self.mal("E0707", "tipos_incompatibles", format!("{quien}: se esperaba {t} y llega {}", v.clase()), pos);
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
            ExprK::List(v) => {
                let v: Vec<Option<(Vale, bool)>> = v.iter().map(|x| self.vale(x)).collect();
                Some((Vale::Lista(v.into_iter().map(|x| x.map(|x| x.0)).collect::<Option<_>>()?), false))
            }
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
                self.errores.push(no_se_calcula(e.pos));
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
