//! Tipado completo para `pacto build`: convierte un programa que el comprobador acepta en un árbol tipado y resuelto
//! (cada expresión con un tipo concreto, cada nombre con su variable, cada llamada con su destino), que la MIR baja.
//!
//! Sigue las reglas del comprobador (`expr.rs`) y añade lo que el intérprete no necesita: el tipo de cada literal
//! (que toma el del contexto), las conversiones entre anchuras de enteros y hacia los refinados (que el código
//! compilado comprueba), y qué lecturas mueven, copian o solo miran. Lo que no se puede deducir es E0901.

use crate::descarta;
use crate::expr::es_el_menor;
use crate::recursivas::recursivas;
use crate::tipos::{envuelve, lee_entero, metodo_llave, no_cabe_en, preludio, recibe_llave, Ty, T};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::medidas::{self, Cuanto};
use pacto_sintaxis::{constantes, fmt_expr, Arreglo, Diag, Pos};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Un tipo de entero: con o sin signo y su anchura. 128 bits solo aparece por dentro, para comparar enteros de
/// signo distinto sin perder nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntT {
    pub con_signo: bool,
    pub bits: u32,
}

/// Las operaciones entre enteros. `+%`, `-%` y `*%` dan la vuelta al pasarse; las de bits no se pasan nunca.
pub const ARIT: [&str; 13] = ["+", "-", "*", "/", "%", "+%", "-%", "*%", "&", "|", "^", "<<", ">>"];

pub const I64: IntT = IntT { con_signo: true, bits: 64 };
pub const U64: IntT = IntT { con_signo: false, bits: 64 };

impl IntT {
    pub fn de_nombre(n: &str) -> Option<IntT> {
        let b = n.get(1..)?;
        let con_signo = match &n[..1] {
            "I" => true,
            "U" => false,
            _ => return None,
        };
        match b {
            "8" | "16" | "32" | "64" => Some(IntT { con_signo, bits: b.parse().unwrap() }),
            _ => None,
        }
    }

    pub fn nombre(self) -> String {
        format!("{}{}", if self.con_signo { "I" } else { "U" }, self.bits)
    }

    pub fn rango(self) -> (i128, i128) {
        if self.bits == 128 {
            return (i128::MIN, i128::MAX);
        }
        if self.con_signo {
            (-(1i128 << (self.bits - 1)), (1i128 << (self.bits - 1)) - 1)
        } else {
            (0, (1i128 << self.bits) - 1)
        }
    }

    /// El tipo más estrecho que contiene a los dos.
    pub fn comun(a: IntT, b: IntT) -> IntT {
        if a == b {
            return a;
        }
        if a.con_signo == b.con_signo {
            return IntT { con_signo: a.con_signo, bits: a.bits.max(b.bits) };
        }
        let (s, u) = if a.con_signo { (a, b) } else { (b, a) };
        if s.bits > u.bits {
            s
        } else if u.bits < 64 {
            IntT { con_signo: true, bits: (u.bits * 2).max(s.bits) }
        } else {
            IntT { con_signo: true, bits: 128 }
        }
    }

    /// En el que se juntan los dos (`juntos`).
    pub fn con(self, b: IntT) -> IntT {
        let t = IntT::comun(self, b);
        if t.bits < 128 { t } else { IntT { con_signo: true, bits: 64 } }
    }
}

/// El tipo en el que se juntan dos enteros: el más estrecho en el que caben los dos. Si no lo hay, porque uno es un `U64` y el otro
/// lleva signo, `I64`. Si no son enteros, el del primero.
fn juntos(a: &TN, b: &TN) -> TN {
    match (a, b) {
        (TN::Int(x), TN::Int(y)) => TN::Int(x.con(*y)),
        _ => a.clone(),
    }
}

/// Un `U64` y uno con signo: no hay un tipo en el que quepan los dos.
fn no_se_juntan(a: &TN, b: &TN) -> bool {
    // 128 bits solo existe por dentro.
    matches!((a, b), (TN::Int(x), TN::Int(y)) if IntT::comun(*x, *y).bits == 128)
}

/// El tipo de un número escrito en un caso de un `if` o un `match` que va en una cuenta, si al otro lado hay un `lado` y otro caso da
/// un `otro`: en el que se juntan o, si no hay uno para los dos, el del otro caso, que así no cambia. `cabe`: si cabe en él.
fn de_otro_caso(lado: &TN, otro: &TN, cabe: bool) -> TN {
    if no_se_juntan(lado, otro) && cabe { otro.clone() } else { juntos(lado, otro) }
}

/// Un tipo concreto. `Never` es el de lo que no termina (un bloque que acaba en `return`); `Desconocido`, lo que el
/// contexto no fija (es E0901 si queda en el resultado).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TN {
    Int(IntT),
    /// Con decimales, IEEE 754: 32 o 64 bits.
    Float(u8),
    Bool,
    Text,
    Unit,
    Never,
    Desconocido,
    List(Box<TN>),
    /// `Array[T, N]` (0.2): N elementos de un tipo que se copia, en la pila.
    Array(Box<TN>, u64),
    Opt(Box<TN>),
    Res(Box<TN>, Box<TN>),
    Rec(String),
    Enum(String),
    Refin(String),
    Key(String),
    /// Un puntero de C del que solo se sabe cómo se cierra (F7).
    Recurso(String),
    /// Un puntero crudo de C, que puede ser nulo (F7).
    CPtr(Box<TN>),
    /// Lo que vale un `N: Size` (F8) en una copia. No es el tipo de ningún valor.
    Tam(u64),
}

impl TN {
    pub fn nombre(&self) -> String {
        match self {
            TN::Int(i) => i.nombre(),
            TN::Float(b) => format!("F{b}"),
            TN::Bool => "Bool".into(),
            TN::Text => "Text".into(),
            TN::Unit => "()".into(),
            TN::Never => "!".into(),
            TN::Desconocido => "?".into(),
            TN::List(a) => format!("List[{}]", a.nombre()),
            TN::Array(a, n) => format!("Array[{}, {n}]", a.nombre()),
            TN::Opt(a) => format!("Option[{}]", a.nombre()),
            TN::Res(a, b) => format!("Result[{}, {}]", a.nombre(), b.nombre()),
            TN::Rec(n) | TN::Enum(n) | TN::Refin(n) | TN::Recurso(n) => n.clone(),
            TN::CPtr(a) => format!("CPtr[{}]", a.nombre()),
            TN::Key(k) => format!("Key[{k}]"),
            TN::Tam(n) => n.to_string(),
        }
    }

    pub fn tiene_desconocido(&self) -> bool {
        match self {
            TN::Desconocido => true,
            TN::List(a) | TN::Opt(a) | TN::CPtr(a) | TN::Array(a, _) => a.tiene_desconocido(),
            TN::Res(a, b) => a.tiene_desconocido() || b.tiene_desconocido(),
            // Una copia de un genérico (F8) sin terminar de deducir: `Par[U64, ?]`.
            TN::Rec(n) | TN::Enum(n) => n.contains('?'),
            _ => false,
        }
    }
}

/// Qué hace una lectura de variable: solo mirar, mover el valor (la variable deja de valer) o copiarlo a fondo (una
/// vista o un préstamo que se entrega como propio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uso {
    Lee,
    Mueve,
    Copia,
    /// El índice de un `for mut` en lo que recorre, o el de un `let v = mut l[i]`: no se sale nunca, porque esa lista no cambia
    /// de largo mientras se vea la variable.
    Cabe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Propia: se libera al salir de su ámbito si no se movió.
    Propia,
    /// Parámetro `ref`: un puntero de solo lectura.
    Ref,
    /// Parámetro `mut`: un puntero que se puede cambiar.
    Mut,
    /// Una vista: la variable de un `for` sobre una lista, la de un patrón o `result`. No se libera.
    Vista,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub nombre: String,
    pub ty: TN,
    pub mutable: bool,
    pub clase: Clase,
    /// Si es una constante que es una `List` o un registro, cuál de `TPrograma::fijas`: está ahí desde que se entra en la función.
    pub fija: Option<usize>,
    pub pos: Pos,
}

/// Lo que vale una constante, o una parte de ella.
#[derive(Clone, Debug, PartialEq)]
pub enum Fijo {
    Int(i128),
    Float(f64),
    Bool(bool),
    Texto(String),
    /// Una `List` o un `Array`.
    Lista(Vec<Fijo>),
    /// Sus campos, en el orden de la declaración.
    Registro(Vec<Fijo>),
    /// Cuál de la enumeración, el `Option` o el `Result`, y lo que lleva.
    Caso(usize, Vec<Fijo>),
}

/// Una constante que es una `List`, un registro o un caso de una enumeración.
#[derive(Clone, Debug)]
pub struct Fija {
    pub nombre: String,
    pub ty: TN,
    pub vale: Fijo,
}

#[derive(Clone, Debug)]
pub struct TExpr {
    pub k: TK,
    pub ty: TN,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct TArg {
    pub modo: Modo,
    pub e: TExpr,
}

#[derive(Clone, Debug)]
pub enum TK {
    Int(i128),
    Float(f64),
    Str(String),
    Bool(bool),
    Unit,
    Local(usize, Uso),
    /// El valor de `old(...)` guardado al entrar (`TFuncion::olds`).
    Old(u32),
    Lista(Vec<TExpr>),
    Bloque(TBloque),
    No(Box<TExpr>),
    Neg(Box<TExpr>),
    /// `+ - * / %` y las demás de `ARIT`, `min` y `max`, entre números del tipo de la expresión.
    Arit(&'static str, Box<TExpr>, Box<TExpr>),
    /// `== != < <= > >=`, con los dos lados del mismo tipo.
    Cmp(&'static str, Box<TExpr>, Box<TExpr>),
    Y(Box<TExpr>, Box<TExpr>),
    O(Box<TExpr>, Box<TExpr>),
    Concat(Box<TExpr>, Box<TExpr>),
    Campo(Box<TExpr>, usize),
    Indice(Box<TExpr>, Box<TExpr>),
    /// Lo que lleva una variante, en su sitio: cuál es, y cuál de sus valores. Solo sale de un `match mut lugar`.
    Carga(Box<TExpr>, usize, usize),
    /// Copia a fondo de una parte de algo (un campo, un elemento) que se entrega como propia.
    Copia(Box<TExpr>),
    /// Saca un campo de un registro propio (o temporal): el registro queda deshecho y se liberan los demás campos.
    Mover(Box<TExpr>),
    /// El índice de lo que está a tantos del final. Dentro de un `Indice` no lleva lista: es la suya, que ya está calculada.
    DelFinal(i128, Option<Box<TExpr>>),
    /// `ref lugar` en un `let`: la variable guarda la dirección del lugar. También lo que devuelve, prestado, una
    /// función con región que no devuelve un texto.
    Ref(Box<TExpr>),
    /// Un texto prestado devuelto con región: su cabecera con `cap` 0 (una vista, que nadie libera).
    VistaDe(Box<TExpr>),
    /// Convierte al tipo de la expresión (otra anchura de entero, o un refinado) comprobándolo en `pos`.
    Conv(Box<TExpr>),
    Prueba(Box<TExpr>),
    /// Registro con sus campos en el orden del fuente (que es el de evaluación): (índice del campo, valor).
    Registro(String, Vec<(usize, TExpr)>),
    /// Variante de una enumeración, también de `Option` (0 None, 1 Some) y `Result` (0 Ok, 1 Err).
    Variante(usize, Vec<TExpr>),
    Llamada(String, Vec<TArg>),
    Llave { kind: String, metodo: String, recv: Box<TExpr>, args: Vec<TExpr> },
    Metodo { nombre: String, recv: Box<TExpr>, args: Vec<TExpr> },
    Si(Box<TExpr>, TBloque, Option<TBloque>),
    /// `copia`: las variables de los patrones son copias, porque algún brazo cambia lo que se mira.
    /// `mueve`: el sujeto es un temporal y lo ligado se saca de él sin copiarlo. `toma`: el sujeto es de una variable propia, y
    /// ese brazo se la queda. `une`: lo que hace el primero es mirar el `let` que le sigue en el mismo `if`.
    /// Cada brazo: su patrón, lo que hace y su condición, si la lleva.
    Segun { subj: Box<TExpr>, brazos: Vec<(TPatron, TExpr, Option<TExpr>)>, copia: bool, mueve: bool, toma: Vec<bool>, une: bool },
    Mientras(Box<TExpr>, TBloque),
    ParaRango(usize, Box<TExpr>, Box<TExpr>, TBloque, Orden),
    /// `par for` (F6), con las listas de `with mut`. `pacto_mir` saca su cuerpo a una función y deja un `Par`.
    ParRango { var: usize, desde: Box<TExpr>, hasta: Box<TExpr>, cuerpo: TBloque, con: Vec<usize> },
    /// Reparte un rango (los dos primeros argumentos) entre los hilos: cada uno llama a la función con su trozo.
    Par(String, Vec<TArg>),
    /// `copia`: el cuerpo cambia la lista, así que cada elemento se copia en vez de mirarlo. `cual`: la variable que dice por
    /// cuál va, si la hay.
    ParaLista { cual: Option<usize>, var: usize, lista: Box<TExpr>, cuerpo: TBloque, copia: bool, al_reves: bool },
    /// El texto de un valor (`to_text`, y lo que se da a una llave donde pide texto).
    ATexto(Box<TExpr>),
    /// `Array.fill(v)` (0.2): un Array (el tipo de la expresión) con todos sus elementos iguales a `v`.
    Relleno(Box<TExpr>),
    /// `CPtr.nulo()` (F7).
    Nulo,
}

#[derive(Clone, Debug)]
pub enum TPatron {
    Comodin,
    Liga(usize),
    Lit(Lit),
    /// Del primero al último, los dos incluidos.
    Rango(i128, i128),
    Variante(usize, Vec<TPatron>),
    /// Encaja si encaja alguno. Dentro no hay `Liga`.
    Varios(Vec<TPatron>),
}

#[derive(Clone, Debug)]
pub enum TStmt {
    /// Abre un registro: de cada campo (su posición), la variable que se lo queda.
    Abre(Vec<(usize, usize)>, TExpr),
    Let(usize, TExpr),
    Asigna(TExpr, TExpr, Pos),
    Devuelve(Option<TExpr>, Pos),
    Sale(Salto),
    Expr(TExpr),
}

/// Cómo se recorre un rango: de cuántos en cuántos, y si es del último al primero.
#[derive(Clone, Debug)]
pub struct Orden {
    pub paso: Option<Box<TExpr>>,
    pub al_reves: bool,
}

#[derive(Clone, Debug)]
pub struct TBloque {
    pub stmts: Vec<TStmt>,
    pub cola: Option<Box<TExpr>>,
    pub ty: TN,
}

#[derive(Clone, Debug)]
pub struct TContrato {
    pub expr: TExpr,
    pub frase: Option<String>,
    /// La frase o, si no hay, el código del contrato: lo que dice la traza.
    pub texto: String,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct TFuncion {
    pub nombre: String,
    /// Los parámetros son los primeros locales, en orden.
    pub params: Vec<Modo>,
    pub ret: TN,
    /// `-> ref['a] T` (F3.3): devuelve algo prestado. Un `Text` se devuelve como vista; lo demás, como puntero.
    pub ret_prestado: bool,
    /// Dónde comprueba el intérprete el valor devuelto: la cola del cuerpo o, si no hay, la función.
    pub pos_ret: Pos,
    pub locales: Vec<Local>,
    pub requires: Vec<TContrato>,
    pub ensures: Vec<TContrato>,
    /// Cada `old(...)` de los ensures, en el orden en que el intérprete los guarda.
    pub olds: Vec<(u32, TExpr)>,
    /// El local `result` de los ensures.
    pub resultado: Option<usize>,
    pub cuerpo: TBloque,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct TRefinado {
    pub nombre: String,
    pub base: TN,
    pub pred: TExpr,
    pub locales: Vec<Local>,
}

/// Las variantes de una enumeración: nombre y tipos de sus campos.
pub type VariantesT = Vec<(String, Vec<TN>)>;
/// Lo mismo con el nombre de cada campo, mientras se tipa.
type VariantesN = Vec<(String, Vec<(String, TN)>)>;

#[derive(Clone, Debug)]
pub struct TPrograma {
    pub nombre: String,
    pub nivel: i128,
    pub funciones: Vec<TFuncion>,
    pub registros: Vec<(String, Vec<(String, TN)>)>,
    pub enums: Vec<(String, VariantesT)>,
    pub refinados: Vec<TRefinado>,
    /// Las funciones de los bloques `extern` (F7).
    pub externas: Vec<TExterna>,
    pub recursos: Vec<TRecurso>,
    /// Las constantes que son una `List` o un registro, por el orden en que se usan.
    pub fijas: Vec<Fija>,
    /// Las funciones que acaban llamándose a sí mismas, por su nombre en el programa: las que cuentan para R0009.
    pub recursivas: HashSet<String>,
    /// Lo que ocupa cada registro y cada enumeración, y cómo se alinea (`tam`).
    medidas: HashMap<String, (u64, u64)>,
}

/// Lo que mide la pila de un programa (`rt/src/pila.rs`). Un valor mayor no cabe nunca.
const PILA: u64 = 1 << 28;
/// Un tamaño que ya no importa cuál es: lo que ocupa más se cuenta como esto, y así no se desborda nada.
const ENORME: u64 = 1 << 40;

/// Un recurso de fuera y la función de C que lo cierra.
#[derive(Clone, Debug)]
pub struct TRecurso {
    pub nombre: String,
    pub cierre: String,
    pub lib: String,
    pub pos: Pos,
}

/// Una función de fuera: cómo se llama en Pacto y en su biblioteca, y qué cruza.
#[derive(Clone, Debug)]
pub struct TExterna {
    pub nombre: String,
    pub simbolo: String,
    pub lib: String,
    pub params: Vec<(Modo, TN)>,
    pub ret: TN,
    pub pos: Pos,
}

impl TPrograma {
    /// (tamaño, alineación) en bytes, como los calcula LLVM en x86-64, en ARM64 y en WASM (iguales para estos tipos: en WASM el
    /// puntero de una lista ocupa 4 bytes, pero las longitudes de 64 bits lo rellenan hasta 8).
    pub fn tam(&self, t: &TN) -> (u64, u64) {
        match t {
            TN::Refin(n) => self.tam(&self.refinado(n).base),
            TN::Int(i) => ((i.bits / 8) as u64, (i.bits / 8) as u64),
            TN::Float(b) => ((b / 8) as u64, (b / 8) as u64),
            TN::Bool | TN::Unit | TN::Never => (1, 1),
            TN::Text | TN::List(_) => (24, 8),
            TN::Array(a, n) => {
                let (s, al) = self.tam(a);
                ((s * n).min(ENORME), al)
            }
            TN::Key(_) => (4, 4),
            // F7 no compila para WASM: el puntero ocupa 8.
            TN::Recurso(_) | TN::CPtr(_) => (8, 8),
            TN::Rec(n) | TN::Enum(n) => self.medidas[n],
            TN::Opt(a) => self.tam_de_casos([std::slice::from_ref(&**a)]),
            TN::Res(a, b) => self.tam_de_casos([std::slice::from_ref(&**a), std::slice::from_ref(&**b)]),
            t => panic!("tamaño de {t:?}"),
        }
    }

    /// Lo mismo, de varios valores seguidos.
    pub fn tam_juntos(&self, ts: &[TN]) -> (u64, u64) {
        let (mut off, mut al) = (0u64, 1);
        for t in ts {
            let (s, a) = self.tam(t);
            off = off.next_multiple_of(a) + s;
            al = al.max(a);
        }
        (off.next_multiple_of(al).min(ENORME), al)
    }

    /// De cuántos números de 64 bits es el hueco para lo que lleva una enumeración con estos casos.
    pub fn hueco<'a>(&self, casos: impl IntoIterator<Item = &'a [TN]>) -> u64 {
        casos.into_iter().map(|f| self.tam_juntos(f).0).max().unwrap_or(0).div_ceil(8)
    }

    fn tam_de_casos<'a>(&self, casos: impl IntoIterator<Item = &'a [TN]>) -> (u64, u64) {
        let k = self.hueco(casos);
        if k == 0 { (4, 4) } else { (8 + 8 * k, 8) }
    }

    /// Apunta en `medidas` los registros y las enumeraciones que hay en `t`, cada uno después de lo que lleva.
    fn mide(&mut self, t: &TN) {
        match t {
            TN::Refin(n) => self.mide(&self.refinado(n).base.clone()),
            TN::Array(a, _) | TN::Opt(a) => self.mide(a),
            TN::Res(a, b) => {
                self.mide(a);
                self.mide(b);
            }
            TN::Rec(n) | TN::Enum(n) if !self.medidas.contains_key(n) => {
                let casos = self.casos(t);
                casos.iter().flatten().for_each(|t| self.mide(t));
                let x = if let TN::Rec(_) = t { self.tam_juntos(&casos[0]) } else { self.tam_de_casos(casos.iter().map(|f| f.as_slice())) };
                self.medidas.insert(n.clone(), x);
            }
            _ => {}
        }
    }

    /// Si es, o lleva en un `Option` o un `Result`, un registro o una enumeración que no cabe en la pila.
    fn lleva_uno_enorme(&self, t: &TN) -> bool {
        match t {
            TN::Rec(_) | TN::Enum(_) => self.tam(t).0 > PILA,
            TN::Opt(a) => self.lleva_uno_enorme(a),
            TN::Res(a, b) => self.lleva_uno_enorme(a) || self.lleva_uno_enorme(b),
            _ => false,
        }
    }

    /// Los tipos de lo que lleva un registro, o cada variante de una enumeración.
    fn casos(&self, t: &TN) -> Vec<Vec<TN>> {
        match t {
            TN::Rec(n) => vec![self.registro(n).iter().map(|(_, t)| t.clone()).collect()],
            TN::Enum(n) => self.enumeracion(n).iter().map(|(_, f)| f.clone()).collect(),
            _ => vec![],
        }
    }

    /// Si la función devuelve un puntero: un préstamo con región que no es un texto.
    pub fn devuelve_puntero(&self, f: &str) -> bool {
        self.funciones.iter().find(|t| t.nombre == f).is_some_and(|t| t.ret_prestado && self.base(&t.ret) != TN::Text)
    }

    pub fn externa(&self, n: &str) -> Option<&TExterna> {
        self.externas.iter().find(|x| x.nombre == n)
    }

    pub fn registro(&self, n: &str) -> &[(String, TN)] {
        &self.registros.iter().find(|r| r.0 == n).expect("registro").1
    }

    pub fn enumeracion(&self, n: &str) -> &[(String, Vec<TN>)] {
        &self.enums.iter().find(|r| r.0 == n).expect("enumeración").1
    }

    pub fn refinado(&self, n: &str) -> &TRefinado {
        self.refinados.iter().find(|r| r.nombre == n).expect("refinado")
    }

    pub fn funcion(&self, n: &str) -> &TFuncion {
        self.funciones.iter().find(|f| f.nombre == n).expect("función")
    }

    /// El tipo sin refinados encima.
    pub fn base(&self, t: &TN) -> TN {
        match t {
            TN::Refin(n) => self.base(&self.refinado(n).base),
            t => t.clone(),
        }
    }

    /// ¿Se copia al usarlo (como en el comprobador)?
    pub fn es_copia(&self, t: &TN) -> bool {
        match t {
            TN::Int(_) | TN::Float(_) | TN::Bool | TN::Unit | TN::Never | TN::CPtr(_) => true,
            TN::Refin(_) => self.es_copia(&self.base(t)),
            TN::Enum(n) => self.enumeracion(n).iter().all(|(_, f)| f.is_empty()),
            TN::Opt(a) => self.es_copia(a),
            TN::Res(a, b) => self.es_copia(a) && self.es_copia(b),
            _ => false,
        }
    }
}

impl TExpr {
    /// Si es una variable o una parte de una. Lo que se cambia dentro de un valor suelto no lo ve nadie después.
    pub fn es_de_variable(&self) -> bool {
        match &self.k {
            TK::Local(..) => true,
            TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..) => b.es_de_variable(),
            _ => false,
        }
    }

    /// Los bloques que lleva directamente.
    pub fn bloques(&self, f: &mut dyn FnMut(&TBloque)) {
        match &self.k {
            TK::Bloque(b) | TK::Mientras(_, b) | TK::ParaRango(_, _, _, b, _) | TK::ParRango { cuerpo: b, .. } | TK::ParaLista { cuerpo: b, .. } => f(b),
            TK::Si(_, a, b) => {
                f(a);
                if let Some(b) = b {
                    f(b);
                }
            }
            _ => {}
        }
    }

    /// Las subexpresiones directas (también las de bloques y brazos), para recorrer el árbol.
    pub fn hijos(&self, f: &mut dyn FnMut(&TExpr)) {
        let bloque = |b: &TBloque, f: &mut dyn FnMut(&TExpr)| {
            for s in &b.stmts {
                match s {
                    TStmt::Let(_, e) | TStmt::Abre(_, e) | TStmt::Expr(e) => f(e),
                    TStmt::Asigna(d, v, _) => {
                        f(d);
                        f(v);
                    }
                    TStmt::Devuelve(v, _) => {
                        if let Some(v) = v {
                            f(v);
                        }
                    }
                    TStmt::Sale(_) => {}
                }
            }
            if let Some(c) = &b.cola {
                f(c);
            }
        };
        match &self.k {
            TK::Int(_) | TK::Float(_) | TK::Str(_) | TK::Bool(_) | TK::Unit | TK::Nulo | TK::Local(..) | TK::Old(_) => {}
            TK::Lista(v) | TK::Variante(_, v) => v.iter().for_each(&mut *f),
            TK::DelFinal(_, l) => l.iter().for_each(|l| f(l)),
            TK::Bloque(b) => bloque(b, f),
            TK::No(a) | TK::Neg(a) | TK::Campo(a, _) | TK::Carga(a, ..) | TK::Copia(a) | TK::Mover(a) | TK::Ref(a) | TK::VistaDe(a) | TK::Conv(a) | TK::Prueba(a) | TK::ATexto(a) | TK::Relleno(a) => f(a),
            TK::Arit(_, a, b) | TK::Cmp(_, a, b) | TK::Y(a, b) | TK::O(a, b) | TK::Concat(a, b) | TK::Indice(a, b) => {
                f(a);
                f(b);
            }
            TK::Registro(_, cs) => cs.iter().for_each(|(_, e)| f(e)),
            TK::Llamada(_, args) | TK::Par(_, args) => args.iter().for_each(|a| f(&a.e)),
            TK::Llave { recv, args, .. } | TK::Metodo { recv, args, .. } => {
                f(recv);
                args.iter().for_each(&mut *f);
            }
            TK::Si(c, t, e) => {
                f(c);
                bloque(t, f);
                if let Some(e) = e {
                    bloque(e, f);
                }
            }
            TK::Segun { subj, brazos, .. } => {
                f(subj);
                for (_, e, c) in brazos {
                    f(e);
                    c.iter().for_each(&mut *f);
                }
            }
            TK::Mientras(c, b) => {
                f(c);
                bloque(b, f);
            }
            TK::ParaRango(_, a, b, c, o) => {
                f(a);
                f(b);
                bloque(c, f);
                o.paso.iter().for_each(|p| f(p));
            }
            TK::ParRango { desde: a, hasta: b, cuerpo: c, .. } => {
                f(a);
                f(b);
                bloque(c, f);
            }
            TK::ParaLista { lista, cuerpo, .. } => {
                f(lista);
                bloque(cuerpo, f);
            }
        }
    }

    /// Como `hijos`, para cambiarlas.
    pub fn hijos_mut(&mut self, f: &mut dyn FnMut(&mut TExpr)) {
        let bloque = |b: &mut TBloque, f: &mut dyn FnMut(&mut TExpr)| {
            for s in &mut b.stmts {
                match s {
                    TStmt::Let(_, e) | TStmt::Abre(_, e) | TStmt::Expr(e) => f(e),
                    TStmt::Asigna(d, v, _) => {
                        f(d);
                        f(v);
                    }
                    TStmt::Devuelve(v, _) => {
                        if let Some(v) = v {
                            f(v);
                        }
                    }
                    TStmt::Sale(_) => {}
                }
            }
            if let Some(c) = &mut b.cola {
                f(c);
            }
        };
        match &mut self.k {
            TK::Int(_) | TK::Float(_) | TK::Str(_) | TK::Bool(_) | TK::Unit | TK::Nulo | TK::Local(..) | TK::Old(_) => {}
            TK::Lista(v) | TK::Variante(_, v) => v.iter_mut().for_each(&mut *f),
            TK::DelFinal(_, l) => l.iter_mut().for_each(|l| f(l)),
            TK::Bloque(b) => bloque(b, f),
            TK::No(a) | TK::Neg(a) | TK::Campo(a, _) | TK::Carga(a, ..) | TK::Copia(a) | TK::Mover(a) | TK::Ref(a) | TK::VistaDe(a) | TK::Conv(a) | TK::Prueba(a) | TK::ATexto(a) | TK::Relleno(a) => f(a),
            TK::Arit(_, a, b) | TK::Cmp(_, a, b) | TK::Y(a, b) | TK::O(a, b) | TK::Concat(a, b) | TK::Indice(a, b) => {
                f(a);
                f(b);
            }
            TK::Registro(_, cs) => cs.iter_mut().for_each(|(_, e)| f(e)),
            TK::Llamada(_, args) | TK::Par(_, args) => args.iter_mut().for_each(|a| f(&mut a.e)),
            TK::Llave { recv, args, .. } | TK::Metodo { recv, args, .. } => {
                f(recv);
                args.iter_mut().for_each(&mut *f);
            }
            TK::Si(c, t, e) => {
                f(c);
                bloque(t, f);
                if let Some(e) = e {
                    bloque(e, f);
                }
            }
            TK::Segun { subj, brazos, .. } => {
                f(subj);
                for (_, e, c) in brazos {
                    f(e);
                    c.iter_mut().for_each(&mut *f);
                }
            }
            TK::Mientras(c, b) => {
                f(c);
                bloque(b, f);
            }
            TK::ParaRango(_, a, b, c, o) => {
                f(a);
                f(b);
                bloque(c, f);
                o.paso.iter_mut().for_each(|p| f(p));
            }
            TK::ParRango { desde: a, hasta: b, cuerpo: c, .. } => {
                f(a);
                f(b);
                bloque(c, f);
            }
            TK::ParaLista { lista, cuerpo, .. } => {
                f(lista);
                bloque(cuerpo, f);
            }
        }
    }

    /// Los bloques directos de la expresión.
    pub fn bloques_mut(&mut self, f: &mut dyn FnMut(&mut TBloque)) {
        match &mut self.k {
            TK::Bloque(b) | TK::Mientras(_, b) | TK::ParaRango(_, _, _, b, _) | TK::ParRango { cuerpo: b, .. } | TK::ParaLista { cuerpo: b, .. } => f(b),
            TK::Si(_, t, e) => {
                f(t);
                if let Some(e) = e {
                    f(e);
                }
            }
            _ => {}
        }
    }
}

impl TFuncion {
    /// Cada expresión de primer nivel de la función: contratos, olds y el cuerpo entero.
    pub fn cada_expr(&self, f: &mut dyn FnMut(&TExpr)) {
        for c in self.requires.iter().chain(&self.ensures) {
            f(&c.expr);
        }
        for (_, e) in &self.olds {
            f(e);
        }
        let cuerpo = TExpr { k: TK::Bloque(self.cuerpo.clone()), ty: self.cuerpo.ty.clone(), pos: self.pos };
        f(&cuerpo);
    }
}

/// Algo de cada posición. El intérprete lo mira en cada expresión, y con las cuentas de siempre se le iba en ello una quinta
/// parte del tiempo.
pub type PorPos<T> = HashMap<Pos, T, std::hash::BuildHasherDefault<MezclaPos>>;

/// Mezcla la línea, la columna y el fichero de una posición. Para lo que ha escrito alguien vale: no tiene que resistir a quien
/// busque que coincidan.
#[derive(Default)]
pub struct MezclaPos(u64);

impl std::hash::Hasher for MezclaPos {
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_u32(*x as u32);
        }
    }
    fn write_u16(&mut self, n: u16) {
        self.write_u32(n as u32);
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(5) ^ n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Lo que el intérprete, que no lleva tipos, necesita saber de una función o de una copia de una genérica, por posición:
/// así hace las mismas cuentas y las mismas comprobaciones que lo compilado.
#[derive(Default)]
pub struct Copia {
    /// Con qué entero se hace cada cuenta y cada cambio de signo.
    pub cuentas: PorPos<IntT>,
    /// Los literales que son decimales, y si son `F32`.
    pub decimales: PorPos<bool>,
    /// Cuántos elementos pone cada `Array.fill`.
    pub rellenos: PorPos<u64>,
    /// A qué copia llama cada llamada.
    pub llamadas: PorPos<String>,
    /// A qué se lleva lo que da cada expresión, en orden: a otro entero o a un tipo con condición.
    pub cambios: PorPos<std::rc::Rc<[Cambio]>>,
    /// El tipo con condición de cada sitio que cambia por dentro: tras el cambio, se vuelve a mirar.
    pub vigilados: PorPos<String>,
    /// Lo que cada llamada presta (`ref` o `mut`) a quien pide un tipo con condición: cuál de los que da, y qué tipo.
    pub prestados: PorPos<Vec<(usize, String)>>,
}

/// Los métodos que cambian aquello sobre lo que se llaman.
pub const CAMBIAN: [&str; 7] = ["push", "pop", "take", "insert", "remove", "truncate", "swap"];

/// El nombre de un tipo en el que tiene que caber un valor, y dónde se dice si no cabe.
pub struct Cambio {
    pub a: String,
    pub pos: Pos,
}

/// Las copias de cada función por su nombre (`suma[U8]`), y en `""` lo de las condiciones de los refinados.
pub fn copias(p: &TPrograma) -> HashMap<String, std::rc::Rc<Copia>> {
    /// `e` cambia por dentro: se vigilan los tipos con condición de todo lo que lo lleva y, si `propio`, el suyo.
    fn vigila(e: &TExpr, propio: bool, c: &mut Copia) {
        if !e.es_de_variable() {
            return;
        }
        if propio && let TN::Refin(n) = &e.ty {
            c.vigilados.insert(e.pos, n.clone());
        }
        if let TK::Campo(b, _) | TK::Indice(b, _) | TK::Carga(b, ..) = &e.k {
            vigila(b, true, c);
        }
    }
    fn asignaciones(b: &TBloque, c: &mut Copia) {
        for s in &b.stmts {
            if let TStmt::Asigna(d, _, _) = s {
                vigila(d, false, c);
            }
        }
    }
    fn mira(p: &TPrograma, e: &TExpr, c: &mut Copia) {
        match &e.k {
            TK::Conv(_) => {
                let (mut x, mut van) = (e, vec![]);
                while let TK::Conv(y) = &x.k {
                    // A un entero más ancho siempre se puede.
                    let ancho = matches!((&x.ty, p.base(&y.ty)), (TN::Int(a), TN::Int(b)) if IntT::comun(*a, b) == *a);
                    if !ancho {
                        van.push(Cambio { a: x.ty.nombre(), pos: x.pos });
                    }
                    x = y;
                }
                mira(p, x, c);
                if van.is_empty() {
                    return;
                }
                van.reverse();
                c.cambios.insert(x.pos, van.into());
                return;
            }
            TK::Arit(..) | TK::Neg(_) => if let TN::Int(t) = p.base(&e.ty) {
                c.cuentas.insert(e.pos, t);
            },
            TK::Metodo { nombre, .. } if nombre == "abs" => if let TN::Int(t) = e.ty {
                c.cuentas.insert(e.pos, t);
            },
            TK::Float(_) => {
                c.decimales.insert(e.pos, p.base(&e.ty) == TN::Float(32));
            }
            TK::Llamada(n, args) => {
                c.llamadas.insert(e.pos, n.clone());
                let suya = p.funciones.iter().find(|f| f.nombre == *n);
                for (k, a) in args.iter().enumerate().filter(|x| x.1.modo != Modo::Own) {
                    let pide = suya.map(|f| &f.locales[k].ty);
                    if let Some(TN::Refin(t)) = pide.filter(|t| **t != a.e.ty) {
                        c.prestados.entry(e.pos).or_default().push((k, t.clone()));
                    }
                    if a.modo == Modo::Mut {
                        vigila(&a.e, pide != Some(&a.e.ty), c);
                    }
                }
            }
            TK::Metodo { nombre, recv, .. } if CAMBIAN.contains(&nombre.as_str()) => vigila(recv, true, c),
            TK::Relleno(_) => if let TN::Array(_, n) = e.ty {
                c.rellenos.insert(e.pos, n);
            },
            _ => {}
        }
        e.bloques(&mut |b| asignaciones(b, c));
        e.hijos(&mut |h| mira(p, h, c));
    }
    let mut m = HashMap::new();
    for f in &p.funciones {
        let mut c = Copia::default();
        asignaciones(&f.cuerpo, &mut c);
        f.cada_expr(&mut |e| mira(p, e, &mut c));
        m.insert(f.nombre.clone(), std::rc::Rc::new(c));
    }
    let mut c = Copia::default();
    for r in &p.refinados {
        mira(p, &r.pred, &mut c);
    }
    m.insert(String::new(), std::rc::Rc::new(c));
    m
}

// ---------------------------------------------------------------------------------------------------------------

struct Tipador<'p> {
    registros: HashMap<String, &'p Registro>,
    enums: HashMap<String, VariantesN>,
    /// Las enumeraciones genéricas (F8); en `enums` están solo sus nombres.
    enums_gen: HashMap<String, &'p Enumeracion>,
    /// Lo que es cada parámetro de tipo en la copia que se está haciendo.
    sub: Sub,
    /// Los parámetros de esa función, en su orden.
    params: Vec<String>,
    /// Cuántas veces ha salido algo mal, también las que no se dicen por estar ya dichas.
    fallos: usize,
    /// Las copias de registros y enumeraciones: `Par[U64, Text]` → (`Par`, [U64, Text]). Se apuntan al nombrarlas.
    copias: RefCell<BTreeMap<String, (String, Vec<TN>)>>,
    /// Las copias de funciones pedidas, y las que faltan por hacer.
    pedidas: HashSet<String>,
    pendientes: VecDeque<(String, &'p Funcion, Sub)>,
    /// La función que se mira, si no es la condición de un tipo, y todas las llamadas.
    esta: Option<String>,
    llaman: HashSet<(Option<String>, String)>,
    refinados: HashMap<String, &'p Refinado>,
    fns: HashMap<String, &'p Funcion>,
    recursos: HashMap<String, String>,
    errores: Vec<Diag>,
    locales: Vec<Local>,
    ambitos: Vec<HashMap<String, usize>>,
    /// La variable de un `for mut` o de un `let v = mut lugar` es otro nombre de un lugar.
    otros: HashMap<usize, TExpr>,
    /// Si la función tiene algún `T: Num`.
    con_num: bool,
    ret: TN,
    ret_prestado: bool,
    olds: Vec<(u32, TExpr)>,
    /// Los `if` y `match` cuyo valor no se usa.
    descartados: HashSet<Pos>,
    /// El `let` sin tipo que se mira: dónde está lo que vale, y cómo empieza, para decir cómo se le pone.
    nace: Option<(Pos, String)>,
    /// Los brazos abiertos de un `match` sobre algo propio, y si se lo quedan: uno se lo queda si entrega algo de lo que liga.
    /// Las variables que ligan, cada una con su brazo.
    abiertos: Vec<bool>,
    /// El tipo que se le pasa a la expresión que viene es solo una pista, para los números escritos: no se convierte a él. El otro
    /// lado de una cuenta, otro caso de un `match` u otro elemento de una lista.
    pista: bool,
    /// Lo que se tipa va al lado de un `==`: si es un `Some(x)`, `x` conserva su tipo.
    compara: bool,
    sacan: HashMap<usize, usize>,
    fijas: Vec<Fija>,
}

/// Lo que es cada parámetro de tipo (F8).
type Sub = HashMap<String, TN>;

/// Tope de las copias de genéricos: una función que se llama a sí misma con un tipo cada vez mayor no acabaría.
const MAX_COPIAS: usize = 4096;
const MAX_ANIDADOS: usize = 64;

/// ¿Es un valor que no fija su tipo (un literal, `None`, una lista vacía o algo hecho solo de ellos)? Se tipa después
/// que los demás, cuando ya se sabe qué se espera.
fn es_debil(e: &Expr) -> bool {
    match &e.k {
        ExprK::Var(n) => n == "None",
        ExprK::List(v) => v.iter().all(es_debil),
        ExprK::RecordLit { campos, .. } => campos.iter().all(|c| es_debil(&c.1)),
        ExprK::Call { args, .. } => args.iter().all(|a| a.modo == Modo::Own && es_debil(&a.expr)),
        ExprK::Method { recv, nombre, .. } if nombre == LLENA => es_debil(recv),
        // `Arbol.Hoja(3)` y `Arbol.Vacio`: lo que cuelga de un nombre de tipo.
        ExprK::Method { recv, args, .. } => matches!(&recv.k, ExprK::Var(_)) && !args.is_empty() && args.iter().all(|a| es_debil(&a.expr)),
        ExprK::Field { base, .. } => matches!(&base.k, ExprK::Var(_)),
        // Lo que vale un bloque, un `if` o un `match` lo dice su final.
        ExprK::Block(b) => bloque_debil(b),
        ExprK::If { then, els: Some(els), .. } => bloque_debil(then) && bloque_debil(els),
        ExprK::Match { brazos, .. } => brazos.iter().all(|b| es_debil(&b.cuerpo)),
        ExprK::Bin { izq, der, .. } if es_lista_escrita(e) => es_debil(izq) && es_debil(der),
        _ => es_literal(e),
    }
}

fn bloque_debil(b: &Bloque) -> bool {
    if let Some(c) = b.lleva() {
        return es_debil(c.valor);
    }
    b.cola.as_ref().is_some_and(|c| es_debil(c))
}

/// `f[U64, Text]` → `f`: el nombre de una copia sin sus tipos.
pub fn sin_tipos(n: &str) -> &str {
    n.split('[').next().unwrap_or(n)
}

fn nombre_copia(base: &str, args: &[TN]) -> String {
    let a: Vec<String> = args.iter().map(|t| t.nombre()).collect();
    format!("{base}[{}]", a.join(", "))
}

/// ¿Es un número escrito, con su menos o sin él, una cuenta de ellos o algo que acaba en uno, y alguno se sale de un tipo entero?
fn no_cabe(e: &Expr, tipo: &TN) -> bool {
    let TN::Int(t) = tipo else { return false };
    let n = match &e.k {
        ExprK::Int(n) => *n,
        ExprK::Unary { op: "-", expr } => match &expr.k {
            ExprK::Int(n) => -*n,
            _ => return false,
        },
        ExprK::Bin { izq, der, .. } => return es_literal(e) && (no_cabe(izq, tipo) || no_cabe(der, tipo)),
        ExprK::Block(b) => return bloque_no_cabe(b, tipo),
        ExprK::If { then, els: Some(els), .. } => return bloque_no_cabe(then, tipo) || bloque_no_cabe(els, tipo),
        ExprK::Match { brazos, .. } => return brazos.iter().any(|b| no_cabe(&b.cuerpo, tipo)),
        _ => return false,
    };
    let (menor, mayor) = t.rango();
    n < menor || n > mayor
}

fn bloque_no_cabe(b: &Bloque, tipo: &TN) -> bool {
    b.cola.as_ref().is_some_and(|c| no_cabe(c, tipo))
}

/// ¿Es un literal entero (o una cuenta solo de literales)? Toma su tipo del otro lado o del contexto.
fn es_literal(e: &Expr) -> bool {
    match &e.k {
        // El que no cabe en I64 es U64.
        ExprK::Int(n) => *n <= i64::MAX as i128,
        ExprK::Float(_) => true,
        ExprK::Unary { op: "-", expr } if es_el_menor(expr) => true,
        ExprK::Unary { op: "-" | "~", expr } => es_literal(expr),
        ExprK::Bin { op, izq, der } => ARIT.contains(&op.as_str()) && es_literal(izq) && es_literal(der),
        ExprK::Block(b) => bloque_literal(b),
        ExprK::If { then, els: Some(els), .. } => bloque_literal(then) && bloque_literal(els),
        ExprK::Match { brazos, .. } => brazos.iter().all(|b| es_literal(&b.cuerpo)),
        _ => false,
    }
}

fn bloque_literal(b: &Bloque) -> bool {
    b.stmts.is_empty() && b.cola.as_ref().is_some_and(|c| es_literal(c))
}

/// Lo que una expresión calla de su tipo: 0, nada; 1, es de literales (`0.5`, `[0.5]`, `Some(0.5)`) y otro puede decir si
/// es F32; 2, le falta (`None`, `[]`). Entre varias que dan el mismo tipo, lo dice la que menos calla.
fn calla(e: &Expr) -> u8 {
    match &e.k {
        ExprK::Var(n) if n == "None" => 2,
        ExprK::List(v) => v.iter().map(calla).min().unwrap_or(2),
        ExprK::Method { recv, nombre, .. } if nombre == LLENA => calla(recv),
        ExprK::Call { callee, args } if matches!(&callee.k, ExprK::Var(n) if matches!(n.as_str(), "Some" | "Ok" | "Err")) => {
            args.iter().map(|a| calla(&a.expr)).max().unwrap_or(0)
        }
        ExprK::Block(b) => bloque_calla(b),
        ExprK::If { then, els: Some(els), .. } => bloque_calla(then).min(bloque_calla(els)),
        ExprK::Match { brazos, .. } => brazos.iter().map(|b| calla(&b.cuerpo)).min().unwrap_or(0),
        ExprK::Bin { izq, der, .. } if es_lista_escrita(e) => calla(izq).min(calla(der)),
        _ => es_literal(e) as u8,
    }
}

fn bloque_calla(b: &Bloque) -> u8 {
    if let Some(c) = b.lleva() {
        return calla(c.valor);
    }
    if b.stmts.is_empty() { b.cola.as_ref().map_or(0, |c| calla(c)) } else { 0 }
}

/// ¿Toma su tipo del otro lado de una cuenta? Un literal, o uno desplazado (`1 << n`: cuántos bits no pone el tipo).
fn toma_tipo(e: &Expr) -> bool {
    match &e.k {
        ExprK::Unary { op: "-" | "~", expr } => toma_tipo(expr),
        ExprK::Bin { op, izq, .. } if op == "<<" || op == ">>" => toma_tipo(izq),
        ExprK::Bin { op, izq, der } => ARIT.contains(&op.as_str()) && toma_tipo(izq) && toma_tipo(der),
        _ => es_literal(e),
    }
}

/// ¿Pone el tipo de la cuenta el lado derecho? Así `(1 << n) + x` se hace en el tipo de `x`, como `x + (1 << n)`, y
/// `[1, 2] + l`, en el de `l`.
pub(crate) fn manda_derecho(izq: &Expr, der: &Expr) -> bool {
    toma_tipo(izq) && !toma_tipo(der) || es_lista_escrita(izq) && !es_lista_escrita(der) || calla(izq) > calla(der)
}

/// ¿Es una lista escrita entre `[ ]`, o una suma solo de ellas? Toma su tipo del otro lado o del sitio donde va.
pub(crate) fn es_lista_escrita(e: &Expr) -> bool {
    match &e.k {
        ExprK::List(_) => true,
        ExprK::Block(b) => b.cada().is_some(),
        ExprK::Method { nombre, .. } => nombre == LLENA,
        ExprK::Bin { op, izq, der } => op == "+" && es_lista_escrita(izq) && es_lista_escrita(der),
        _ => false,
    }
}

/// La variable de la que cuelga un lugar (`a.b[i]` → `a`).
fn raiz(e: &Expr) -> Option<&str> {
    match &e.k {
        ExprK::Var(n) => Some(n),
        ExprK::Field { base, .. } | ExprK::Index { base, .. } => raiz(base),
        _ => None,
    }
}

/// ¿Cambia algo de este código el lugar `n` (asignar, push/pop o prestarlo con mut)? Por lo seguro: sí si duda.
fn muta(e: &Expr, n: &Expr) -> bool {
    let en = |x: &Expr| raiz(x).is_some_and(|r| raiz(n) == Some(r)) && !crate::Comprobador::separados(x, n);
    let en_bloque = |b: &Bloque| {
        b.stmts.iter().any(|s| match s {
            Stmt::Let { valor, .. } | Stmt::Abre { valor, .. } => muta(valor, n),
            Stmt::Alias { lugar, .. } => en(lugar) || muta(lugar, n),
            Stmt::Assign { destino, valor, .. } => en(destino) || muta(destino, n) || muta(valor, n),
            Stmt::Return { valor, .. } => valor.as_ref().is_some_and(|v| muta(v, n)),
            Stmt::Sale { .. } => false,
            Stmt::Expr { expr, .. } => muta(expr, n),
        }) || b.cola.as_ref().is_some_and(|c| muta(c, n))
    };
    let args = |a: &[Arg]| a.iter().any(|a| (a.modo == Modo::Mut && en(&a.expr)) || muta(&a.expr, n));
    match &e.k {
        ExprK::Method { recv, nombre, args: a } => {
            (CAMBIAN.contains(&nombre.as_str()) && en(recv)) || muta(recv, n) || args(a)
        }
        ExprK::Call { callee, args: a } => muta(callee, n) || args(a),
        ExprK::Unary { op: "mut", expr } => en(expr) || muta(expr, n),
        ExprK::Old { expr, .. } | ExprK::Ref(expr) | ExprK::Unary { expr, .. } | ExprK::Try(expr) | ExprK::Field { base: expr, .. } => muta(expr, n),
        ExprK::Bin { izq, der, .. } | ExprK::Index { base: izq, idx: der } => muta(izq, n) || muta(der, n),
        ExprK::List(v) => v.iter().any(|x| muta(x, n)),
        ExprK::RecordLit { campos, .. } => campos.iter().any(|(_, x, _)| muta(x, n)),
        ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => en_bloque(b),
        ExprK::If { cond, then, els } => muta(cond, n) || en_bloque(then) || els.as_ref().is_some_and(en_bloque),
        ExprK::Match { subj, brazos } => muta(subj, n) || brazos.iter().any(|b| b.si.as_ref().is_some_and(|c| muta(c, n)) || muta(&b.cuerpo, n)),
        ExprK::While { cond, cuerpo } => muta(cond, n) || en_bloque(cuerpo),
        ExprK::For { cambia, inicio, fin, paso, cuerpo, .. } => (*cambia && en(inicio)) || muta(inicio, n) || fin.iter().chain(paso).any(|x| muta(x, n)) || en_bloque(cuerpo),
        _ => false,
    }
}

/// Las variables que liga un patrón.
fn ligadas(p: &TPatron, f: &mut dyn FnMut(usize)) {
    match p {
        TPatron::Liga(i) => f(*i),
        TPatron::Variante(_, s) => s.iter().for_each(|x| ligadas(x, f)),
        _ => {}
    }
}

/// Si un lugar pasa por un índice (`l[i].campo`).
fn tiene_indice(t: &TExpr) -> bool {
    match &t.k {
        TK::Indice(..) => true,
        TK::Campo(b, _) | TK::Carga(b, ..) => tiene_indice(b),
        _ => false,
    }
}

fn opt(t: TN) -> TN {
    TN::Opt(Box::new(t))
}

fn res(a: TN, b: TN) -> TN {
    TN::Res(Box::new(a), Box::new(b))
}

fn lista(t: TN) -> TN {
    TN::List(Box::new(t))
}

fn caja(e: TExpr) -> Box<TExpr> {
    Box::new(e)
}

impl<'p> Tipador<'p> {
    fn tn(&self, t: &Tipo) -> TN {
        self.tn_con(t, &self.sub)
    }

    /// Los parámetros de un registro o una enumeración genéricos.
    fn params_de(&self, n: &str) -> &'p [(String, Pos)] {
        self.registros.get(n).map(|r| r.tipos.as_slice()).or_else(|| self.enums_gen.get(n).map(|e| e.tipos.as_slice())).unwrap_or(&[])
    }

    /// El tipo de una copia, que queda apuntada para sacarla al final.
    fn copia_de(&self, base: &str, args: Vec<TN>) -> TN {
        let n = nombre_copia(base, &args);
        if !n.contains('?') {
            self.copias.borrow_mut().entry(n.clone()).or_insert_with(|| (base.into(), args));
        } else {
            self.copias.borrow_mut().insert(n.clone(), (base.into(), args));
        }
        if self.registros.contains_key(base) { TN::Rec(n) } else { TN::Enum(n) }
    }

    /// `Par[U64, Text]` → A es U64 y B, Text. Vacío si el tipo no es una copia.
    fn sub_de(&self, n: &str) -> Sub {
        let c = self.copias.borrow();
        let Some((base, args)) = c.get(n) else { return Sub::new() };
        self.params_de(base).iter().map(|p| p.0.clone()).zip(args.iter().cloned()).collect()
    }

    /// Los campos de un registro, con sus tipos ya concretos.
    fn campos_de(&self, n: &str) -> Vec<(String, TN)> {
        let sub = self.sub_de(n);
        self.registros[sin_tipos(n)].campos.iter().map(|c| (c.nombre.clone(), self.tn_con(&c.tipo, &sub))).collect()
    }

    /// Las variantes de una enumeración, con los tipos de sus campos ya concretos.
    fn variantes_de(&self, n: &str) -> VariantesN {
        let Some(e) = self.enums_gen.get(sin_tipos(n)) else { return self.enums[n].clone() };
        let sub = self.sub_de(n);
        e.variantes.iter().map(|v| (v.nombre.clone(), v.campos.iter().map(|c| (c.nombre.clone(), self.tn_con(&c.tipo, &sub))).collect())).collect()
    }

    /// Apunta en `sol` lo que dice un valor de tipo `t` de los parámetros que hay en `pat`.
    fn casar(&self, pat: &Tipo, t: &TN, params: &[(String, Pos)], sol: &mut Sub) {
        if pat.args.is_empty() {
            if params.iter().any(|p| p.0 == pat.nombre) && *t != TN::Never {
                let nuevo = match sol.get(&pat.nombre) {
                    Some(v) if !v.tiene_desconocido() || *v != TN::Desconocido && t.tiene_desconocido() => return,
                    _ => t.clone(),
                };
                sol.insert(pat.nombre.clone(), nuevo);
            }
            return;
        }
        let dentro: Vec<TN> = match self.base(t) {
            TN::List(a) if pat.nombre == "List" => vec![*a],
            TN::Array(a, n) if pat.nombre == "Array" => vec![*a, if n == 0 { TN::Desconocido } else { TN::Tam(n) }],
            TN::Opt(a) if pat.nombre == "Option" => vec![*a],
            TN::Res(a, b) if pat.nombre == "Result" => vec![*a, *b],
            TN::Rec(n) | TN::Enum(n) => match self.copias.borrow().get(&n) {
                Some((b, args)) if *b == pat.nombre => args.clone(),
                _ => return,
            },
            _ => return,
        };
        for (p, x) in pat.args.iter().zip(&dentro) {
            self.casar(p, x, params, sol);
        }
    }

    /// Tipa los valores que van a los sitios `pats` de un genérico, deduciendo sus parámetros: primero los que dicen su
    /// tipo; luego lo que se espera (`casa_esp`), y al final los literales y los vacíos. A los primeros, lo que se espera
    /// les dice lo que callen: el `8` de `Par { a: n, b: 8 }`. `pos_conv`: dónde falla una conversión, si no es en el
    /// propio valor.
    fn valores_genericos(&mut self, exprs: &[&Expr], pats: &[(Modo, &Tipo)], params: &[(String, Pos)], sol: &mut Sub,
                         pos_conv: Option<Pos>, casa_esp: &dyn Fn(&Self, &mut Sub)) -> Vec<TExpr> {
        let mut out: Vec<Option<TExpr>> = exprs.iter().map(|_| None).collect();
        let mut pista = Sub::new();
        casa_esp(self, &mut pista);
        for debiles in [false, true] {
            if debiles {
                casa_esp(self, sol);
            }
            for (i, (e, (modo, pat))) in exprs.iter().zip(pats).enumerate() {
                if es_debil(e) != debiles {
                    continue;
                }
                let mut con = self.con_huecos(params, sol);
                for (p, t) in &pista {
                    if con[p].tiene_desconocido() {
                        con.insert(p.clone(), t.clone());
                    }
                }
                let quiere = self.tn_con(pat, &con);
                let x = if *modo == Modo::Own {
                    self.expr(e, if quiere != TN::Desconocido { Some(&quiere) } else { None }, true, false)
                } else {
                    self.prestado(e, &quiere)
                };
                self.casar(pat, &x.ty, params, sol);
                out[i] = Some(x);
            }
        }
        let con = self.con_huecos(params, sol);
        out.into_iter().flatten().zip(pats).map(|(x, (modo, pat))| {
            let pt = self.tn_con(pat, &con);
            let pos = x.pos;
            if *modo == Modo::Own {
                return self.coercer(x, &pt, pos_conv.unwrap_or(pos));
            }
            if self.base(&x.ty) != self.base(&pt) {
                self.e0901(pos, format!("no puedo prestar {} donde se pide {}: usa el mismo tipo", x.ty.nombre(), pt.nombre()));
            }
            x
        }).collect()
    }

    /// Lo que se presta. Una variable, o una parte de ella, tal cual; algo recién hecho, del tipo que se pide, como si antes
    /// se guardara en una variable.
    fn prestado(&mut self, e: &Expr, pide: &TN) -> TExpr {
        if raiz(e).is_some_and(|n| self.buscar(n).is_some()) || matches!(e.escrito().k, ExprK::Str(_)) || e.es_fija() {
            return self.expr(e, None, false, false);
        }
        let pide = self.base(pide);
        let trozo = matches!(e.k, ExprK::Field { .. } | ExprK::Index { .. });
        let x = self.expr(e, if pide == TN::Desconocido { None } else { Some(&pide) }, !trozo, false);
        // El tamaño que no se sabe, el de `[N: Size]`, lo dice lo que se presta.
        let sin_cerrar = pide.tiene_desconocido() || matches!(pide, TN::Array(_, 0));
        if !sin_cerrar && self.base(&x.ty) != pide {
            return self.coercer(x, &pide, e.pos);
        }
        // `Poco(p)` con un `p` que ya es `Poco` es `p`: su copia, no ella.
        if matches!(x.k, TK::Local(..) | TK::Campo(..) | TK::Indice(..) | TK::Carga(..)) && self.es_copia(&x.ty) {
            return TExpr { ty: x.ty.clone(), pos: x.pos, k: TK::Conv(caja(x)) };
        }
        x
    }

    fn con_huecos(&self, params: &[(String, Pos)], sol: &Sub) -> Sub {
        params.iter().map(|p| (p.0.clone(), sol.get(&p.0).cloned().unwrap_or(TN::Desconocido))).collect()
    }

    /// Una copia de una función: la pide si es la primera vez y da su nombre.
    fn pedir_copia(&mut self, f: &'p Funcion, sol: Sub, pos: Pos) -> String {
        let args: Vec<TN> = f.tipos.iter().map(|p| sol[&p.0].clone()).collect();
        let n = nombre_copia(&f.nombre, &args);
        if n.contains('?') || self.pedidas.contains(&n) {
            return n;
        }
        if self.sin_fin(&n, self.pedidas.len()) {
            self.e1403(&f.nombre, pos);
            return n;
        }
        self.pedidas.insert(n.clone());
        self.pendientes.push_back((n.clone(), f, sol));
        n
    }

    /// Las copias que se han pedido, que al tiparse pueden pedir otras.
    fn copias_pedidas(&mut self) -> Vec<TFuncion> {
        let mut da = vec![];
        while let Some((n, f, sub)) = self.pendientes.pop_front() {
            self.sub = sub;
            self.params = f.tipos.iter().map(|p| p.0.clone()).collect();
            let mut tf = self.funcion(f);
            tf.nombre = n;
            da.push(tf);
        }
        self.sub = Sub::new();
        self.params.clear();
        da
    }

    /// Las genéricas que nadie llama no hacen copias, pero sus errores se dicen igual: se miran con unos tipos cualesquiera, y
    /// de eso no queda nada en el programa.
    fn las_que_nadie_llama(&mut self, p: &'p Programa) {
        let copias = self.copias.borrow().clone();
        for it in &p.items {
            let Item::Fn(f) = it else { continue };
            let suya = format!("{}[", f.nombre);
            if f.tipos.is_empty() || self.pedidas.iter().any(|n| n.starts_with(&suya)) {
                continue;
            }
            let sol = f.tipos.iter().map(|(p, _)| {
                let t = if f.tamanos.contains(p) {
                    TN::Tam(2)
                } else if f.se_copian.contains(p) {
                    TN::Int(IntT { con_signo: true, bits: 16 })
                } else {
                    TN::Text
                };
                (p.clone(), t)
            }).collect();
            self.pedir_copia(f, sol, f.pos);
            self.copias_pedidas();
        }
        self.copias = RefCell::new(copias);
    }

    fn sin_fin(&self, n: &str, cuantas: usize) -> bool {
        let mut hondo = 0usize;
        let mut max = 0;
        for c in n.chars() {
            match c {
                '[' => hondo += 1,
                ']' => hondo = hondo.saturating_sub(1),
                _ => {}
            }
            max = max.max(hondo);
        }
        cuantas >= MAX_COPIAS || max > MAX_ANIDADOS || n.len() > 1 << 16
    }

    fn e1403(&mut self, n: &str, pos: Pos) {
        if !self.errores.iter().any(|d| d.codigo == "E1403") {
            self.errores.push(Diag::nuevo("E1403", "copias_sin_fin",
                format!("'{n}' se usa a sí mismo con un tipo cada vez mayor: harían falta infinitas copias"), pos)
                .con(vec![Arreglo::nuevo("mismo_tipo", "úsalo dentro con los mismos parámetros con los que se declara")]));
        }
    }

    fn tn_con(&self, t: &Tipo, sub: &Sub) -> TN {
        if t.args.is_empty() && let Some(x) = sub.get(&t.nombre) {
            return x.clone();
        }
        let a = |i: usize| t.args.get(i).map(|x| self.tn_con(x, sub)).unwrap_or(TN::Desconocido);
        if !self.params_de(&t.nombre).is_empty() {
            return self.copia_de(&t.nombre, (0..t.args.len()).map(a).collect());
        }
        match t.nombre.as_str() {
            "Bool" => TN::Bool,
            "Text" => TN::Text,
            "()" => TN::Unit,
            "List" => lista(a(0)),
            "Array" => {
                let n = t.args.get(1).and_then(|n| match sub.get(&n.nombre) {
                    Some(TN::Tam(v)) => Some(*v),
                    _ => n.nombre.parse().ok(),
                });
                TN::Array(Box::new(a(0)), n.unwrap_or(0))
            }
            "Option" => opt(a(0)),
            "Result" => res(a(0), a(1)),
            "Key" => TN::Key(t.args.first().map(|k| k.nombre.clone()).unwrap_or_default()),
            "F32" => TN::Float(32),
            "F64" => TN::Float(64),
            "CPtr" => TN::CPtr(Box::new(a(0))),
            n if self.recursos.contains_key(n) => TN::Recurso(n.into()),
            n => match IntT::de_nombre(n) {
                Some(i) => TN::Int(i),
                None if self.registros.contains_key(n) => TN::Rec(n.into()),
                None if self.enums.contains_key(n) => TN::Enum(n.into()),
                None if self.refinados.contains_key(n) => TN::Refin(n.into()),
                None => TN::Desconocido,
            },
        }
    }

    fn tn_de_ty(&self, t: &T) -> TN {
        let Some(t) = t else { return TN::Desconocido };
        let a = |i: usize| self.tn_de_ty(t.args.get(i).unwrap_or(&None));
        match t.name.as_str() {
            "List" => lista(a(0)),
            "Array" => TN::Array(Box::new(a(0)), t.args.get(1).cloned().flatten().and_then(|n| n.name.parse().ok()).unwrap_or(0)),
            "Option" => opt(a(0)),
            "Result" => res(a(0), a(1)),
            "Key" => TN::Key(t.args.first().cloned().flatten().map(|k: Ty| k.name).unwrap_or_default()),
            "Bool" => TN::Bool,
            "Text" => TN::Text,
            "()" => TN::Unit,
            "F32" => TN::Float(32),
            "F64" | "FloatLit" => TN::Float(64),
            "CPtr" => TN::CPtr(Box::new(a(0))),
            n if self.recursos.contains_key(n) => TN::Recurso(n.into()),
            n => match IntT::de_nombre(n) {
                Some(i) => TN::Int(i),
                None if self.enums.contains_key(n) => TN::Enum(n.into()),
                None if self.registros.contains_key(n) => TN::Rec(n.into()),
                None => TN::Refin(n.into()),
            },
        }
    }

    fn base(&self, t: &TN) -> TN {
        match t {
            TN::Refin(n) => match self.refinados.get(n) {
                Some(r) => self.base(&self.tn(&r.base)),
                None => TN::Desconocido,
            },
            t => t.clone(),
        }
    }

    fn es_copia(&self, t: &TN) -> bool {
        match t {
            TN::Int(_) | TN::Float(_) | TN::Bool | TN::Unit | TN::Never | TN::Desconocido | TN::CPtr(_) => true,
            TN::Refin(_) => self.es_copia(&self.base(t)),
            TN::Enum(n) => self.variantes_de(n).iter().all(|(_, f)| f.is_empty()),
            TN::Opt(a) => self.es_copia(a),
            TN::Res(a, b) => self.es_copia(a) && self.es_copia(b),
            _ => false,
        }
    }

    /// ¿Hay que soltar algo de lo que lleva dentro? Una lista, si sus elementos llevan algo.
    fn lleva_memoria(&self, t: &TN) -> bool {
        // `vistos`: los registros y las enumeraciones ya mirados, que no hay que mirar otra vez.
        fn suelta(c: &Tipador, t: &TN, vistos: &mut HashSet<String>) -> bool {
            match t {
                TN::Text | TN::List(_) | TN::Recurso(_) => true,
                TN::Refin(_) => suelta(c, &c.base(t), vistos),
                TN::Opt(a) => suelta(c, a, vistos),
                TN::Res(a, b) => suelta(c, a, vistos) || suelta(c, b, vistos),
                TN::Rec(n) => vistos.insert(n.clone()) && c.campos_de(n).iter().any(|(_, t)| suelta(c, t, vistos)),
                TN::Enum(n) => vistos.insert(n.clone()) && c.variantes_de(n).iter().any(|(_, f)| f.iter().any(|(_, t)| suelta(c, t, vistos))),
                _ => false,
            }
        }
        suelta(self, if let TN::List(a) = t { a } else { t }, &mut HashSet::new())
    }

    /// En una copia de una genérica, el mensaje dice también qué es cada parámetro del que habla.
    fn e0901(&mut self, pos: Pos, msg: String) {
        self.sin_tipo(pos, msg, "Tipo");
    }

    /// `tipo`: lo que se sabe de él.
    fn sin_tipo(&mut self, pos: Pos, mut msg: String, tipo: &str) {
        let son: Vec<String> = self.params.iter().filter_map(|p| {
            let t = self.sub.get(p).filter(|t| !matches!(t, TN::Tam(_)))?.nombre();
            msg.contains(&t).then(|| format!("{p} es {t}"))
        }).collect();
        if !son.is_empty() {
            msg += &format!(" (aquí, {})", son.join(" y "));
        }
        let como = match &self.nace {
            Some((p, suyo)) if *p == pos => format!("escribe el tipo: let {suyo}: {} = …;", tipo.replace('?', "…")),
            _ => "escribe el tipo: let nombre: Tipo = ...".into(),
        };
        let arreglo = Arreglo::nuevo("anotar_tipo", como);
        self.mal(Diag::nuevo("E0901", "tipo_sin_resolver", msg, pos).con(vec![arreglo]));
    }

    /// Un error, una vez en cada sitio.
    fn mal(&mut self, d: Diag) {
        self.fallos += 1;
        if self.errores.iter().all(|x| x.pos != d.pos) {
            self.errores.push(d);
        }
    }

    /// Un número entero escrito: toma el tipo que se pide o, si nada lo dice, es `I64`, o `U64` si no cabe. E0707 si no cabe en
    /// el que toma. `n` es el número y `vale`, el mismo con su menos: -128 cabe en un I8, y 128 no.
    fn entero(&mut self, n: i128, vale: i128, esp: Option<&TN>, pos: Pos, donde: Pos) -> TExpr {
        let t = match esp.map(|t| self.base(t)) {
            Some(TN::Int(i)) => i,
            // Un literal en una genérica con `T: Num`, en su copia para decimales.
            Some(TN::Float(b)) => return self.mk(TK::Float(n as f64), TN::Float(b), pos),
            _ => IntT { bits: 64, con_signo: n <= i64::MAX as i128 },
        };
        let cabe = |t: &IntT, n: i128| (t.rango().0..=t.rango().1).contains(&n);
        if !cabe(&t, vale) {
            // Uno más ancho, en el que quepa también lo que ya cabía. No lo hay para un U64 y un número negativo.
            let con_signo = t.con_signo || vale < 0;
            let otros = [(16, con_signo), (32, con_signo), (64, con_signo), (64, false)].map(|(bits, con_signo)| IntT { bits, con_signo });
            let otro = otros.into_iter().find(|o| cabe(o, vale) && cabe(o, t.rango().1)).or(Some(I64).filter(|o| cabe(o, vale)));
            let arreglo = otro.map(|t| Arreglo::nuevo("ensanchar", format!("usa un tipo en el que quepa: {}", t.nombre())));
            self.mal(Diag::nuevo("E0707", "tipos_incompatibles", no_cabe_en(vale, &t.nombre()), donde).con(arreglo.into_iter().collect()));
        }
        self.mk(TK::Int(n), TN::Int(t), pos)
    }

    fn declarar(&mut self, nombre: &str, ty: TN, mutable: bool, clase: Clase, pos: Pos) -> usize {
        self.locales.push(Local { nombre: nombre.into(), ty, mutable, clase, fija: None, pos });
        let id = self.locales.len() - 1;
        self.ambitos.last_mut().unwrap().insert(nombre.into(), id);
        id
    }

    /// Lo que vale una constante de tipo `ty`, o una parte de ella. E0707 si un entero no cabe en el suyo.
    fn fijo(&mut self, e: &Expr, ty: &TN) -> Fijo {
        let e = e.escrito();
        match (&e.k, ty) {
            (ExprK::Int(n), _) => {
                self.entero(*n, *n, Some(ty), e.pos, e.pos);
                Fijo::Int(*n)
            }
            (ExprK::Unary { expr, .. }, _) if let ExprK::Int(n) = expr.k => {
                self.entero(n, -n, Some(ty), expr.pos, e.pos);
                Fijo::Int(-n)
            }
            (ExprK::Float(x), TN::Float(32)) => Fijo::Float(*x as f32 as f64),
            (ExprK::Float(x), _) => Fijo::Float(*x),
            (ExprK::Str(s), _) => Fijo::Texto(s.clone()),
            (ExprK::Bool(b), _) => Fijo::Bool(*b),
            (ExprK::Unary { expr, .. }, _) => match self.fijo(expr, ty) {
                Fijo::Float(x) => Fijo::Float(-x),
                x => x,
            },
            (ExprK::List(v), TN::List(el) | TN::Array(el, _)) => Fijo::Lista(v.iter().map(|x| self.fijo(x, el)).collect()),
            (ExprK::RecordLit { nombre, campos }, _) => Fijo::Registro(self.registros[nombre].campos.iter().map(|c| {
                let (_, x, _) = campos.iter().find(|x| x.0 == c.nombre).expect("todos los campos");
                let t = self.tn(&c.tipo);
                self.fijo(x, &t)
            }).collect()),
            (ExprK::Field { nombre, .. }, TN::Enum(n)) => Fijo::Caso(self.enums[n].iter().position(|v| v.0 == *nombre).expect("uno de sus casos"), vec![]),
            (ExprK::Var(_), _) => Fijo::Caso(0, vec![]),
            _ => {
                let (_, nombre, args) = e.con_datos().expect("una constante lleva valores escritos");
                let (cual, suyos) = match ty {
                    TN::Opt(t) => (1, vec![(**t).clone()]),
                    TN::Res(a, _) if nombre == "Ok" => (0, vec![(**a).clone()]),
                    TN::Res(_, b) => (1, vec![(**b).clone()]),
                    t => self.variante_de(&t.nombre(), nombre).expect("uno de sus casos"),
                };
                Fijo::Caso(cual, args.iter().zip(&suyos).map(|(a, t)| self.fijo(&a.expr, t)).collect())
            }
        }
    }

    /// La variable que es la constante `n`, una `List`, un registro o un caso, en esta función.
    fn fija(&mut self, n: &str, tipo: &Tipo, valor: &Expr, pos: Pos) -> usize {
        let ty = self.tn(tipo);
        let cual = self.fijas.iter().position(|f| f.nombre == n).unwrap_or_else(|| {
            let vale = self.fijo(valor, &ty);
            self.fijas.push(Fija { nombre: n.into(), ty: ty.clone(), vale });
            self.fijas.len() - 1
        });
        self.locales.iter().position(|l| l.fija == Some(cual)).unwrap_or_else(|| {
            self.locales.push(Local { nombre: n.into(), ty, mutable: false, clase: Clase::Ref, fija: Some(cual), pos });
            self.locales.len() - 1
        })
    }

    fn buscar(&self, n: &str) -> Option<usize> {
        self.ambitos.iter().rev().find_map(|a| a.get(n).copied())
    }

    /// Lleva un valor a otro tipo: igual, sin nada; enteros de otra anchura o un refinado, con `Conv`.
    fn coercer(&mut self, e: TExpr, dest: &TN, pos: Pos) -> TExpr {
        if e.ty == *dest || e.ty == TN::Never || *dest == TN::Desconocido {
            return e;
        }
        let (bd, be) = (self.base(dest), self.base(&e.ty));
        let conv = matches!(dest, TN::Refin(_)) || matches!(e.ty, TN::Refin(_)) || matches!((&bd, &be), (TN::Int(_), TN::Int(_)));
        if conv && (matches!(bd, TN::Int(_)) || bd == be) {
            return TExpr { k: TK::Conv(caja(e)), ty: dest.clone(), pos };
        }
        if e.ty.tiene_desconocido() {
            return e;
        }
        if bd != be {
            self.e0901(pos, format!("no sé convertir {} en {} sin copiarlo entero: usa el mismo tipo", e.ty.nombre(), dest.nombre()));
        }
        e
    }

    /// El tipo entero de una cuenta y sus dos lados, con los literales tomando el tipo del otro lado. Si `compara`, el que no
    /// cabe en él conserva el suyo: `x < 300` con `x: U8`.
    fn lados(&mut self, izq: &Expr, der: &Expr, esp: Option<&TN>, compara: bool) -> (TExpr, TExpr) {
        let esp_int = esp.map(|t| self.base(t)).filter(|t| matches!(t, TN::Int(_) | TN::Float(_) | TN::List(_)));
        self.pista = true;
        if manda_derecho(izq, der) {
            let d = self.expr(der, esp_int.as_ref(), false, false);
            let bd = self.base(&d.ty);
            self.pista = true;
            self.compara = compara;
            let i = self.expr(izq, Some(&bd).filter(|t| !compara || !no_cabe(izq, t)), false, false);
            (i, d)
        } else {
            let i = self.expr(izq, if es_literal(izq) || es_lista_escrita(izq) { esp_int.as_ref() } else { None }, false, false);
            let bi = self.base(&i.ty);
            self.pista = true;
            self.compara = compara;
            let d = self.expr(der, Some(&bi).filter(|t| !compara || !no_cabe(der, t)), false, false);
            (i, d)
        }
    }

    fn expr(&mut self, e: &Expr, esp: Option<&TN>, consume: bool, returning: bool) -> TExpr {
        let antes = self.fallos;
        let mut t = self.expr_sin(e, esp, consume, returning);
        if consume && matches!(t.k, TK::Campo(..) | TK::Indice(..) | TK::Carga(..)) && !self.es_copia(&t.ty) {
            // El comprobador solo deja pasar un campo que cuelga de algo propio: se mueve.
            let ty = t.ty.clone();
            let k = if matches!(t.k, TK::Campo(..)) && !tiene_indice(&t) {
                self.se_queda(&t);
                TK::Mover(caja(t))
            } else {
                TK::Copia(caja(t))
            };
            t = TExpr { k, ty, pos: e.pos };
        }
        if t.ty.tiene_desconocido() {
            // Una vez, donde empieza: si es por algo de dentro, ya se ha dicho; si es una variable, al darle valor.
            if self.fallos == 0 || self.fallos == antes && !matches!(t.k, TK::Local(..)) {
                let tipo = t.ty.nombre();
                self.sin_tipo(e.pos, format!("no sé de qué tipo es esta expresión ({tipo}): anótalo"), &tipo);
            } else {
                self.fallos += 1;
            }
        }
        t
    }

    /// Lo que devuelve una función con región. Un texto prestado se devuelve como vista (cabecera con `cap` 0),
    /// también por cada rama; lo demás, como dirección (el comprobador no deja ramas ahí).
    fn hoja_prestada(&mut self, x: TExpr) -> TExpr {
        let texto = self.base(&self.ret) == TN::Text;
        let TExpr { k, ty, pos } = x;
        let k = match k {
            TK::Si(c, mut a, b) if texto => {
                a.cola = a.cola.map(|h| caja(self.hoja_prestada(*h)));
                let b = b.map(|mut b| {
                    b.cola = b.cola.map(|h| caja(self.hoja_prestada(*h)));
                    b
                });
                TK::Si(c, a, b)
            }
            TK::Bloque(mut b) if texto => {
                b.cola = b.cola.map(|h| caja(self.hoja_prestada(*h)));
                TK::Bloque(b)
            }
            TK::Segun { subj, brazos, copia, mueve, toma, une } if texto => {
                let brazos = brazos.into_iter().map(|(p, h, c)| (p, self.hoja_prestada(h), c)).collect();
                TK::Segun { subj, brazos, copia, mueve, toma, une }
            }
            TK::Ref(l) => if texto { TK::VistaDe(l) } else { TK::Ref(l) },
            TK::Local(i, _) if texto || self.locales[i].clase != Clase::Propia => {
                let l = caja(TExpr { k: TK::Local(i, Uso::Lee), ty: ty.clone(), pos });
                if texto { TK::VistaDe(l) } else { TK::Ref(l) }
            }
            k => k,
        };
        TExpr { k, ty, pos }
    }

    /// Si un lugar es una variable propia o un campo suyo, sin pasar por un índice. También vale la que se puede sacar.
    fn es_propia(&self, l: &TExpr) -> bool {
        match &l.k {
            TK::Campo(b, _) => self.es_propia(b),
            TK::Local(i, _) => self.locales[*i].clase == Clase::Propia || self.sacan.contains_key(i),
            _ => false,
        }
    }

    /// Se entrega un lugar: si cuelga de algo que liga un brazo, ese brazo se queda lo que mira.
    fn se_queda(&mut self, l: &TExpr) {
        match &l.k {
            TK::Campo(b, _) => self.se_queda(b),
            TK::Local(i, _) => {
                if let Some(k) = self.sacan.get(i) {
                    self.abiertos[*k] = true;
                }
            }
            _ => {}
        }
    }

    fn mk(&self, k: TK, ty: TN, pos: Pos) -> TExpr {
        TExpr { k, ty, pos }
    }

    fn expr_sin(&mut self, e: &Expr, esp: Option<&TN>, consume: bool, returning: bool) -> TExpr {
        let pos = e.pos;
        let pista = std::mem::take(&mut self.pista);
        let compara = std::mem::take(&mut self.compara);
        match &e.k {
            ExprK::Int(v) => self.entero(*v, *v, esp, pos, pos),
            ExprK::Float(x) => {
                let ty = match esp.map(|t| self.base(t)) {
                    Some(TN::Float(b)) => TN::Float(b),
                    _ => TN::Float(64),
                };
                self.mk(TK::Float(*x), ty, pos)
            }
            ExprK::Str(s) => self.mk(TK::Str(s.clone()), TN::Text, pos),
            ExprK::Bool(b) => self.mk(TK::Bool(*b), TN::Bool, pos),
            ExprK::Unit | ExprK::Extremo => self.mk(TK::Unit, TN::Unit, pos),
            ExprK::Cte { nombre, tipo, valor } if e.es_fija() && !(consume && e.es_sin_datos()) => {
                let id = self.fija(nombre, tipo, valor, pos);
                let ty = self.locales[id].ty.clone();
                self.mk(TK::Local(id, if consume && !self.es_copia(&ty) { Uso::Copia } else { Uso::Lee }), ty, pos)
            }
            ExprK::Cte { tipo, valor, .. } => {
                let t = self.tn(tipo);
                match &valor.escrito().k {
                    // Aunque haya una variable que se llame como la enumeración.
                    ExprK::Field { nombre, .. } => return self.constructor(&tipo.nombre, nombre, &[], Some(&t), pos),
                    ExprK::Var(_) => return self.mk(TK::Variante(0, vec![]), t, pos),
                    _ => {}
                }
                self.expr_sin(valor, Some(&t), consume, returning)
            }
            ExprK::Var(n) if n == "None" && self.buscar(n).is_none() => {
                let inner = match esp.map(|t| self.base(t)) {
                    Some(TN::Opt(a)) => *a,
                    _ => TN::Desconocido,
                };
                self.mk(TK::Variante(0, vec![]), opt(inner), pos)
            }
            ExprK::Var(n) => {
                let Some(id) = self.buscar(n) else {
                    if let Some(TN::Tam(v)) = self.sub.get(n) {
                        let v = *v as i128;
                        return self.mk(TK::Int(v), TN::Int(IntT { con_signo: false, bits: 64 }), pos);
                    }
                    return self.mk(TK::Unit, TN::Desconocido, pos);
                };
                if let Some(l) = self.otros.get(&id) {
                    return TExpr { pos, ..l.clone() };
                }
                let l = &self.locales[id];
                let ty = l.ty.clone();
                let uso = if consume && !self.es_copia(&ty) {
                    if l.clase == Clase::Propia {
                        Uso::Mueve
                    } else if let Some(k) = self.sacan.get(&id) {
                        self.abiertos[*k] = true;
                        Uso::Mueve
                    } else {
                        Uso::Copia
                    }
                } else {
                    Uso::Lee
                };
                let _ = returning;
                self.mk(TK::Local(id, uso), ty, pos)
            }
            ExprK::Ref(x) => {
                let l = self.expr(x, None, false, false);
                let ty = l.ty.clone();
                self.mk(TK::Ref(caja(l)), ty, pos)
            }
            ExprK::Old { expr, id } => {
                let v = self.expr(expr, None, false, false);
                let ty = v.ty.clone();
                if !self.olds.iter().any(|(i, _)| i == id) {
                    self.olds.push((*id, v));
                }
                self.mk(TK::Old(*id), ty, pos)
            }
            ExprK::List(items) => {
                let (arr, mut el) = match esp.map(|t| self.base(t)) {
                    Some(TN::Array(a, n)) => (Some((a.clone(), n)), *a),
                    Some(TN::List(a)) => (None, *a),
                    _ => (None, TN::Desconocido),
                };
                // Sin un sitio que lo diga, el tipo lo dicen los que menos callan, que van antes: `[4, un_u8]`, `[None, Some(3)]`.
                let suelta = el == TN::Desconocido;
                let mut orden: Vec<usize> = (0..items.len()).collect();
                if suelta {
                    orden.sort_by_key(|i| calla(&items[*i]));
                }
                let mut v: Vec<_> = items.iter().map(|_| None).collect();
                for i in orden {
                    self.pista = suelta;
                    let x = self.expr(&items[i], Some(&el).filter(|t| **t != TN::Desconocido), true, false);
                    if suelta && x.ty != TN::Never {
                        el = if el == TN::Desconocido { x.ty.clone() } else { juntos(&el, &x.ty) };
                    }
                    v[i] = Some(x);
                }
                if let Some(Some(x)) = v.first().filter(|_| el == TN::Desconocido) {
                    el = x.ty.clone();
                }
                let v = items.iter().zip(v.into_iter().flatten()).map(|(it, x)| self.coercer(x, &el, it.pos)).collect();
                // Un Array escrito como lista: sus N elementos, en la pila.
                if let Some((a, n)) = arr {
                    return self.mk(TK::Lista(v), TN::Array(a, n), pos);
                }
                self.mk(TK::Lista(v), lista(el), pos)
            }
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => {
                self.pista = pista;
                let b = self.bloque(b, esp, consume, returning);
                let ty = b.ty.clone();
                self.mk(TK::Bloque(b), ty, pos)
            }
            ExprK::Unary { op, expr } => {
                if *op == "not" {
                    let x = self.expr(expr, Some(&TN::Bool), false, false);
                    return self.mk(TK::No(caja(x)), TN::Bool, pos);
                }
                let esp_int = esp.map(|t| self.base(t)).or_else(|| (*op == "-" && es_el_menor(expr)).then_some(TN::Int(I64)));
                let x = match &expr.k {
                    ExprK::Int(n) if *op == "-" => self.entero(*n, -n, esp_int.as_ref(), expr.pos, pos),
                    _ => {
                        self.pista = pista;
                        self.expr(expr, esp_int.as_ref(), false, false)
                    }
                };
                let ty = self.base(&x.ty);
                let x = self.coercer(x, &ty, pos);
                // `~x` es `x ^ todos los bits`.
                if *op == "~" {
                    let unos = match &ty {
                        TN::Int(t) if !t.con_signo => t.rango().1,
                        _ => -1,
                    };
                    let u = self.mk(TK::Int(unos), ty.clone(), pos);
                    return self.mk(TK::Arit("^", caja(x), caja(u)), ty, pos);
                }
                self.mk(TK::Neg(caja(x)), ty, pos)
            }
            ExprK::Bin { op, izq, der } => self.bin(op, izq, der, esp, pista, pos),
            ExprK::Field { base, nombre } => {
                if let ExprK::Var(b) = &base.k
                    && self.enums.contains_key(b)
                    && self.buscar(b).is_none()
                {
                    return self.constructor(b, nombre, &[], esp, pos);
                }
                let b = self.expr(base, None, false, false);
                let TN::Rec(r) = self.base(&b.ty) else { return self.mk(TK::Unit, TN::Desconocido, pos) };
                let campos = self.campos_de(&r);
                let idx = campos.iter().position(|c| &c.0 == nombre).unwrap_or(0);
                let ty = campos[idx].1.clone();
                self.mk(TK::Campo(caja(b), idx), ty, pos)
            }
            ExprK::Index { base, idx } => {
                let b = self.expr(base, None, false, false);
                let i = match idx.del_final() {
                    Some(k) => self.mk(TK::DelFinal(k, None), TN::Int(U64), pos),
                    None => self.indice(idx),
                };
                let ty = match self.base(&b.ty) {
                    TN::List(a) | TN::Array(a, _) => *a,
                    _ => TN::Desconocido,
                };
                self.mk(TK::Indice(caja(b), caja(i)), ty, pos)
            }
            ExprK::Try(x) => {
                let v = self.expr(x, None, true, false);
                let ty = match self.base(&v.ty) {
                    TN::Opt(a) | TN::Res(a, _) => *a,
                    _ => TN::Desconocido,
                };
                self.mk(TK::Prueba(caja(v)), ty, pos)
            }
            ExprK::RecordLit { nombre, campos } => {
                let rec = self.registros[nombre];
                if !rec.tipos.is_empty() {
                    let idx: Vec<usize> = campos.iter().map(|(n, _, _)| rec.campos.iter().position(|c| &c.nombre == n).unwrap_or(0)).collect();
                    let exprs: Vec<&Expr> = campos.iter().map(|c| &c.1).collect();
                    let pats: Vec<(Modo, &Tipo)> = idx.iter().map(|i| (Modo::Own, &rec.campos[*i].tipo)).collect();
                    let mut sol = Sub::new();
                    let xs = self.valores_genericos(&exprs, &pats, &rec.tipos, &mut sol, None, &|s, sol| s.casar_copia(nombre, esp, sol));
                    let ty = self.copia_de(nombre, rec.tipos.iter().map(|p| sol.get(&p.0).cloned().unwrap_or(TN::Desconocido)).collect());
                    return self.mk(TK::Registro(ty.nombre(), idx.into_iter().zip(xs).collect()), ty, pos);
                }
                let mut v = Vec::new();
                for (fname, fe, _) in campos {
                    let idx = rec.campos.iter().position(|c| &c.nombre == fname).unwrap_or(0);
                    let ft = self.tn(&rec.campos[idx].tipo);
                    let x = self.expr(fe, Some(&ft), true, false);
                    let x = self.coercer(x, &ft, fe.pos);
                    v.push((idx, x));
                }
                self.mk(TK::Registro(nombre.clone(), v), TN::Rec(nombre.clone()), pos)
            }
            ExprK::Call { callee, args } => self.llamada(callee, args, esp, compara, pos),
            ExprK::Method { recv, nombre, args } if nombre == "fill" && matches!(&recv.k, ExprK::Var(b) if b == "Array" && self.buscar(b).is_none()) => {
                let Some(TN::Array(a, n)) = esp.map(|t| self.base(t)) else {
                    self.e0901(pos, "Array.fill necesita el tipo escrito: let a: Array[U64, 8] = Array.fill(0);".into());
                    return self.mk(TK::Unit, TN::Desconocido, pos);
                };
                let x = self.expr(&args[0].expr, Some(&a), true, false);
                let x = self.coercer(x, &a, args[0].pos);
                self.mk(TK::Relleno(caja(x)), TN::Array(a, n), pos)
            }
            ExprK::Method { recv, nombre, args } if nombre == LLENA => {
                let el = match esp.map(|t| self.base(t)) {
                    Some(TN::List(a)) if *a != TN::Desconocido => Some(*a),
                    _ => None,
                };
                let x = self.expr(recv, el.as_ref(), false, false);
                let el = el.unwrap_or_else(|| x.ty.clone());
                let x = self.coercer(x, &el, recv.pos);
                let n = self.expr(&args[0].expr, Some(&TN::Int(U64)), false, false);
                let n = self.coercer(n, &TN::Int(U64), args[0].pos);
                self.mk(TK::Metodo { nombre: nombre.clone(), recv: caja(x), args: vec![n] }, lista(el), pos)
            }
            ExprK::Method { recv, args, .. } if matches!(&recv.k, ExprK::Var(n) if n == CADA) => self.mete_en_cada(recv, &args[0].expr, pos),
            ExprK::Method { recv, nombre, args } => self.metodo(recv, nombre, args, esp, pista, pos),
            ExprK::If { cond, then, els } => {
                let c = self.expr(cond, Some(&TN::Bool), false, false);
                let esp = esp.filter(|_| !self.descartados.contains(&pos));
                let Some(els) = els else {
                    let t = self.bloque(then, esp, consume, returning);
                    return self.mk(TK::Si(caja(c), t, None), TN::Unit, pos);
                };
                let (mut t, mut eb);
                // En una cuenta, el entero que hay al otro lado.
                let lado = esp.filter(|_| pista).map(|t| self.base(t)).filter(|t| matches!(t, TN::Int(_)));
                let al_reves = (esp.is_none() || lado.is_some()) && bloque_calla(then) > bloque_calla(els);
                let quiere = |s: &Self, otro: &TN, b: &Bloque| match &lado {
                    _ if *otro == TN::Never => esp.cloned(),
                    Some(l) => Some(de_otro_caso(l, &s.base(otro), !bloque_no_cabe(b, &s.base(otro)))),
                    None => esp.or(Some(otro)).cloned(),
                };
                self.pista = pista;
                if al_reves {
                    // Los literales toman el tipo de la otra rama, también si van en la primera.
                    eb = self.bloque(els, esp, consume, returning);
                    let suyo = quiere(self, &eb.ty, then);
                    self.pista = true;
                    t = self.bloque(then, suyo.as_ref(), consume, returning);
                } else {
                    t = self.bloque(then, esp, consume, returning);
                    let suyo = quiere(self, &t.ty, els);
                    self.pista = pista || esp.is_none();
                    eb = self.bloque(els, suyo.as_ref(), consume, returning);
                }
                if self.descartados.contains(&pos) && distintos([&t.ty, &eb.ty]) {
                    return self.mk(TK::Si(caja(c), tira(t), Some(tira(eb))), TN::Unit, pos);
                }
                // Con dos enteros distintos manda el que cabe a los dos: `if c { un_u8 } else { -1 }` en un I32 es I32.
                let ty = match (&t.ty, &eb.ty) {
                    (TN::Never, _) => eb.ty.clone(),
                    (a, b) if lado.is_some() => juntos(&self.base(a), &self.base(b)),
                    (_, d) if al_reves && *d != TN::Never => d.clone(),
                    // Uno `U64` y otro con signo, que no caben en ninguno: cada uno se convierte al del sitio al que van.
                    (a, b) if let Some(d) = esp.filter(|_| !pista) && no_se_juntan(a, b) => d.clone(),
                    (a, b) => juntos(a, b),
                };
                if let Some(c1) = t.cola.take() {
                    let c1 = self.coercer(*c1, &ty, then.pos);
                    if c1.ty != TN::Never {
                        t.ty = c1.ty.clone();
                    }
                    t.cola = Some(caja(c1));
                }
                if let Some(c2) = eb.cola.take() {
                    let c2 = self.coercer(*c2, &ty, els.pos);
                    eb.cola = Some(caja(c2));
                }
                self.mk(TK::Si(caja(c), t, Some(eb)), ty, pos)
            }
            ExprK::While { cond, cuerpo } => {
                let c = self.expr(cond, Some(&TN::Bool), false, false);
                let b = self.bloque(cuerpo, None, true, false);
                self.mk(TK::Mientras(caja(c), b), TN::Unit, pos)
            }
            ExprK::For { cual, cambia: true, var, inicio, fin: None, al_reves, cuerpo, .. } => self.para_mut(cual.as_deref().unwrap_or(""), var, inicio, *al_reves, cuerpo, pos),
            ExprK::For { cual, var, inicio, fin, paso, al_reves, cuerpo, par, .. } => {
                if let Some(f) = fin {
                    let con: Option<Vec<usize>> = par.as_ref().map(|c| c.iter().filter_map(|(n, _)| self.buscar(n)).collect());
                    let (a, b) = self.lados(inicio, f, None, false);
                    let ty = juntos(&self.base(&a.ty), &self.base(&b.ty));
                    let ty = if matches!(ty, TN::Int(_)) { ty } else { TN::Int(I64) };
                    let a = self.coercer(a, &ty, inicio.pos);
                    let b = self.coercer(b, &ty, f.pos);
                    let paso = paso.as_ref().map(|p| {
                        let suyo = self.expr(p, Some(&ty), false, false);
                        caja(self.coercer(suyo, &ty, p.pos))
                    });
                    self.ambitos.push(HashMap::new());
                    let v = self.declarar(var, ty, false, Clase::Propia, pos);
                    let c = self.bloque(cuerpo, None, true, false);
                    self.ambitos.pop();
                    if let Some(con) = con {
                        return self.mk(TK::ParRango { var: v, desde: caja(a), hasta: caja(b), cuerpo: c, con }, TN::Unit, pos);
                    }
                    return self.mk(TK::ParaRango(v, caja(a), caja(b), c, Orden { paso, al_reves: *al_reves }), TN::Unit, pos);
                }
                let l = self.expr(inicio, None, false, false);
                let el = match self.base(&l.ty) {
                    TN::List(a) | TN::Array(a, _) => *a,
                    _ => TN::Desconocido,
                };
                let copia = muta(&Expr { k: ExprK::Block(cuerpo.clone()), pos }, inicio);
                self.ambitos.push(HashMap::new());
                let cual = cual.as_ref().map(|c| self.declarar(c, TN::Int(U64), false, Clase::Propia, pos));
                let v = self.declarar(var, el, false, if copia { Clase::Propia } else { Clase::Vista }, pos);
                let c = self.bloque(cuerpo, None, true, false);
                self.ambitos.pop();
                self.mk(TK::ParaLista { cual, var: v, lista: caja(l), cuerpo: c, copia, al_reves: *al_reves }, TN::Unit, pos)
            }
            ExprK::Match { subj, brazos } => {
                let de_unsafe = matches!(subj.k, ExprK::Unsafe { .. });
                let mut antes = vec![];
                let con_mut = subj.con_mut().is_some();
                let s = match subj.con_mut() {
                    Some(l) => self.lugar_fijo(l, &mut antes),
                    None => self.expr(subj, None, de_unsafe, false),
                };
                let cambia = |b: &Brazo| raiz(subj).is_some_and(|r| !b.patron.liga(r)) && (b.si.as_ref().is_some_and(|c| muta(c, subj)) || muta(&b.cuerpo, subj));
                let copia = brazos.iter().any(cambia);
                // Un temporal recién hecho (una llamada o un constructor): lo ligado se saca de él.
                let mueve = de_unsafe || matches!(s.k, TK::Llamada(..) | TK::Metodo { .. } | TK::Llave { .. } | TK::Variante(..));
                let esp = esp.filter(|_| !self.descartados.contains(&pos));
                let mut out: Vec<_> = brazos.iter().map(|_| None).collect();
                // Como en una lista: antes van los que dicen el tipo.
                let pista = pista && esp.is_some_and(|t| matches!(self.base(t), TN::Int(_)));
                let suelta = esp.is_none() || pista;
                let mut ty = esp.filter(|_| !suelta).cloned();
                let propia = !con_mut && !mueve && self.es_propia(&s);
                let mut toma = vec![false; brazos.len()];
                let mut orden: Vec<usize> = (0..brazos.len()).collect();
                if suelta {
                    orden.sort_by_key(|i| calla(&brazos[*i].cuerpo));
                }
                for i in orden {
                    let b = &brazos[i];
                    self.ambitos.push(HashMap::new());
                    let saca = propia && !cambia(b);
                    let p = self.patron(&b.patron, &s.ty, (copia || mueve) && !saca, con_mut.then_some(&s));
                    if saca {
                        let k = self.abiertos.len();
                        self.abiertos.push(false);
                        ligadas(&p, &mut |id| {
                            self.sacan.insert(id, k);
                        });
                    }
                    let si = b.si.as_ref().map(|c| self.expr(c, Some(&TN::Bool), false, false));
                    // Un número escrito va en el tipo del otro lado de la cuenta, o en el de otro caso si es más ancho.
                    let quiere = match (&ty, esp) {
                        (Some(t), Some(e)) if pista => Some(de_otro_caso(&self.base(e), t, !no_cabe(&b.cuerpo, t))),
                        (None, e) => e.cloned(),
                        _ => ty.clone(),
                    };
                    self.pista = suelta;
                    let x = self.expr(&b.cuerpo, quiere.as_ref(), consume, returning);
                    if saca {
                        toma[i] = self.abiertos.pop().unwrap_or(false);
                        ligadas(&p, &mut |id| {
                            self.sacan.remove(&id);
                            if toma[i] || copia {
                                self.locales[id].clase = Clase::Propia;
                            }
                        });
                        if toma[i] {
                            self.se_queda(&s);
                        }
                    }
                    self.ambitos.pop();
                    if suelta && x.ty != TN::Never {
                        let suyo = if pista { self.base(&x.ty) } else { x.ty.clone() };
                        ty = Some(ty.map_or(suyo.clone(), |t| juntos(&t, &suyo)));
                    }
                    out[i] = Some((p, x, si));
                }
                let une = brazos.first().is_some_and(|b| b.seguido().is_some());
                if self.descartados.contains(&pos) && distintos(out.iter().flatten().map(|(_, x, _)| &x.ty)) {
                    let out = out.into_iter().flatten().map(|(p, x, c)| (p, tirado(x), c)).collect();
                    let da = self.mk(TK::Segun { subj: caja(s), brazos: out, copia, mueve, toma, une }, TN::Unit, pos);
                    return self.tras(antes, da);
                }
                let ty = ty.unwrap_or(TN::Never);
                let out = out.into_iter().flatten().map(|(p, x, c)| {
                    let xp = x.pos;
                    (p, self.coercer(x, &ty, xp), c)
                }).collect();
                let da = self.mk(TK::Segun { subj: caja(s), brazos: out, copia, mueve, toma, une }, ty, pos);
                self.tras(antes, da)
            }
        }
    }

    /// Una cuenta entre un `U64` y uno con signo, que no tienen un tipo para los dos, se hace exacta: a qué se lleva cada lado, que
    /// sigue siendo lo que es, y en qué tiene que caber lo que sale. Es un `I64`, o un `U64` si `va` a uno.
    fn exacta(&self, a: &TExpr, b: &TExpr, va: Option<&TN>) -> Option<(TN, TN, TN)> {
        let (ba, bb) = (self.base(&a.ty), self.base(&b.ty));
        let ancho = |t: &TN| TN::Int(IntT { con_signo: matches!(t, TN::Int(t) if t.con_signo), bits: 64 });
        let da = va.map(|t| self.base(t)).filter(|t| *t == TN::Int(U64)).unwrap_or(TN::Int(I64));
        no_se_juntan(&ba, &bb).then(|| (ancho(&ba), ancho(&bb), da))
    }

    /// A qué se lleva `x` para compararlo con uno de tipo `t`: a él, si cabe siempre. Si no, se queda con el suyo: que no quepa es que
    /// no son iguales.
    fn para_comparar(&self, x: &TExpr, t: &TN) -> TN {
        match (self.base(&x.ty), t) {
            (TN::Int(suyo), TN::Int(a)) if IntT::comun(suyo, *a) != *a => TN::Int(suyo),
            _ => t.clone(),
        }
    }

    /// Dos `Option` de tipos distintos que se pueden comparar: llevan dos enteros, o uno es un tipo con condición.
    fn opciones_parecidas(&self, a: &TN, b: &TN) -> bool {
        let (TN::Opt(a), TN::Opt(b)) = (a, b) else { return false };
        a != b && (self.base(a) == self.base(b) || matches!((self.base(a), self.base(b)), (TN::Int(_), TN::Int(_))))
    }

    fn bin(&mut self, op: &str, izq: &Expr, der: &Expr, esp: Option<&TN>, pista: bool, pos: Pos) -> TExpr {
        if op == "and" || op == "or" {
            let a = self.expr(izq, Some(&TN::Bool), false, false);
            let b = self.expr(der, Some(&TN::Bool), false, false);
            let k = if op == "and" { TK::Y(caja(a), caja(b)) } else { TK::O(caja(a), caja(b)) };
            return self.mk(k, TN::Bool, pos);
        }
        let cmp = ["==", "!=", "<", "<=", ">", ">="].iter().find(|o| **o == op).copied();
        if let Some(o) = cmp {
            let (a, b) = self.lados(izq, der, None, true);
            let (ba, bb) = (self.base(&a.ty), self.base(&b.ty));
            let comun = match (&ba, &bb) {
                (TN::Int(x), TN::Int(y)) => TN::Int(IntT::comun(*x, *y)),
                _ => ba.clone(),
            };
            if self.opciones_parecidas(&ba, &bb) {
                return self.mk(TK::Cmp(o, caja(a), caja(b)), TN::Bool, pos);
            }
            let a = self.coercer(a, &comun, izq.pos);
            let b = self.coercer(b, &comun, der.pos);
            return self.mk(TK::Cmp(o, caja(a), caja(b)), TN::Bool, pos);
        }
        if let Some(o) = ["<<", ">>"].into_iter().find(|o| *o == op) {
            // El tipo lo pone lo que se desplaza; cuántos bits conserva el suyo.
            let esp_int = esp.map(|t| self.base(t)).filter(|t| matches!(t, TN::Int(_)));
            let a = self.expr(izq, if es_literal(izq) { esp_int.as_ref() } else { None }, false, false);
            let ty = self.base(&a.ty);
            let a = self.coercer(a, &ty, izq.pos);
            let b = self.expr(der, None, false, false);
            let bb = self.base(&b.ty);
            let b = self.coercer(b, &bb, der.pos);
            return self.mk(TK::Arit(o, caja(a), caja(b)), ty, pos);
        }
        let (a, b) = self.lados(izq, der, esp, false);
        let (ba, bb) = (self.base(&a.ty), self.base(&b.ty));
        if op == "+" && (ba == TN::Text || bb == TN::Text) {
            return self.mk(TK::Concat(caja(a), caja(b)), TN::Text, pos);
        }
        if op == "+" && matches!((&ba, &bb), (TN::List(_), TN::List(_))) {
            let b = self.coercer(b, &ba, der.pos);
            return self.mk(TK::Concat(caja(a), caja(b)), ba, pos);
        }
        // Las que dan la vuelta la dan en el tipo de la izquierda.
        let (uno, otro) = if manda_derecho(izq, der) { (bb, ba) } else { (ba, bb) };
        let ty = if matches!(op, "+%" | "-%" | "*%") { uno } else { juntos(&uno, &otro) };
        let (da, db, ty) = self.exacta(&a, &b, esp.filter(|_| !pista)).filter(|_| !matches!(op, "+%" | "-%" | "*%")).unwrap_or((ty.clone(), ty.clone(), ty));
        let a = self.coercer(a, &da, izq.pos);
        let b = self.coercer(b, &db, der.pos);
        let o = ARIT.into_iter().find(|o| *o == op).unwrap_or("+");
        self.mk(TK::Arit(o, caja(a), caja(b)), ty, pos)
    }

    fn variante_de(&self, enumeracion: &str, nombre: &str) -> Option<(usize, Vec<TN>)> {
        let vs = self.enums.contains_key(sin_tipos(enumeracion)).then(|| self.variantes_de(enumeracion))?;
        let i = vs.iter().position(|(v, _)| v == nombre)?;
        Some((i, vs[i].1.iter().map(|(_, t)| t.clone()).collect()))
    }

    /// Lo que dice el tipo esperado de los parámetros de un registro o una enumeración.
    fn casar_copia(&self, base: &str, esp: Option<&TN>, sol: &mut Sub) {
        let Some(TN::Rec(n) | TN::Enum(n)) = esp.map(|t| self.base(t)) else { return };
        if sin_tipos(&n) == base {
            for (p, t) in self.sub_de(&n) {
                if sol.get(&p).is_none_or(|v| v.tiene_desconocido()) {
                    sol.insert(p, t);
                }
            }
        }
    }

    fn constructor(&mut self, en: &str, nombre: &str, args: &[Arg], esp: Option<&TN>, pos: Pos) -> TExpr {
        if let Some(e) = self.enums_gen.get(en).copied() {
            let idx = e.variantes.iter().position(|v| v.nombre == nombre).unwrap_or(0);
            let exprs: Vec<&Expr> = args.iter().map(|a| &a.expr).collect();
            let pats: Vec<(Modo, &Tipo)> = e.variantes[idx].campos.iter().map(|c| (Modo::Own, &c.tipo)).collect();
            let mut sol = Sub::new();
            let xs = self.valores_genericos(&exprs, &pats, &e.tipos, &mut sol, Some(pos), &|s, sol| s.casar_copia(en, esp, sol));
            let ty = self.copia_de(en, e.tipos.iter().map(|p| sol.get(&p.0).cloned().unwrap_or(TN::Desconocido)).collect());
            return self.mk(TK::Variante(idx, xs), ty, pos);
        }
        let (idx, campos) = self.variante_de(en, nombre).unwrap_or((0, vec![]));
        let mut v = Vec::new();
        for (a, ft) in args.iter().zip(&campos) {
            let x = self.expr(&a.expr, Some(ft), true, false);
            v.push(self.coercer(x, ft, pos));
        }
        self.mk(TK::Variante(idx, v), TN::Enum(en.into()), pos)
    }

    fn llamada(&mut self, callee: &Expr, args: &[Arg], esp: Option<&TN>, compara: bool, pos: Pos) -> TExpr {
        if let ExprK::Field { base, nombre } = &callee.k
            && let ExprK::Var(b) = &base.k
            && self.enums.contains_key(b)
        {
            return self.constructor(b, nombre, args, esp, pos);
        }
        let ExprK::Var(name) = &callee.k else { return self.mk(TK::Unit, TN::Desconocido, pos) };
        match name.as_str() {
            "Some" => {
                let inner = match esp.map(|t| self.base(t)) {
                    Some(TN::Opt(a)) if !a.tiene_desconocido() => Some(if compara { self.base(&a) } else { *a }),
                    _ => None,
                };
                let x = self.expr(&args[0].expr, inner.as_ref(), true, false);
                let ty = match inner {
                    Some(t) if compara => self.para_comparar(&x, &t),
                    t => t.unwrap_or_else(|| x.ty.clone()),
                };
                let x = self.coercer(x, &ty, args[0].pos);
                return self.mk(TK::Variante(1, vec![x]), opt(ty), pos);
            }
            "Ok" | "Err" => {
                let (a, b) = match esp.map(|t| self.base(t)) {
                    Some(TN::Res(a, b)) => (*a, *b),
                    _ => (TN::Desconocido, TN::Desconocido),
                };
                let es_ok = name == "Ok";
                let lado = if es_ok { a.clone() } else { b.clone() };
                let x = self.expr(&args[0].expr, if lado == TN::Desconocido { None } else { Some(&lado) }, true, false);
                let lado = if lado == TN::Desconocido { x.ty.clone() } else { lado };
                let x = self.coercer(x, &lado, args[0].pos);
                let ty = if es_ok { res(lado, b) } else { res(a, lado) };
                return self.mk(TK::Variante(if es_ok { 0 } else { 1 }, vec![x]), ty, pos);
            }
            _ => {}
        }
        if let Some(r) = self.refinados.get(name).copied() {
            let base = self.tn(&r.base);
            let x = self.expr(&args[0].expr, Some(&base), true, false);
            return self.coercer(x, &TN::Refin(name.clone()), pos);
        }
        let Some(f) = self.fns.get(name).copied() else { return self.mk(TK::Unit, TN::Desconocido, pos) };
        self.llaman.insert((self.esta.clone(), name.clone()));
        if !f.tipos.is_empty() {
            let exprs: Vec<&Expr> = args.iter().map(|a| &a.expr).collect();
            let pats: Vec<(Modo, &Tipo)> = f.params.iter().map(|p| (p.modo, &p.tipo)).collect();
            let mut sol = Sub::new();
            let xs = self.valores_genericos(&exprs, &pats, &f.tipos, &mut sol, Some(pos), &|s, sol| {
                if let Some(t) = esp {
                    s.casar(&f.ret, t, &f.tipos, sol);
                }
            });
            let sol = self.con_huecos(&f.tipos, &sol);
            let ret = self.tn_con(&f.ret, &sol);
            if let Some((p, _)) = f.tipos.iter().find(|p| sol[&p.0].tiene_desconocido()) {
                self.sin_tipo(pos, format!("no sé qué es '{p}' en esta llamada a '{name}': anótalo"), &ret.nombre());
            }
            let n = self.pedir_copia(f, sol, pos);
            let v = xs.into_iter().zip(&f.params).map(|(e, p)| TArg { modo: p.modo, e }).collect();
            return self.mk(TK::Llamada(n, v), ret, pos);
        }
        let mut v = Vec::new();
        for (a, p) in args.iter().zip(&f.params) {
            let pt = self.tn(&p.tipo);
            if p.modo == Modo::Own {
                let x = self.expr(&a.expr, Some(&pt), true, false);
                v.push(TArg { modo: Modo::Own, e: self.coercer(x, &pt, pos) });
            } else {
                let x = self.prestado(&a.expr, &pt);
                if self.base(&x.ty) != self.base(&pt) {
                    self.e0901(a.pos, format!("no puedo prestar {} donde se pide {}: usa el mismo tipo", x.ty.nombre(), pt.nombre()));
                }
                v.push(TArg { modo: p.modo, e: x });
            }
        }
        let ret = self.tn(&f.ret);
        self.mk(TK::Llamada(name.clone(), v), ret, pos)
    }

    /// Un índice conserva su tipo: uno negativo es R0004 (fuera de la lista), como en el intérprete.
    /// `for i, mut x in l`: un `for i in 0..l.len()` en el que `x` es `l[i]`. Los índices de `l` se calculan una vez, antes.
    fn para_mut(&mut self, cual: &str, var: &str, lista: &Expr, al_reves: bool, cuerpo: &Bloque, pos: Pos) -> TExpr {
        let mut l = self.expr(lista, None, false, false);
        let el = match self.base(&l.ty) {
            TN::List(a) | TN::Array(a, _) => *a,
            _ => TN::Desconocido,
        };
        let en = lista.pos;
        self.ambitos.push(HashMap::new());
        let mut antes = vec![];
        self.aparta_indices(&mut l, &mut antes, false);
        let i = self.declarar(cual, TN::Int(U64), false, Clase::Propia, pos);
        let x = self.declarar(var, el.clone(), true, Clase::Mut, pos);
        let va = self.mk(TK::Local(i, Uso::Cabe), TN::Int(U64), en);
        let suyo = self.mk(TK::Indice(caja(l.clone()), caja(va)), el, en);
        self.otros.insert(x, suyo);
        let desde = self.mk(TK::Int(0), TN::Int(U64), en);
        let hasta = self.mk(TK::Metodo { nombre: "len".into(), recv: caja(l), args: vec![] }, TN::Int(U64), en);
        let c = self.bloque(cuerpo, None, true, false);
        self.ambitos.pop();
        let da = self.mk(TK::ParaRango(i, caja(desde), caja(hasta), c, Orden { paso: None, al_reves }), TN::Unit, pos);
        self.tras(antes, da)
    }

    /// `da`, detrás de lo que haya que hacer antes.
    fn tras(&mut self, antes: Vec<TStmt>, da: TExpr) -> TExpr {
        if antes.is_empty() {
            return da;
        }
        let (ty, pos) = (da.ty.clone(), da.pos);
        self.mk(TK::Bloque(TBloque { stmts: antes, cola: Some(caja(da)), ty: ty.clone() }), ty, pos)
    }

    /// `let v = mut lugar;`: `v` es otro nombre de ese lugar. Se mira una vez que existe, y desde ahí no se comprueba más: nadie
    /// puede quitarlo mientras `v` se vea.
    fn alias(&mut self, nombre: &str, lugar: &Expr, pos: Pos, stmts: &mut Vec<TStmt>) {
        let l = self.lugar_fijo(lugar, stmts);
        let v = self.declarar(nombre, l.ty.clone(), true, Clase::Mut, pos);
        self.otros.insert(v, l);
    }

    /// Un lugar con sus índices ya calculados y comprobados, en `stmts`.
    fn lugar_fijo(&mut self, lugar: &Expr, stmts: &mut Vec<TStmt>) -> TExpr {
        let mut l = self.expr(lugar, None, false, false);
        self.aparta_indices(&mut l, stmts, true);
        if tiene_indice(&l) {
            stmts.push(TStmt::Expr(l.clone()));
        }
        Self::cabe(&mut l);
        l
    }

    /// Los índices de ese lugar ya no se comprueban.
    fn cabe(l: &mut TExpr) {
        match &mut l.k {
            TK::Campo(b, _) | TK::Carga(b, ..) => Self::cabe(b),
            TK::Indice(b, i) => {
                Self::cabe(b);
                if let TK::Local(_, uso) = &mut i.k {
                    *uso = Uso::Cabe;
                }
            }
            _ => {}
        }
    }

    /// Los índices de un lugar que podrían cambiar o que hacen algo, a una variable cada uno; si `todos`, también los números.
    fn aparta_indices(&mut self, l: &mut TExpr, antes: &mut Vec<TStmt>, todos: bool) {
        match &mut l.k {
            TK::Campo(b, _) | TK::Carga(b, ..) => self.aparta_indices(b, antes, todos),
            TK::Indice(b, i) => {
                self.aparta_indices(b, antes, todos);
                if (!todos && matches!(&i.k, TK::Int(_))) || matches!(&i.k, TK::Local(k, _) if !self.locales[*k].mutable) {
                    return;
                }
                // Lo de fuera tiene que estar antes de calcular nada más.
                if let TK::DelFinal(_, de) = &mut i.k {
                    *de = Some(b.clone());
                } else if tiene_indice(b) && !matches!(&i.k, TK::Int(_) | TK::Local(..)) {
                    antes.push(TStmt::Expr((**b).clone()));
                }
                let k = self.declarar("", i.ty.clone(), false, Clase::Propia, i.pos);
                let suyo = self.mk(TK::Local(k, Uso::Lee), i.ty.clone(), i.pos);
                antes.push(TStmt::Let(k, std::mem::replace(&mut **i, suyo)));
            }
            _ => {}
        }
    }

    fn indice(&mut self, e: &Expr) -> TExpr {
        self.pista = true;
        let i = self.expr(e, Some(&TN::Int(U64)), false, false);
        let bi = self.base(&i.ty);
        self.coercer(i, &bi, e.pos)
    }

    fn metodo(&mut self, recv: &Expr, nombre: &str, args: &[Arg], esp: Option<&TN>, pista: bool, pos: Pos) -> TExpr {
        if let ExprK::Var(b) = &recv.k
            && self.enums.contains_key(b)
            && self.buscar(b).is_none()
        {
            return self.constructor(b, nombre, args, esp, pos);
        }
        if let ExprK::Var(b) = &recv.k
            && self.buscar(b).is_none()
        {
            match (b.as_str(), nombre) {
                ("CPtr", "nulo") => {
                    let ty = match esp.map(|t| self.base(t)) {
                        Some(t @ TN::CPtr(_)) => t,
                        _ => TN::CPtr(Box::new(TN::Desconocido)),
                    };
                    return self.mk(TK::Nulo, ty, pos);
                }
                ("Text", "de_c" | "de_c_n") => {
                    let p = self.expr(&args[0].expr, None, false, false);
                    let mut v = Vec::new();
                    if let Some(n) = args.get(1) {
                        let x = self.expr(&n.expr, Some(&TN::Int(U64)), false, false);
                        v.push(self.coercer(x, &TN::Int(U64), n.pos));
                    }
                    return self.mk(TK::Metodo { nombre: nombre.into(), recv: caja(p), args: v }, opt(TN::Text), pos);
                }
                _ => {}
            }
        }
        let r = if nombre == "utf8" {
            // La memoria de la lista se lee tal cual: sus elementos tienen que ser bytes, también en `[c].utf8()` con `c` de 32 bits.
            let u8 = TN::Int(IntT { con_signo: false, bits: 8 });
            let bytes = TN::List(Box::new(u8.clone()));
            let x = self.expr(recv, Some(&bytes), false, false);
            let son_bytes = matches!(self.base(&x.ty), TN::List(el) if self.base(&el) == u8);
            if son_bytes { x } else { self.coercer(x, &bytes, recv.pos) }
        } else {
            self.expr(recv, None, false, false)
        };
        let br = self.base(&r.ty);
        if nombre == TROZO {
            let el = match &br {
                TN::List(a) | TN::Array(a, _) => (**a).clone(),
                _ => TN::Desconocido,
            };
            let v = args.iter().enumerate().map(|(k, a)| match a.expr.hasta_el_final() {
                Some(0) if k == 0 => self.mk(TK::Int(0), TN::Int(U64), a.pos),
                Some(n) => self.mk(TK::DelFinal(n, None), TN::Int(U64), a.pos),
                None => self.indice(&a.expr),
            }).collect();
            return self.mk(TK::Metodo { nombre: nombre.into(), recv: caja(r), args: v }, lista(el), pos);
        }
        if let TN::Key(kind) = &br {
            let ret = metodo_llave(kind, nombre).map(|m| self.tn_de_ty(&Some(m.2))).unwrap_or(TN::Desconocido);
            let mut v = Vec::new();
            for a in args {
                let pide = recibe_llave(kind, nombre, v.len());
                if let Some(Ty { name, .. }) = &pide && name == "U64" {
                    let x = self.expr(&a.expr, Some(&TN::Int(U64)), false, false);
                    v.push(self.coercer(x, &TN::Int(U64), a.pos));
                    continue;
                }
                if (nombre == "write_bytes" || pide.is_some()) && v.len() == 1 {
                    // La memoria de la lista se escribe tal cual: sus elementos tienen que ser bytes.
                    let u8 = TN::Int(IntT { con_signo: false, bits: 8 });
                    let bytes = TN::List(Box::new(u8.clone()));
                    let x = self.expr(&a.expr, Some(&bytes), false, false);
                    let son_bytes = matches!(self.base(&x.ty), TN::List(el) if self.base(&el) == u8);
                    v.push(if son_bytes { x } else { self.coercer(x, &bytes, a.pos) });
                    continue;
                }
                if matches!(nombre, "run" | "run_with") && v.len() == 1 {
                    let x = self.expr(&a.expr, Some(&TN::List(Box::new(TN::Text))), false, false);
                    v.push(x);
                    continue;
                }
                let x = self.expr(&a.expr, None, false, false);
                let x = if matches!(nombre, "print" | "print_error") || self.base(&x.ty) == TN::Text {
                    x
                } else {
                    let p = x.pos;
                    self.mk(TK::ATexto(caja(x)), TN::Text, p)
                };
                v.push(x);
            }
            return self.mk(TK::Llave { kind: kind.clone(), metodo: nombre.into(), recv: caja(r), args: v }, ret, pos);
        }
        if nombre == COMO {
            return self.como(r, args, pos);
        }
        if let Some(o) = ["min", "max"].into_iter().find(|o| *o == nombre) {
            self.pista = true;
            let b = self.expr(&args[0].expr, Some(&br), false, false);
            let ty = juntos(&br, &self.base(&b.ty));
            let (da, db, ty) = self.exacta(&r, &b, esp.filter(|_| !pista)).unwrap_or((ty.clone(), ty.clone(), ty));
            // El menor no se sale de un `I64` por arriba, ni el mayor de un `U64` por abajo: el que no cabe no gana. En los otros dos
            // casos, si uno no cabe es lo que sale.
            let siempre = matches!(ty, TN::Int(t) if t.con_signo == (o == "min"));
            let (da, db) = if siempre { (da, db) } else { (ty.clone(), ty.clone()) };
            let a = self.coercer(r, &da, recv.pos);
            let b = self.coercer(b, &db, args[0].pos);
            return self.mk(TK::Arit(o, caja(a), caja(b)), ty, pos);
        }
        let el = match &br {
            TN::List(a) | TN::Array(a, _) | TN::Opt(a) => (**a).clone(),
            TN::Res(a, _) => (**a).clone(),
            _ => TN::Desconocido,
        };
        // Lo que se busca no tiene que ser de los que hay: que no quepa es que no está.
        let busca = nombre == "contains" && br != TN::Text;
        let (esp_arg, ret): (Option<TN>, TN) = match nombre {
            "len" | "byte_len" | "hash" => (None, TN::Int(U64)),
            "con_cero" | "utf8" => (None, opt(TN::Text)),
            "bytes" => (None, lista(TN::Int(IntT { con_signo: false, bits: 8 }))),
            "es_nulo" | "is_empty" | "is_some" | "is_none" | "is_ok" | "is_err" => (None, TN::Bool),
            "push" => (Some(el.clone()), TN::Unit),
            "pop" => (None, opt(el.clone())),
            "take" => (None, br.clone()),
            "insert" => (Some(TN::Int(U64)), TN::Unit),
            "remove" => (Some(TN::Int(U64)), el.clone()),
            "truncate" | "swap" => (Some(TN::Int(U64)), TN::Unit),
            "get" => (Some(TN::Int(U64)), opt(el.clone())),
            "contains" => (Some(if busca { self.base(&el) } else { TN::Text }), TN::Bool),
            "split" => (Some(TN::Text), lista(TN::Text)),
            "lines" => (None, lista(TN::Text)),
            "trim" | "to_upper" | "to_lower" | "to_text" | EN_TEXTO => (None, TN::Text),
            "copy" => (None, r.ty.clone()),
            "starts_with" | "ends_with" => (Some(TN::Text), TN::Bool),
            "join" => (Some(TN::Text), TN::Text),
            "parse_float" => (None, opt(TN::Float(64))),
            "to_f64" => (None, TN::Float(64)),
            "to_f32" => (None, TN::Float(32)),
            "to_i64" => (None, TN::Int(I64)),
            "abs" if matches!(br, TN::Int(_)) => (None, br.clone()),
            "sqrt" | "abs" => (None, if matches!(br, TN::Float(_)) { br.clone() } else { TN::Float(64) }),
            "unwrap_or" => (Some(el.clone()), el.clone()),
            _ if let Some(t) = lee_entero(nombre).and_then(IntT::de_nombre) => (None, opt(TN::Int(t))),
            _ => (None, envuelve(nombre).and_then(IntT::de_nombre).map_or(TN::Desconocido, TN::Int)),
        };
        let mut v = Vec::new();
        for (k, a) in args.iter().enumerate() {
            // Lo que se mete con `insert` va detrás de su sitio.
            let mete = k == 1 && nombre == "insert";
            let esp_arg = if mete { Some(&el) } else { esp_arg.as_ref() };
            let x = self.expr(&a.expr, esp_arg, mete || matches!(nombre, "push" | "unwrap_or"), false);
            let x = match esp_arg {
                Some(_) if !mete && matches!(nombre, "get" | "insert" | "remove" | "swap") => {
                    let bx = self.base(&x.ty);
                    self.coercer(x, &bx, a.pos)
                }
                Some(t) if busca => {
                    let va = self.para_comparar(&x, t);
                    self.coercer(x, &va, a.pos)
                }
                Some(t) => self.coercer(x, t, a.pos),
                None => x,
            };
            v.push(x);
        }
        if nombre == EN_TEXTO && br == TN::Text {
            return r;
        }
        if nombre == "to_text" || nombre == EN_TEXTO {
            return self.mk(TK::ATexto(caja(r)), TN::Text, pos);
        }
        if nombre == "copy" {
            let ty = r.ty.clone();
            return self.mk(TK::Copia(caja(r)), ty, pos);
        }
        self.mk(TK::Metodo { nombre: nombre.into(), recv: caja(r), args: v }, ret, pos)
    }

    /// El método `COMO` de `r`, con sus cuatro datos: una letra (`.` si se dicen los decimales, la de la base o un 0), el ancho,
    /// los decimales y el lado, que también es una letra, o un 0 si no hay ancho.
    fn como(&mut self, r: TExpr, args: &[Arg], pos: Pos) -> TExpr {
        let (como, ancho, decimales) = medidas::abre(args).expect("lo ha mirado el analizador");
        let en = args[0].pos;
        let es_numero = matches!(self.base(&r.ty), TN::Int(_) | TN::Float(_));
        let que = if como.decimales != Cuanto::Nada { Some('.') } else { como.base };
        let lado = como.lado.unwrap_or(if es_numero { '>' } else { '<' });
        let lado = if como.ancho == Cuanto::Nada { None } else { Some(lado) };
        let letra = |t: &Self, c: Option<char>| t.mk(TK::Int(c.map_or(0, |c| c as i128)), TN::Int(IntT { con_signo: false, bits: 8 }), en);
        let mut medida = |m: Cuanto, a: Option<&Arg>| match (m, a) {
            (Cuanto::Dada, Some(a)) => {
                let x = self.expr(&a.expr, Some(&TN::Int(U64)), false, false);
                self.coercer(x, &TN::Int(U64), a.pos)
            }
            (Cuanto::Escrita(n), _) => self.mk(TK::Int(n as i128), TN::Int(U64), en),
            _ => self.mk(TK::Int(0), TN::Int(U64), en),
        };
        let (ancho, decimales) = (medida(como.ancho, ancho), medida(como.decimales, decimales));
        let args = vec![letra(self, que), ancho, decimales, letra(self, lado)];
        self.mk(TK::Metodo { nombre: COMO.into(), recv: caja(r), args }, TN::Text, pos)
    }

    /// Con `en`, el de un `match mut`, cada nombre es otro nombre de una parte de ese lugar: no se liga nada.
    fn patron(&mut self, p: &Patron, t: &TN, copia: bool, en: Option<&TExpr>) -> TPatron {
        match &p.k {
            PatronK::Wild => TPatron::Comodin,
            PatronK::Bind(n) if en.is_some() => {
                let v = self.declarar(n, t.clone(), true, Clase::Mut, p.pos);
                self.otros.extend(en.map(|l| (v, l.clone())));
                TPatron::Comodin
            }
            PatronK::Bind(n) => {
                // Un número se guarda él, y no dónde está: así se sabe que es el mismo que se miró.
                let suya = copia || matches!(self.base(t), TN::Int(_) | TN::Float(_) | TN::Bool);
                TPatron::Liga(self.declarar(n, t.clone(), false, if suya { Clase::Propia } else { Clase::Vista }, p.pos))
            }
            PatronK::Lit(l) => TPatron::Lit(l.clone()),
            PatronK::Rango(..) => p.tramo().map_or(TPatron::Comodin, |(de, a)| TPatron::Rango(de, a)),
            PatronK::Varios(v) => TPatron::Varios(v.iter().map(|s| self.patron(s, t, copia, en)).collect()),
            PatronK::Variant { nombre, subs, .. } => {
                let bt = self.base(t);
                let (idx, campos) = match (&bt, nombre.as_str()) {
                    (TN::Opt(a), "Some") => (1, vec![(**a).clone()]),
                    (TN::Opt(_), _) => (0, vec![]),
                    (TN::Res(a, _), "Ok") => (0, vec![(**a).clone()]),
                    (TN::Res(_, b), _) => (1, vec![(**b).clone()]),
                    (TN::Enum(en), _) => self.variante_de(en, nombre).unwrap_or((0, vec![])),
                    _ => (0, vec![]),
                };
                let subs = subs.iter().zip(&campos).enumerate().map(|(k, (s, ft))| {
                    let suyo = en.map(|l| TExpr { k: TK::Carga(caja(l.clone()), idx, k), ty: ft.clone(), pos: l.pos });
                    self.patron(s, ft, copia, suyo.as_ref())
                }).collect();
                TPatron::Variante(idx, subs)
            }
        }
    }

    /// El bloque de un `[v for x in l]`. Si nadie dice el tipo de la lista, lo dice lo que se mete (`mete_en_cada`), que va
    /// detrás de ella.
    fn cada(&mut self, b: &Bloque, para: &Expr, esp: Option<&TN>) -> TBloque {
        let el = match esp.map(|t| self.base(t)) {
            Some(TN::List(a)) => *a,
            _ => TN::Desconocido,
        };
        self.ambitos.push(HashMap::new());
        let id = self.declarar(CADA, lista(el), true, Clase::Propia, b.pos);
        let para = self.expr(para, None, true, false);
        let ty = self.locales[id].ty.clone();
        let vacia = self.mk(TK::Lista(vec![]), ty.clone(), b.pos);
        let cola = b.cola.as_ref().map(|c| caja(self.expr(c, None, true, false)));
        self.ambitos.pop();
        TBloque { stmts: vec![TStmt::Let(id, vacia), TStmt::Expr(para)], cola, ty }
    }

    fn mete_en_cada(&mut self, recv: &Expr, v: &Expr, pos: Pos) -> TExpr {
        let id = self.buscar(CADA).expect("la hace `cada`");
        let el = if let TN::List(a) = &self.locales[id].ty { (**a).clone() } else { TN::Desconocido };
        let x = self.expr(v, Some(&el).filter(|t| **t != TN::Desconocido), true, false);
        let el = if el == TN::Desconocido { x.ty.clone() } else { el };
        let x = self.coercer(x, &el, v.pos);
        self.locales[id].ty = lista(el);
        let r = self.expr(recv, None, false, false);
        self.mk(TK::Metodo { nombre: "push".into(), recv: caja(r), args: vec![x] }, TN::Unit, pos)
    }

    /// El bloque de un `sum(v for x in l)` o un `count(…)`. El tipo de la suma lo dice lo que se suma (`suma_en`), que va
    /// detrás de ella.
    fn suma(&mut self, b: &Bloque, para: &Expr) -> TBloque {
        let [Stmt::Let { valor: cero, .. }, ..] = &b.stmts[..] else { unreachable!("lo hace el analizador") };
        self.ambitos.push(HashMap::new());
        let id = self.declarar(HAY, TN::Desconocido, true, Clase::Propia, b.pos);
        let para = self.expr(para, None, true, false);
        let ty = self.locales[id].ty.clone();
        let cero = self.expr(cero, Some(&ty), true, false);
        let cola = b.cola.as_ref().map(|c| caja(self.expr(c, None, true, false)));
        self.ambitos.pop();
        TBloque { stmts: vec![TStmt::Let(id, cero), TStmt::Expr(para)], cola, ty }
    }

    /// Lo que guarda cada vuelta de un `max(v for x in l)` o un `min(…)`: del tipo que diga el sitio o, si no lo dice, del de `v`.
    fn mayor(&mut self, b: &Bloque, v: &Expr, esp: Option<&TN>) -> TBloque {
        let x = self.expr(v, esp, false, false);
        let ty = esp.cloned().unwrap_or_else(|| if x.ty == TN::Never { TN::Int(I64) } else { self.base(&x.ty) });
        let x = self.coercer(x, &ty, v.pos);
        let id = self.buscar(HAY).expect("la hace `primero`");
        self.locales[id].ty = opt(ty.clone());
        self.ambitos.push(HashMap::new());
        let id = self.declarar(MIRADO, ty, false, Clase::Propia, v.pos);
        let da = b.cola.as_ref().map(|c| caja(self.expr(c, None, true, false)));
        self.ambitos.pop();
        let ty = da.as_ref().map_or(TN::Unit, |d| d.ty.clone());
        TBloque { stmts: vec![TStmt::Let(id, x)], cola: da, ty }
    }

    /// El bloque de un `first(v for x in l)`, un `max(…)` o un `min(…)`: un `Option` de lo que diga el sitio al que va o, si no lo dice, de lo que sea `v`.
    fn primero(&mut self, b: &Bloque, para: &Expr, esp: Option<&TN>) -> TBloque {
        let [Stmt::Let { valor: nada, .. }, ..] = &b.stmts[..] else { unreachable!("lo hace el analizador") };
        let suyo = esp.map(|t| self.base(t)).filter(|t| matches!(t, TN::Opt(_))).unwrap_or(opt(TN::Desconocido));
        self.ambitos.push(HashMap::new());
        let id = self.declarar(HAY, suyo, true, Clase::Propia, b.pos);
        let para = self.expr(para, None, true, false);
        let ty = self.locales[id].ty.clone();
        let nada = self.expr(nada, Some(&ty), true, false);
        let cola = b.cola.as_ref().map(|c| caja(self.expr(c, None, true, false)));
        self.ambitos.pop();
        TBloque { stmts: vec![TStmt::Let(id, nada), TStmt::Expr(para)], cola, ty }
    }

    fn primero_en(&mut self, destino: &Expr, valor: &Expr, pos: Pos) -> TStmt {
        let id = self.buscar(HAY).expect("la hace `primero`");
        let esp = self.locales[id].ty.clone();
        let v = self.expr(valor, Some(&esp), true, false);
        self.locales[id].ty = v.ty.clone();
        TStmt::Asigna(self.expr(destino, None, false, false), v, pos)
    }

    fn suma_en(&mut self, destino: &Expr, v: &Expr, pos: Pos) -> TStmt {
        let esp = es_la_cuenta(destino, v).then_some(TN::Int(U64));
        let x = self.expr(v, esp.as_ref(), false, false);
        let ty = match self.base(&x.ty) {
            TN::Int(t) if self.con_num => TN::Int(t),
            TN::Int(t) => TN::Int(IntT { bits: 64, ..t }),
            TN::Float(b) => TN::Float(b),
            _ => TN::Int(I64),
        };
        let x = self.coercer(x, &ty, v.pos);
        let id = self.buscar(HAY).expect("la hace `suma`");
        self.locales[id].ty = ty.clone();
        let (d, a) = (self.expr(destino, None, false, false), self.expr(destino, None, false, false));
        let suma = self.mk(TK::Arit("+", caja(a), caja(x)), ty, pos);
        TStmt::Asigna(d, suma, pos)
    }

    fn bloque(&mut self, b: &Bloque, esp: Option<&TN>, consume: bool, returning: bool) -> TBloque {
        let pista = std::mem::take(&mut self.pista);
        if let Some(c) = b.cada() {
            return self.cada(b, c.para, esp);
        }
        if let Some(("sum" | "count", c)) = b.resume() {
            return self.suma(b, c.para);
        }
        if let Some(c) = b.primero() {
            return self.primero(b, c.para, esp);
        }
        if let Some((_, v)) = b.mayor() {
            return self.mayor(b, v, esp);
        }
        self.ambitos.push(HashMap::new());
        let mut stmts = Vec::new();
        let mut diverge = false;
        for s in &b.stmts {
            if let Stmt::Alias { nombre, lugar, pos } = s {
                self.alias(nombre, lugar, *pos, &mut stmts);
                diverge = false;
                continue;
            }
            let t = self.stmt(s);
            diverge = match &t {
                TStmt::Devuelve(..) | TStmt::Sale(_) => true,
                TStmt::Expr(e) => e.ty == TN::Never,
                _ => false,
            };
            stmts.push(t);
        }
        self.pista = pista && b.cola.is_some();
        let cola = b.cola.as_ref().map(|c| caja(self.expr(c, esp, consume, returning)));
        self.ambitos.pop();
        let ty = match &cola {
            Some(c) => c.ty.clone(),
            None if diverge => TN::Never,
            None => TN::Unit,
        };
        TBloque { stmts, cola, ty }
    }

    fn stmt(&mut self, s: &Stmt) -> TStmt {
        match s {
            Stmt::Alias { .. } => unreachable!("lo hace `bloque`"),
            Stmt::Let { nombre, mutable, ann, valor, pos } => {
                let at = ann.get().map(|a| self.tn(a));
                // `let y = x`, con una `x` que se puede sacar de un `match`, la mira. Solo la saca si `y` va a cambiar.
                let mirada = if let ExprK::Var(n) = &valor.k { self.buscar(n) } else { None }
                    .filter(|id| !*mutable || self.base(&self.locales[*id].ty) == TN::Text)
                    .and_then(|id| self.sacan.remove_entry(&id));
                let suyo = at.is_none().then(|| (valor.pos, format!("{}{nombre}", if *mutable { "mut " } else { "" })));
                let de_fuera = std::mem::replace(&mut self.nace, suyo);
                let v = self.expr(valor, at.as_ref(), true, false);
                self.nace = de_fuera;
                self.sacan.extend(mirada);
                let (v, ty) = match at {
                    Some(t) => (self.coercer(v, &t, *pos), t),
                    None => {
                        let ty = v.ty.clone();
                        (v, ty)
                    }
                };
                // Guardar un préstamo (`ref lugar`, o una variable que ya es préstamo) es guardar su dirección.
                let v = match v.k {
                    TK::Local(i, Uso::Copia) if self.locales[i].clase == Clase::Vista => TExpr { k: TK::Ref(caja(TExpr { k: TK::Local(i, Uso::Lee), ..v.clone() })), ..v },
                    _ => v,
                };
                // Lo que devuelve como puntero una función con región, también se guarda como préstamo.
                let v = match &v.k {
                    TK::Llamada(n, _) if self.fns.get(sin_tipos(n)).is_some_and(|f| f.ret_region.is_some()) && self.base(&v.ty) != TN::Text => {
                        TExpr { k: TK::Ref(caja(v.clone())), ..v }
                    }
                    _ => v,
                };
                // Un texto prestado en una variable que se puede cambiar lleva su propia cabecera: lo que cambia no es el otro.
                let v = match v.k {
                    TK::Ref(l) if *mutable && self.base(&v.ty) == TN::Text => TExpr { k: TK::VistaDe(l), ty: v.ty, pos: v.pos },
                    _ => v,
                };
                let clase = if matches!(v.k, TK::Ref(_)) { Clase::Vista } else { Clase::Propia };
                let id = self.declarar(nombre, ty, *mutable, clase, *pos);
                TStmt::Let(id, v)
            }
            Stmt::Abre { tipo, campos, valor, .. } => {
                let v = self.expr(valor, None, true, false);
                let TN::Rec(r) = self.base(&v.ty) else {
                    self.e0901(valor.pos, format!("no se puede saber qué {tipo} se abre aquí"));
                    return TStmt::Expr(v);
                };
                let tipos = self.campos_de(&r);
                let mut ids = Vec::new();
                for c in campos {
                    let Some(i) = tipos.iter().position(|(n, _)| *n == c.campo) else { continue };
                    // `_` no se puede nombrar: su valor muere al acabar el bloque, como el de una variable sin usar.
                    ids.push((i, self.declarar(c.var.as_deref().unwrap_or("_"), tipos[i].1.clone(), c.mutable, Clase::Propia, c.pos)));
                }
                TStmt::Abre(ids, v)
            }
            Stmt::Assign { destino: d @ Expr { k: ExprK::Var(n), .. }, valor: Expr { k: ExprK::Bin { der, .. }, .. }, pos } if n == HAY => self.suma_en(d, der, *pos),
            Stmt::Assign { destino: d @ Expr { k: ExprK::Var(n), .. }, valor: valor @ Expr { k: ExprK::Call { .. }, .. }, pos } if n == HAY => self.primero_en(d, valor, *pos),
            Stmt::Assign { destino, valor, pos } => {
                let d = self.expr(destino, None, false, false);
                let dt = d.ty.clone();
                if let ExprK::Bin { op, izq, der } = &valor.k
                    && op == "+" && es_a_medias(destino, valor)
                    && let base @ TN::List(_) = self.base(&dt)
                    && self.lleva_memoria(&base)
                {
                    // Los elementos de la otra lista pasan a esta.
                    let a = self.expr(izq, None, false, false);
                    let b = self.expr(der, Some(&base), true, false);
                    let b = self.coercer(b, &base, der.pos);
                    let v = self.mk(TK::Concat(caja(a), caja(b)), base, valor.pos);
                    let v = self.coercer(v, &dt, *pos);
                    return TStmt::Asigna(d, v, *pos);
                }
                let v = self.expr(valor, Some(&dt), true, false);
                let v = self.coercer(v, &dt, *pos);
                TStmt::Asigna(d, v, *pos)
            }
            Stmt::Return { valor, pos } => {
                let ret = self.ret.clone();
                let prestado = self.ret_prestado;
                let v = valor.as_ref().map(|v| {
                    let x = self.expr(v, Some(&ret), !prestado, true);
                    let p = x.pos;
                    let x = self.coercer(x, &ret, p);
                    if prestado { self.hoja_prestada(x) } else { x }
                });
                TStmt::Devuelve(v, *pos)
            }
            Stmt::Sale { a, .. } => TStmt::Sale(*a),
            Stmt::Expr { expr, .. } => {
                descarta(expr, &mut self.descartados);
                TStmt::Expr(self.expr(expr, None, true, false))
            }
        }
    }

    fn contrato(&mut self, c: &Contrato) -> TContrato {
        let e = self.expr(&c.expr, Some(&TN::Bool), false, false);
        let texto = c.frase.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| fmt_expr(&c.expr));
        TContrato { expr: e, frase: c.frase.clone(), texto, pos: c.expr.pos }
    }

    fn funcion(&mut self, f: &Funcion) -> TFuncion {
        self.esta = Some(f.nombre.clone());
        self.locales.clear();
        self.otros.clear();
        self.olds.clear();
        self.ambitos = vec![HashMap::new()];
        self.ret = self.tn(&f.ret);
        self.con_num = !f.numeros.is_empty();
        for p in &f.params {
            let t = self.tn(&p.tipo);
            let clase = match p.modo {
                Modo::Own => Clase::Propia,
                Modo::Ref => Clase::Ref,
                Modo::Mut => Clase::Mut,
            };
            self.declarar(&p.nombre, t, p.modo == Modo::Mut, clase, p.pos);
        }
        let requires = f.requires.iter().map(|c| self.contrato(c)).collect();
        let mut resultado = None;
        let ensures = if f.ensures.is_empty() {
            vec![]
        } else {
            self.ambitos.push(HashMap::new());
            let r = self.ret.clone();
            resultado = Some(self.declarar("result", r, false, Clase::Vista, f.pos));
            let v = f.ensures.iter().map(|c| self.contrato(c)).collect();
            self.ambitos.pop();
            v
        };
        let pos_ret = f.cuerpo.cola.as_ref().map(|c| c.pos).unwrap_or(f.pos);
        let ret = self.ret.clone();
        self.ret_prestado = f.ret_region.is_some();
        let mut cuerpo = self.bloque(&f.cuerpo, Some(&ret), !self.ret_prestado, true);
        if let Some(c) = cuerpo.cola.take() {
            let c = self.coercer(*c, &ret, pos_ret);
            cuerpo.cola = Some(caja(if self.ret_prestado { self.hoja_prestada(c) } else { c }));
        }
        TFuncion {
            nombre: f.nombre.clone(),
            params: f.params.iter().map(|p| p.modo).collect(),
            ret,
            ret_prestado: self.ret_prestado,
            pos_ret,
            locales: std::mem::take(&mut self.locales),
            requires,
            ensures,
            olds: std::mem::take(&mut self.olds),
            resultado,
            cuerpo,
            pos: f.pos,
        }
    }
}

/// Si lo que dan las ramas no es todo del mismo tipo.
fn distintos<'a>(tipos: impl IntoIterator<Item = &'a TN>) -> bool {
    let mut son = tipos.into_iter().filter(|t| **t != TN::Never);
    son.next().is_some_and(|uno| son.any(|t| t != uno))
}

/// Un bloque que hace lo mismo y no da nada.
fn tira(mut b: TBloque) -> TBloque {
    if let Some(c) = b.cola.take() {
        if b.ty != TN::Never {
            b.ty = TN::Unit;
        }
        b.stmts.push(TStmt::Expr(*c));
    }
    b
}

/// `{ x; }`
fn tirado(x: TExpr) -> TExpr {
    if matches!(x.ty, TN::Unit | TN::Never) {
        return x;
    }
    let pos = x.pos;
    TExpr { k: TK::Bloque(TBloque { stmts: vec![TStmt::Expr(x)], cola: None, ty: TN::Unit }), ty: TN::Unit, pos }
}

/// Tipa un programa que el comprobador ya aceptó.
pub fn tipar(p: &Programa) -> Result<TPrograma, Vec<Diag>> {
    let mut t = Tipador {
        registros: HashMap::new(),
        enums: HashMap::new(),
        enums_gen: HashMap::new(),
        sub: Sub::new(),
        params: vec![],
        fallos: 0,
        copias: RefCell::new(BTreeMap::new()),
        pedidas: HashSet::new(),
        pendientes: VecDeque::new(),
        esta: None,
        llaman: HashSet::new(),
        refinados: HashMap::new(),
        fns: HashMap::new(),
        recursos: HashMap::new(),
        errores: vec![],
        locales: vec![],
        ambitos: vec![],
        ret: TN::Unit,
        ret_prestado: false,
        olds: vec![],
        otros: HashMap::new(),
        con_num: false,
        descartados: HashSet::new(),
        nace: None,
        abiertos: vec![],
        pista: false,
        compara: false,
        sacan: HashMap::new(),
        fijas: vec![],
    };
    for it in &p.items {
        match it {
            Item::Fn(f) => {
                t.fns.insert(f.nombre.clone(), f);
            }
            Item::Externa(x) => {
                t.fns.insert(x.f.nombre.clone(), &x.f);
            }
            Item::Const(_) => {}
            Item::Recurso(r) => {
                t.recursos.insert(r.nombre.clone(), r.cierre.clone());
            }
            Item::Registro(r) => {
                t.registros.insert(r.nombre.clone(), r);
            }
            Item::Refinado(r) => {
                t.refinados.insert(r.nombre.clone(), r);
            }
            Item::Enum(e) => {
                t.enums.insert(e.nombre.clone(), vec![]);
                if !e.tipos.is_empty() {
                    t.enums_gen.insert(e.nombre.clone(), e);
                }
            }
        }
    }
    for (n, _) in preludio() {
        t.enums.insert(n, vec![]);
    }
    // Con todos los nombres conocidos, los campos de cada variante.
    let mut enums = Vec::new();
    for (n, vs) in preludio() {
        let vs: VariantesN = vs.iter().map(|(v, f)| (v.clone(), f.iter().map(|(c, ty)| (c.clone(), t.tn_de_ty(ty))).collect())).collect();
        enums.push((n, vs));
    }
    for it in &p.items {
        if let Item::Enum(e) = it && e.tipos.is_empty() {
            let vs = e.variantes.iter().map(|v| (v.nombre.clone(), v.campos.iter().map(|c| (c.nombre.clone(), t.tn(&c.tipo))).collect())).collect();
            enums.push((e.nombre.clone(), vs));
        }
    }
    for (n, vs) in &enums {
        t.enums.insert(n.clone(), vs.clone());
    }
    let mut refinados = Vec::new();
    for it in &p.items {
        if let Item::Refinado(r) = it {
            t.locales.clear();
            t.ambitos = vec![HashMap::new()];
            let base = t.tn(&r.base);
            t.declarar("value", base.clone(), false, Clase::Vista, r.pos);
            let pred = t.expr(&r.pred, Some(&TN::Bool), false, false);
            refinados.push(TRefinado { nombre: r.nombre.clone(), base, pred, locales: std::mem::take(&mut t.locales) });
        }
    }
    let mut funciones = Vec::new();
    for it in &p.items {
        match it {
            Item::Fn(f) if f.tipos.is_empty() => funciones.push(t.funcion(f)),
            Item::Const(c) if constantes::es_compuesta(&c.tipo) => {
                let ty = t.tn(&c.tipo);
                t.fijo(&c.valor, &ty);
            }
            _ => {}
        }
    }
    funciones.extend(t.copias_pedidas());
    t.las_que_nadie_llama(p);
    if !t.errores.is_empty() {
        return Err(t.errores);
    }
    let mut registros: Vec<(String, Vec<(String, TN)>)> = p.items.iter().filter_map(|i| match i {
        Item::Registro(r) if r.tipos.is_empty() => Some((r.nombre.clone(), t.campos_de(&r.nombre))),
        _ => None,
    }).collect();
    // Las copias de registros y enumeraciones; mirar sus campos puede apuntar otras.
    let mut hechas = HashSet::new();
    loop {
        let faltan: Vec<(String, String)> = t.copias.borrow().iter()
            .filter(|(n, _)| !n.contains('?') && !hechas.contains(*n)).map(|(n, (b, _))| (n.clone(), b.clone())).collect();
        if faltan.is_empty() {
            break;
        }
        for (n, base) in faltan {
            if t.sin_fin(&n, hechas.len()) {
                let pos = p.items.iter().find(|i| i.nombre() == base).map(|i| i.pos()).unwrap_or(p.pos);
                t.e1403(&base, pos);
                return Err(t.errores);
            }
            if t.registros.contains_key(&base) {
                registros.push((n.clone(), t.campos_de(&n)));
            } else {
                enums.push((n.clone(), t.variantes_de(&n)));
            }
            hechas.insert(n);
        }
    }
    let externas = p.items.iter().filter_map(|i| match i {
        Item::Externa(x) => Some(TExterna {
            nombre: x.f.nombre.clone(),
            simbolo: x.simbolo.clone(),
            lib: x.lib.clone(),
            params: x.f.params.iter().map(|p| (p.modo, t.tn(&p.tipo))).collect(),
            ret: t.tn(&x.f.ret),
            pos: x.f.pos,
        }),
        _ => None,
    }).collect();
    let recursos = p.items.iter().filter_map(|i| match i {
        Item::Recurso(r) => Some(TRecurso { nombre: r.nombre.clone(), cierre: r.cierre.clone(), lib: r.lib.clone(), pos: r.pos }),
        _ => None,
    }).collect();
    let enums = enums.into_iter().map(|(n, vs)| (n, vs.into_iter().map(|(v, f)| (v, f.into_iter().map(|(_, t)| t).collect())).collect())).collect();
    let mut prog = TPrograma {
        nombre: p.nombre.clone(), nivel: p.nivel, funciones, registros, enums, refinados, externas, recursos, fijas: t.fijas,
        recursivas: recursivas(&t.llaman), medidas: HashMap::new(),
    };
    // Lo que no cabe en la pila no se puede usar. Se dice del primero que no cabe, y no de los que lo llevan dentro.
    let mut mal = vec![];
    let todos: Vec<TN> = prog.registros.iter().map(|r| TN::Rec(r.0.clone())).chain(prog.enums.iter().map(|e| TN::Enum(e.0.clone()))).collect();
    for x in todos {
        prog.mide(&x);
        if prog.tam(&x).0 > PILA && !prog.casos(&x).iter().flatten().any(|t| prog.lleva_uno_enorme(t)) {
            let n = x.nombre();
            let pos = p.items.iter().find(|i| i.nombre() == sin_tipos(&n)).map_or(p.pos, |i| i.pos());
            let arreglo = Arreglo::nuevo("usar_lista", "pasa a una List lo que más ocupa, que vive en el montón (pide alloc)");
            mal.push(Diag::nuevo("E0702", "tipo_desconocido", format!("un valor de '{n}' ocupa más de 256 MB, y vive en la pila"), pos).con(vec![arreglo]));
        }
    }
    if mal.is_empty() { Ok(prog) } else { Err(mal) }
}
