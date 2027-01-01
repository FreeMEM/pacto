//! El árbol de un programa Pacto. Cada nodo lleva la posición del mismo token que le da el prototipo de Python,
//! porque los diagnósticos y la traza la citan.

use crate::Pos;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub struct Programa {
    pub nombre: String,
    pub nivel: i128,
    /// Los `use` de la cabecera, en orden.
    pub usos: Vec<Uso>,
    pub items: Vec<Item>,
    pub pos: Pos,
}

/// `use a.b.c` (lo público de `c` como `c.nombre`) o `use a.b.c.{x, Y}` (esos nombres sin prefijo).
#[derive(Debug, Clone)]
pub struct Uso {
    pub ruta: Vec<String>,
    pub nombres: Option<Vec<(String, Pos)>>,
    pub pos: Pos,
}

impl Uso {
    pub fn modulo(&self) -> String {
        self.ruta.join(".")
    }

    /// El nombre con el que se usa el módulo: su último tramo.
    pub fn alias(&self) -> &str {
        self.ruta.last().map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone)]
pub enum Item {
    Fn(Funcion),
    Registro(Registro),
    Refinado(Refinado),
    Enum(Enumeracion),
    /// Una función de fuera, declarada en un bloque `extern` (F7).
    Externa(Externa),
    /// `type X drop f;` en un bloque `extern`: un puntero del que solo se sabe cómo se cierra.
    Recurso(Recurso),
    /// `const RELOJ: U64 = 3579545;`.
    Const(Constante),
}

/// Una constante. Donde se usa queda su valor, un `ExprK::Cte` (ver `constantes.rs`).
#[derive(Debug, Clone)]
pub struct Constante {
    pub nombre: String,
    pub publica: bool,
    pub tipo: Tipo,
    pub valor: Expr,
    pub pos: Pos,
}

/// Una función de una biblioteca de C. `f` es su firma, con el cuerpo vacío.
#[derive(Debug, Clone)]
pub struct Externa {
    pub f: Funcion,
    pub lib: String,
    /// Su nombre en la biblioteca (el de `f` lleva delante el del módulo).
    pub simbolo: String,
}

#[derive(Debug, Clone)]
pub struct Recurso {
    pub nombre: String,
    pub lib: String,
    /// La función de C que lo cierra.
    pub cierre: String,
    pub pos: Pos,
}

impl Item {
    /// Sus parámetros de tipo (F8).
    pub fn tipos(&self) -> &[(String, Pos)] {
        match self {
            Item::Fn(x) => &x.tipos,
            Item::Registro(x) => &x.tipos,
            Item::Enum(x) => &x.tipos,
            _ => &[],
        }
    }

    pub fn nombre(&self) -> &str {
        match self {
            Item::Fn(x) => &x.nombre,
            Item::Registro(x) => &x.nombre,
            Item::Refinado(x) => &x.nombre,
            Item::Enum(x) => &x.nombre,
            Item::Externa(x) => &x.f.nombre,
            Item::Recurso(x) => &x.nombre,
            Item::Const(x) => &x.nombre,
        }
    }

    pub fn pos(&self) -> Pos {
        match self {
            Item::Fn(x) => x.pos,
            Item::Registro(x) => x.pos,
            Item::Refinado(x) => x.pos,
            Item::Enum(x) => x.pos,
            Item::Externa(x) => x.f.pos,
            Item::Recurso(x) => x.pos,
            Item::Const(x) => x.pos,
        }
    }

    pub fn publica(&self) -> bool {
        match self {
            Item::Fn(x) => x.publica,
            Item::Registro(x) => x.publica,
            Item::Refinado(x) => x.publica,
            Item::Enum(x) => x.publica,
            Item::Const(x) => x.publica,
            Item::Externa(_) | Item::Recurso(_) => false,
        }
    }

    /// La clase como la nombra el prototipo: "fn", "record", "refined" o "enum".
    pub fn clase(&self) -> &'static str {
        match self {
            Item::Fn(_) => "fn",
            Item::Registro(_) => "record",
            Item::Refinado(_) => "refined",
            Item::Enum(_) => "enum",
            Item::Externa(_) => "fn",
            Item::Recurso(_) => "resource",
            Item::Const(_) => "const",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tipo {
    pub nombre: String,
    pub args: Vec<Tipo>,
    pub pos: Pos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    Own,
    Ref,
    Mut,
}

impl Modo {
    pub fn as_str(self) -> &'static str {
        match self {
            Modo::Own => "own",
            Modo::Ref => "ref",
            Modo::Mut => "mut",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Param {
    pub nombre: String,
    pub modo: Modo,
    /// `ref['a] T`: la región del préstamo (F3.3).
    pub region: Option<String>,
    pub tipo: Tipo,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Contrato {
    pub expr: Expr,
    pub frase: Option<String>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Funcion {
    pub nombre: String,
    pub publica: bool,
    pub params: Vec<Param>,
    /// Las regiones que declara: `fn f['a, 'b](...)` (F3.3).
    pub regiones: Vec<(String, Pos)>,
    /// Los parámetros de tipo: `fn f[A, B](...)` (F8), tras las regiones.
    pub tipos: Vec<(String, Pos)>,
    /// De esos, los que piden un tipo que se copia: `fn f[T: Copy](...)`.
    pub se_copian: Vec<String>,
    /// Los que piden un tipo que se ordena, con `<` y `==`: `fn f[T: Ord](...)`, `fn f[T: Copy + Ord](...)`.
    pub se_ordenan: Vec<String>,
    /// Los que son un número: `fn f[T: Num](...)`. Están también en los dos de arriba.
    pub numeros: Vec<String>,
    /// Y los que no son un tipo sino el tamaño de un `Array`: `fn f[N: Size](a: ref Array[U8, N])`.
    pub tamanos: Vec<String>,
    pub ret: Tipo,
    /// `-> ref['a] T`: devuelve un préstamo de los parámetros de esa región.
    pub ret_region: Option<String>,
    pub efectos: Vec<(String, Pos)>,
    pub requires: Vec<Contrato>,
    pub ensures: Vec<Contrato>,
    pub cuerpo: Bloque,
    pub doc: String,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Campo {
    pub nombre: String,
    pub tipo: Tipo,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Registro {
    pub nombre: String,
    pub publica: bool,
    /// `type Par[A, B] { ... }` (F8).
    pub tipos: Vec<(String, Pos)>,
    pub campos: Vec<Campo>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Refinado {
    pub nombre: String,
    pub publica: bool,
    pub base: Tipo,
    pub pred: Expr,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Variante {
    pub nombre: String,
    pub campos: Vec<Campo>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Enumeracion {
    pub nombre: String,
    pub publica: bool,
    /// `enum Arbol[T] { ... }` (F8).
    pub tipos: Vec<(String, Pos)>,
    pub variantes: Vec<Variante>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Bloque {
    pub stmts: Vec<Stmt>,
    pub cola: Option<Box<Expr>>,
    pub pos: Pos,
}

/// Un campo al abrir un registro: su nombre y la variable que se lo queda (`None` si es `_`).
#[derive(Debug, Clone)]
pub struct CampoAbierto {
    pub campo: String,
    pub var: Option<String>,
    pub mutable: bool,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    /// `ann`: su tipo, si está escrito. De un `let mut l = [];` lo pone `pacto_comprobar`, por lo primero que lo dice.
    Let { nombre: String, mutable: bool, ann: OnceLock<Tipo>, valor: Expr, pos: Pos },
    /// `let v = mut lugar;`: hasta que acaba el bloque, `v` es ese lugar, y se puede cambiar.
    Alias { nombre: String, lugar: Expr, pos: Pos },
    /// `let Par { primero, segundo: b } = p;`: abre un registro y se queda con todos sus campos.
    Abre { tipo: String, campos: Vec<CampoAbierto>, valor: Expr, pos: Pos },
    Assign { destino: Expr, valor: Expr, pos: Pos },
    Return { valor: Option<Expr>, pos: Pos },
    Sale { a: Salto, pos: Pos },
    Expr { expr: Expr, semi: bool, pos: Pos },
}

/// A dónde se va sin acabar el bloque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Salto {
    /// `break;`
    Rompe,
    /// `continue;`
    Sigue,
    /// Al `else` de un `if` que lleva varias condiciones, cuando no encaja un `let` que va detrás de otra. No se escribe.
    SiNo,
}

impl Param {
    /// En `main`, el parámetro que recibe lo que se escribe detrás del programa: un `List[Text]`.
    pub fn es_opciones(&self) -> bool {
        self.modo == Modo::Own && self.tipo.nombre == "List" && self.tipo.args.first().is_some_and(|a| a.nombre == "Text")
    }
}

/// El método que escribe un valor dentro de un `f"…"`: un texto, tal cual; lo demás, como `to_text`. No se puede escribir
/// en un programa.
pub const EN_TEXTO: &str = "{}";

/// El de uno que dice cómo: en `f"{x:>{ancho}.2}"`, `x.:(":>", ancho, ".2")` (`medidas::abre`).
pub const COMO: &str = ":";

/// `l[a..b]`, los elementos de `l` desde `a` hasta antes de `b`: el método `[` de `l`, que tampoco se puede escribir. El que falte,
/// en `l[a..]` o `l[..b]`, es un `Extremo`.
pub const TROZO: &str = "[";

/// `[v; n]`, una lista de `n` elementos iguales a `v`: el método `;` de `v`, que tampoco se puede escribir.
pub const LLENA: &str = ";";

/// La lista que llena un `[v for x in l]`, que tampoco se puede escribir: es un bloque que la hace, vacía, la llena con un
/// `for` y la da.
pub const CADA: &str = "[";

/// Lo escrito en un `[v for x in l if si]`; `para` es su `for`.
pub struct Cada<'e> {
    pub valor: &'e Expr,
    pub para: &'e Expr,
    pub si: Option<&'e Expr>,
}

/// Lo que contesta un `any(c for x in l)`, un `all(…)`, un `count(…)` o un `sum(…)`, que tampoco se puede escribir: es un
/// bloque que lo guarda, lo cambia en su `for` y lo da.
pub const HAY: &str = "(";

/// Los que llevan un `for` dentro.
pub const RESUMEN: [&str; 7] = ["any", "all", "count", "sum", "first", "max", "min"];

/// Lo de cada vuelta de un `max(v for x in l)` o un `min(…)`, que tampoco se puede escribir.
pub const MIRADO: &str = "for";

impl Bloque {
    /// Si es el bloque en que se convierte un `any(c for x in l)` u otro de los de `RESUMEN`: cuál y lo suyo.
    pub fn resume(&self) -> Option<(&'static str, Cada<'_>)> {
        let [Stmt::Let { nombre, .. }, Stmt::Expr { expr: para, .. }] = &self.stmts[..] else { return None };
        let (ExprK::For { cuerpo, .. }, true) = (&para.k, nombre == HAY) else { return None };
        let mut hace = cuerpo.stmts.first()?;
        let mut si = None;
        if let Stmt::Expr { expr, .. } = hace && expr.pregunta().is_none() {
            let ExprK::If { cond, then, .. } = &expr.k else { return None };
            si = Some(&**cond);
            hace = then.stmts.first()?;
        }
        match hace {
            Stmt::Assign { valor: Expr { k: ExprK::Bin { der, .. }, .. }, .. } => Some(("sum", Cada { valor: der, para, si })),
            Stmt::Assign { valor: Expr { k: ExprK::Call { args, .. }, .. }, .. } => {
                let v = &args.first()?.expr;
                let (cual, valor) = v.mayor().unwrap_or(("first", v));
                Some((cual, Cada { valor, para, si }))
            }
            Stmt::Expr { expr, .. } => {
                let ExprK::If { cond, .. } = &expr.k else { return None };
                Some((expr.pregunta()?, Cada { valor: cond, para, si }))
            }
            _ => None,
        }
    }

    /// Si es el bloque de un `first(v for x in l)`, un `max(…)` o un `min(…)`, que dan un `Option`.
    pub fn primero(&self) -> Option<Cada<'_>> {
        self.resume().filter(|r| matches!(r.0, "first" | "max" | "min")).map(|r| r.1)
    }

    /// Lo que lleva dentro una lista o un `Option` hechos con un `for`: `[v for x in l]`, `first(v for x in l)`, `max(…)` y `min(…)`.
    pub fn lleva(&self) -> Option<Cada<'_>> {
        self.cada().or_else(|| self.primero())
    }

    /// Lo de `Expr::mayor`, con su bloque.
    pub fn mayor(&self) -> Option<(&'static str, &Expr)> {
        let ([Stmt::Let { nombre, valor, .. }], Some(da)) = (&self.stmts[..], &self.cola) else { return None };
        match &da.k {
            ExprK::Method { nombre: cual, .. } if nombre == MIRADO => Some((if cual == "max" { "max" } else { "min" }, valor)),
            _ => None,
        }
    }

    /// Si es el bloque en que se convierte un `[v for x in l]`.
    pub fn cada(&self) -> Option<Cada<'_>> {
        let [Stmt::Let { nombre, .. }, Stmt::Expr { expr: para, .. }] = &self.stmts[..] else { return None };
        let ExprK::For { cuerpo, .. } = &para.k else { return None };
        let mut mete = cuerpo.stmts.first()?;
        let mut si = None;
        if let Stmt::Expr { expr: Expr { k: ExprK::If { cond, then, .. }, .. }, .. } = mete {
            si = Some(&**cond);
            mete = then.stmts.first()?;
        }
        match mete {
            Stmt::Expr { expr: Expr { k: ExprK::Method { args, .. }, .. }, .. } if nombre == CADA => Some(Cada { valor: &args.first()?.expr, para, si }),
            _ => None,
        }
    }
}

/// Si de un bloque no se llega nunca al final: sale con `return`, `break` o `continue` por todos los caminos.
pub fn bloque_sale(b: &Bloque) -> bool {
    b.stmts.iter().any(|s| match s {
        Stmt::Return { .. } | Stmt::Sale { .. } => true,
        Stmt::Expr { expr, .. } => expr.sale(),
        _ => false,
    }) || b.cola.as_ref().is_some_and(|c| c.sale())
}

impl Expr {
    /// Si es el `if` que mira cada vuelta de un `any(…)`, un `all(…)` o un `count(…)`, cuál de los tres.
    pub fn pregunta(&self) -> Option<&'static str> {
        let guarda = |b: &'_ Bloque| match b.stmts.first() {
            Some(Stmt::Assign { destino: d @ Expr { k: ExprK::Var(n), .. }, valor, .. }) if n == HAY => match &valor.k {
                ExprK::Bin { der, .. } => es_la_cuenta(d, der).then_some("count"),
                ExprK::Bool(_) => Some("any"),
                _ => None,
            },
            _ => None,
        };
        let ExprK::If { then, els, .. } = &self.k else { return None };
        guarda(then).or_else(|| els.as_ref().and_then(guarda).map(|_| "all"))
    }

    /// Si es lo que guarda cada vuelta de un `max(v for x in l)` o un `min(…)`: cuál y la `v`.
    pub fn mayor(&self) -> Option<(&'static str, &Expr)> {
        if let ExprK::Block(b) = &self.k { b.mayor() } else { None }
    }

    /// Una constante que es una `List`, un registro o un caso de una enumeración, o una parte de ella: está siempre en el mismo
    /// sitio del programa, y no es de nadie.
    pub fn es_fija(&self) -> bool {
        match &self.k {
            ExprK::Index { base, .. } | ExprK::Field { base, .. } => base.es_fija(),
            ExprK::Cte { tipo, .. } => tipo.nombre != "Array" && !matches!(self.escrito().k, ExprK::Int(_) | ExprK::Float(_) | ExprK::Str(_) | ExprK::Bool(_) | ExprK::Unary { .. }),
            _ => false,
        }
    }

    /// Si es un caso con datos, `Cosa.Algo(3)` o `(Cosa.Algo)(3)`: su enumeración, su nombre y ellos. La de `Some(3)` no tiene
    /// nombre.
    pub fn con_datos(&self) -> Option<(&str, &str, &[Arg])> {
        let (de, caso, args) = match &self.k {
            ExprK::Method { recv, nombre, args } => (Some(recv), nombre, args),
            ExprK::Call { callee, args } => match &callee.k {
                ExprK::Field { base, nombre } => (Some(base), nombre, args),
                ExprK::Var(n) if matches!(n.as_str(), "Some" | "Ok" | "Err") => (None, n, args),
                _ => return None,
            },
            _ => return None,
        };
        match de.map(|d| &d.k) {
            None => Some(("", caso, args)),
            Some(ExprK::Var(en)) => Some((en, caso, args)),
            _ => None,
        }
    }

    /// Una constante que es un caso sin datos de una enumeración: si se entrega, es como escribirlo ahí.
    pub fn es_sin_datos(&self) -> bool {
        matches!(self.k, ExprK::Cte { .. }) && matches!(self.escrito().k, ExprK::Field { .. } | ExprK::Var(_))
    }

    /// Lo que vale una constante, o esto mismo.
    pub fn escrito(&self) -> &Expr {
        match &self.k {
            ExprK::Cte { valor, .. } => valor.escrito(),
            _ => self,
        }
    }

    /// Si es el `match` de un `let` que va detrás de otra condición del mismo `if`: si no encaja, se hace el `else` de todas.
    pub fn es_seguido(&self) -> bool {
        let ExprK::Match { brazos, .. } = &self.k else { return false };
        matches!(brazos.last(), Some(Brazo { puesto: true, cuerpo: Expr { k: ExprK::Block(b), .. }, .. }) if matches!(b.stmts[..], [Stmt::Sale { a: Salto::SiNo, .. }]))
    }

    /// Si es el `match` en que se convierte un `f(x) in a..b`.
    pub fn es_in(&self) -> bool {
        matches!(&self.k, ExprK::Match { brazos, .. } if matches!(&brazos[..], [b] if matches!(&b.patron.k, PatronK::Bind(n) if n == "in")))
    }

    /// El lugar de un `match mut lugar`, si esto es lo que mira.
    pub fn con_mut(&self) -> Option<&Expr> {
        match &self.k {
            ExprK::Unary { op: "mut", expr } => Some(expr),
            _ => None,
        }
    }

    /// En `l[-k]`, con el número escrito, `k`: es el sitio que está a `k` del final.
    pub fn del_final(&self) -> Option<i128> {
        match &self.k {
            ExprK::Unary { op: "-", expr } => match expr.k {
                ExprK::Int(k) if (1..=i64::MAX as i128).contains(&k) => Some(k),
                _ => None,
            },
            _ => None,
        }
    }

    /// Lo mismo, en lo que va detrás de los dos puntos de `l[a..b]`: si no hay nada, es el final.
    pub fn hasta_el_final(&self) -> Option<i128> {
        if matches!(self.k, ExprK::Extremo) { Some(0) } else { self.del_final() }
    }

    /// ¿Es el `Array` de `Array.fill(…)`?
    pub fn es_array_fill(&self, metodo: &str) -> bool {
        metodo == "fill" && matches!(&self.k, ExprK::Var(n) if n == "Array")
    }

    /// Como `bloque_sale`, para un `if`, un `match` o un bloque.
    pub fn sale(&self) -> bool {
        match &self.k {
            ExprK::If { then, els: Some(e), .. } => bloque_sale(then) && bloque_sale(e),
            ExprK::Match { brazos, .. } => !brazos.is_empty() && brazos.iter().all(|b| b.cuerpo.sale()),
            ExprK::Block(b) | ExprK::Unsafe { cuerpo: b, .. } => bloque_sale(b),
            _ => false,
        }
    }
}

/// Si lo que se suma es el 1 de un `count(…)`, que no está escrito: está donde la variable.
pub fn es_la_cuenta(destino: &Expr, der: &Expr) -> bool {
    destino.pos == der.pos
}

/// Si `valor` es lo que hay en `destino` con una operación: `a[i] += x`, que el analizador escribe `a[i] = a[i] + x` con
/// las posiciones de lo escrito.
pub fn es_a_medias(destino: &Expr, valor: &Expr) -> bool {
    matches!(&valor.k, ExprK::Bin { izq, .. } if izq.pos == destino.pos)
}

impl Stmt {
    pub fn pos(&self) -> Pos {
        match self {
            Stmt::Let { pos, .. } | Stmt::Alias { pos, .. } | Stmt::Abre { pos, .. } | Stmt::Assign { pos, .. } | Stmt::Return { pos, .. } | Stmt::Sale { pos, .. } | Stmt::Expr { pos, .. } => *pos,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub k: ExprK,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub modo: Modo,
    pub expr: Expr,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Brazo {
    pub patron: Patron,
    /// `Some(x) if x > 3 => …`: si no se cumple, se sigue con el caso siguiente.
    pub si: Option<Expr>,
    pub cuerpo: Expr,
    pub pos: Pos,
    /// El de `_` de un `if let`, un `while let` o un `let … else`, que nadie ha escrito.
    pub puesto: bool,
}

impl Brazo {
    /// El `match` del `let` que va detrás de este en el mismo `if`.
    pub fn seguido(&self) -> Option<&Expr> {
        match &self.cuerpo.k {
            ExprK::Block(Bloque { stmts, cola: Some(c), .. }) if stmts.is_empty() && c.es_seguido() => Some(c),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ExprK {
    Int(i128),
    Float(f64),
    Str(String),
    Bool(bool),
    Unit,
    Var(String),
    /// Una constante: su nombre, su tipo y su valor ya calculado, un literal. La escribe `modulos.rs`.
    Cte { nombre: String, tipo: Tipo, valor: Arc<Expr> },
    /// `old(expr)`; `id` distingue cada `old` para guardar su valor al entrar en la función.
    Old { expr: Box<Expr>, id: u32 },
    /// `ref lugar`: un préstamo de solo lectura guardado en una variable (solo como valor de un `let`).
    Ref(Box<Expr>),
    List(Vec<Expr>),
    Block(Bloque),
    /// `unsafe "motivo" { }` (F7): el único sitio donde se llama a una función de fuera.
    Unsafe { motivo: String, cuerpo: Bloque },
    Unary { op: &'static str, expr: Box<Expr> },
    Bin { op: String, izq: Box<Expr>, der: Box<Expr> },
    Field { base: Box<Expr>, nombre: String },
    Index { base: Box<Expr>, idx: Box<Expr> },
    /// Lo que falta en `l[a..]` o en `l[..b]`. Solo está ahí.
    Extremo,
    Try(Box<Expr>),
    RecordLit { nombre: String, campos: Vec<(String, Expr, Pos)> },
    Call { callee: Box<Expr>, args: Vec<Arg> },
    Method { recv: Box<Expr>, nombre: String, args: Vec<Arg> },
    If { cond: Box<Expr>, then: Bloque, els: Option<Bloque> },
    Match { subj: Box<Expr>, brazos: Vec<Brazo> },
    While { cond: Box<Expr>, cuerpo: Bloque },
    /// `par`: es un `par for` (F6), con las listas de `with mut` en las que escribe cada vuelta.
    /// `cual`: en `for i, x in lista`, la `i`. `cambia`: en `for mut x in lista`, cada elemento se puede cambiar. `al_reves`: en
    /// `for x in lista reversed`, del último al primero. `paso`: el 4 de `for i in 0..n step 4`.
    For { cual: Option<String>, cambia: bool, var: String, inicio: Box<Expr>, fin: Option<Box<Expr>>, paso: Option<Box<Expr>>, al_reves: bool, cuerpo: Bloque, par: Option<Vec<(String, Pos)>> },
}

impl ExprK {
    /// El nombre de la clase de nodo en el prototipo ("var", "field", "if"…).
    pub fn clase(&self) -> &'static str {
        match self {
            ExprK::Int(_) => "int",
            ExprK::Float(_) => "float",
            ExprK::Str(_) => "str",
            ExprK::Bool(_) => "bool",
            ExprK::Unit => "unit",
            ExprK::Var(_) => "var",
            ExprK::Cte { .. } => "const",
            ExprK::Old { .. } => "old",
            ExprK::Ref(_) => "ref",
            ExprK::List(_) => "list",
            ExprK::Block(_) => "block",
            ExprK::Unsafe { .. } => "unsafe",
            ExprK::Unary { .. } => "unary",
            ExprK::Bin { .. } => "bin",
            ExprK::Field { .. } => "field",
            ExprK::Index { .. } => "index",
            ExprK::Extremo => "end",
            ExprK::Try(_) => "try",
            ExprK::RecordLit { .. } => "recordlit",
            ExprK::Call { .. } => "call",
            ExprK::Method { .. } => "method",
            ExprK::If { .. } => "if",
            ExprK::Match { .. } => "match",
            ExprK::While { .. } => "while",
            ExprK::For { .. } => "for",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lit {
    Int(i128),
    Str(String),
    Bool(bool),
}

#[derive(Debug, Clone)]
pub struct Patron {
    pub k: PatronK,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum PatronK {
    Wild,
    Bind(String),
    Lit(Lit),
    Variant { enumeracion: Option<String>, nombre: String, subs: Vec<Patron> },
    /// `1 | 2 | 3`: encaja si encaja alguno. Dentro no se liga ningún nombre (E0602).
    Varios(Vec<Patron>),
    /// `48..=57`, con el último incluido si es `true`, y `48..58`. Cada lado es un número o el nombre de una constante.
    Rango(Box<Patron>, Box<Patron>, bool),
}

impl Patron {
    /// Si liga la variable `n`.
    pub fn liga(&self, n: &str) -> bool {
        match &self.k {
            PatronK::Bind(m) => m == n,
            PatronK::Variant { subs, .. } => subs.iter().any(|s| s.liga(n)),
            _ => false,
        }
    }

    /// De qué número a cuál encaja, los dos incluidos: `7` va del 7 al 7, y `a..b`, hasta el de antes de `b`. Un número escrito
    /// no pasa del mayor `U64`, ni con el menos delante.
    pub fn tramo(&self) -> Option<(i128, i128)> {
        match &self.k {
            PatronK::Lit(Lit::Int(n)) => Some((*n, *n)),
            PatronK::Rango(de, a, incluido) => match (&de.k, &a.k) {
                (PatronK::Lit(Lit::Int(x)), PatronK::Lit(Lit::Int(y))) => Some((*x, if *incluido { *y } else { (y - 1).max(-(u64::MAX as i128)) })),
                _ => None,
            },
            _ => None,
        }
    }
}
