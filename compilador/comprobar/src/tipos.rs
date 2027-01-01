//! Tipos estáticos y las tablas del sistema (`pacto/tipos.py`).

use crate::tipado::IntT;
use pacto_sintaxis::ast::Tipo;
use pacto_sintaxis::Pos;
use std::fmt;

/// Cuántos elementos puede llevar un `Array`. Al cambiarlo, también en `propio/base.pacto` y `propio/constantes.pacto`.
pub use pacto_sintaxis::TOPE_DE_ARRAY;

/// Cuántas llamadas anidadas caben antes de parar con R0009, de funciones que acaban llamándose a sí mismas (`recursivas`).
pub const LLAMADAS: usize = 10_000;

/// Las que caben en WASM, donde la pila la pone quien lo ejecuta y no se puede agrandar (en node y en los navegadores, en
/// torno a 1 MB).
pub const LLAMADAS_EN_WASM: usize = 2000;

/// Un tipo estático. `None` (en `T`) significa "desconocido"; `IntLit` es un número sin tipo fijo aún.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Ty {
    pub name: String,
    pub args: Vec<T>,
}

pub type T = Option<Ty>;

pub fn ty(name: &str) -> Ty {
    Ty { name: name.into(), args: vec![] }
}

pub fn ty_args(name: &str, args: Vec<T>) -> Ty {
    Ty { name: name.into(), args }
}

pub fn intlit() -> Ty {
    ty("IntLit")
}

pub fn es_intlit(t: &T) -> bool {
    matches!(t, Some(x) if x.name == "IntLit" && x.args.is_empty())
}

/// Un número con decimales sin tipo fijo aún: vale como `F32` o `F64`, y `F64` si nada lo fija.
pub fn floatlit() -> Ty {
    ty("FloatLit")
}

pub fn es_floatlit(t: &T) -> bool {
    matches!(t, Some(x) if x.name == "FloatLit" && x.args.is_empty())
}

/// Los tipos con decimales (IEEE 754).
pub fn es_flotante(n: &str) -> bool {
    n == "F32" || n == "F64"
}

/// ¿Un entero o un decimal (con su literal sin tipo)?
pub fn es_numero(n: &str) -> bool {
    es_entero(n) || es_flotante(n) || n == "IntLit" || n == "FloatLit"
}

impl fmt::Display for Ty {
    /// El `repr` de `T` en el prototipo: sale en los mensajes.
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.name == "IntLit" {
            return write!(f, "un número entero");
        }
        if self.name == "FloatLit" {
            return write!(f, "un número con decimales");
        }
        if self.args.is_empty() {
            return write!(f, "{}", self.name);
        }
        // Dentro de otro tipo, un número escrito es el que será si nada dice otro: `[1, 2]` es una `List[I64]`.
        let a: Vec<String> = self.args.iter().map(|a| match a {
            None => "?".into(),
            Some(x) if x.name == "IntLit" => "I64".into(),
            Some(x) if x.name == "FloatLit" => "F64".into(),
            Some(x) => x.to_string(),
        }).collect();
        write!(f, "{}[{}]", self.name, a.join(", "))
    }
}

pub fn from_node(n: &Tipo) -> Ty {
    Ty { name: n.nombre.clone(), args: n.args.iter().map(|a| Some(from_node(a))).collect() }
}

/// Lo contrario, de un tipo que se sabe entero.
pub fn a_nodo(t: &Ty, pos: Pos) -> Tipo {
    Tipo { nombre: t.name.clone(), args: t.args.iter().flatten().map(|a| a_nodo(a, pos)).collect(), pos }
}

/// Si queda algo por saber, también dentro: lo que lleva un `[]` o un `None`.
pub fn le_falta(t: &T) -> bool {
    t.as_ref().is_none_or(|x| x.args.iter().any(le_falta))
}

/// `repr` de un tipo que puede ser desconocido.
pub fn rep(t: &T) -> String {
    t.as_ref().map(|x| x.to_string()).unwrap_or("None".into())
}

pub const INT_TYPES: [&str; 8] = ["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64"];
pub const KEY_KINDS: [&str; 6] = ["Console", "FsRead", "FsWrite", "Clock", "Run", "Listen"];
pub const KNOWN_EFFECTS: [&str; 10] =
    ["alloc", "console.print", "console.read", "fs.read", "fs.write", "clock.read", "process.run", "net.listen", "par", "extern"];

/// El tipo del que `x.wrap_i16()` deja los bits, si es uno de esos métodos.
pub fn envuelve(metodo: &str) -> Option<&'static str> {
    pide_entero(metodo, "wrap_")
}

/// El tipo de los números que lee `t.parse_u16()`, si es uno de esos métodos. `parse_int` es `parse_i64`.
pub fn lee_entero(metodo: &str) -> Option<&'static str> {
    if metodo == "parse_int" { Some("I64") } else { pide_entero(metodo, "parse_") }
}

/// El entero que pide un método como `to_i16`, que se llama con eso y el tipo en minúsculas.
pub fn pide_entero(metodo: &str, con: &str) -> Option<&'static str> {
    let t = metodo.strip_prefix(con)?;
    INT_TYPES.into_iter().find(|x| x.to_lowercase() == t)
}

/// El tipo en el que se juntan dos enteros, como en `tipado::juntos`; de otra cosa, el del primero.
pub fn juntos(a: &T, b: &T) -> T {
    let entero = |t: &T| t.as_ref().and_then(|x| IntT::de_nombre(&x.name));
    match (entero(a), entero(b)) {
        (Some(x), Some(y)) if IntT::comun(x, y).bits < 128 => Some(ty(&IntT::comun(x, y).nombre())),
        _ => a.clone(),
    }
}

pub fn es_entero(n: &str) -> bool {
    INT_TYPES.contains(&n)
}

pub fn es_llave_kind(n: &str) -> bool {
    KEY_KINDS.contains(&n)
}

pub fn es_builtin(n: &str) -> bool {
    es_entero(n) || es_flotante(n) || ["Bool", "Text", "()", "List", "Array", "Option", "Result", "Key"].contains(&n)
}

pub fn es_nombre_reservado(n: &str) -> bool {
    es_builtin(n) || es_llave_kind(n) || ["IoError", "RunError", "NetError", "NetEvent", "Some", "None", "Ok", "Err"].contains(&n)
}

/// Rango de cada tipo entero.
pub fn rango(n: &str) -> Option<(i128, i128)> {
    Some(match n {
        "U8" => (0, 255),
        "U16" => (0, 65535),
        "U32" => (0, u32::MAX as i128),
        "U64" => (0, u64::MAX as i128),
        "I8" => (-128, 127),
        "I16" => (-32768, 32767),
        "I32" => (i32::MIN as i128, i32::MAX as i128),
        "I64" => (i64::MIN as i128, i64::MAX as i128),
        _ => return None,
    })
}

/// Lo que se dice de un número escrito que no cabe en un tipo entero.
pub fn no_cabe_en(v: i128, tipo: &str) -> String {
    let (lo, hi) = rango(tipo).unwrap_or((i128::MIN, i128::MAX));
    format!("{v} no cabe en {tipo} ({lo}..{hi})")
}

/// Métodos de las llaves: (tipo de llave, método) -> (efecto, aridad, tipo devuelto).
pub fn metodo_llave(kind: &str, metodo: &str) -> Option<(Option<&'static str>, usize, Ty)> {
    let opt = |t: Ty| ty_args("Option", vec![Some(t)]);
    let res = |a: Ty, b: Ty| ty_args("Result", vec![Some(a), Some(b)]);
    Some(match (kind, metodo) {
        ("Console", "print") => (Some("console.print"), 1, ty("()")),
        // Como print, en la salida de errores.
        ("Console", "print_error") => (Some("console.print"), 1, ty("()")),
        ("Console", "read_line") => (Some("console.read"), 0, opt(ty("Text"))),
        ("FsRead", "read_text") => (Some("fs.read"), 1, res(ty("Text"), ty("IoError"))),
        ("FsRead", "list") => (Some("fs.read"), 1, res(ty_args("List", vec![Some(ty("Text"))]), ty("IoError"))),
        ("FsRead", "restrict") => (None, 1, ty_args("Key", vec![Some(ty("FsRead"))])),
        ("FsWrite", "write_text") => (Some("fs.write"), 2, res(ty("()"), ty("IoError"))),
        ("FsWrite", "restrict") => (None, 1, ty_args("Key", vec![Some(ty("FsWrite"))])),
        // Ficheros binarios: sus bytes tal cual, sin mirar si son texto.
        ("FsRead", "read_bytes") => (Some("fs.read"), 1, res(ty_args("List", vec![Some(ty("U8"))]), ty("IoError"))),
        ("FsWrite", "write_bytes") => (Some("fs.write"), 2, res(ty("()"), ty("IoError"))),
        // La ruta real de un fichero de la carpeta, para dársela a C (F7). Solo en `unsafe`.
        ("FsRead", "ruta_c") => (Some("fs.read"), 1, res(ty("Text"), ty("IoError"))),
        ("FsWrite", "ruta_c") => (Some("fs.write"), 1, res(ty("Text"), ty("IoError"))),
        ("Clock", "now_ms") => (Some("clock.read"), 0, ty("U64")),
        // Lanza un programa, espera a que acabe y da lo que ha escrito. Otro código que no sea 0 es un error.
        ("Run", "run") => (Some("process.run"), 2, res(ty("Text"), ty("RunError"))),
        // Lo mismo, y el programa lee por su entrada el tercer texto.
        ("Run", "run_with") => (Some("process.run"), 3, res(ty("Text"), ty("RunError"))),
        ("Run", "restrict") => (None, 1, ty_args("Key", vec![Some(ty("Run"))])),
        // La red (F9): una conexión es un número que no se repite.
        ("Listen", "listen") => (Some("net.listen"), 1, res(ty("()"), ty("NetError"))),
        // Todo lo que ha pasado, o nada si en esos milisegundos no pasa nada.
        ("Listen", "wait") => (Some("net.listen"), 1, ty_args("List", vec![Some(ty("NetEvent"))])),
        ("Listen", "send") => (Some("net.listen"), 2, res(ty("()"), ty("NetError"))),
        ("Listen", "close") => (Some("net.listen"), 1, ty("()")),
        ("Listen", "restrict") => (None, 1, ty_args("Key", vec![Some(ty("Listen"))])),
        _ => return None,
    })
}

/// Lo que recibe un método de `Key[Listen]` en su argumento `i`: números y bytes. Los de las demás llaves reciben textos,
/// salvo los que se miran aparte.
pub fn recibe_llave(kind: &str, metodo: &str, i: usize) -> Option<Ty> {
    match (kind, metodo, i) {
        ("Listen", "send", 1) => Some(ty_args("List", vec![Some(ty("U8"))])),
        ("Listen", ..) => Some(ty("U64")),
        _ => None,
    }
}

/// Las variantes de una enumeración: nombre y campos (nombre y tipo).
pub type Variantes = Vec<(String, Vec<(String, T)>)>;

/// Por qué no arranca un programa al que el sistema no le da una llave. `Run` hay que concederla: lo que se lanza no está
/// limitado a la carpeta de las llaves de disco. `Listen`, también: la persona dice qué puerta se abre.
pub fn no_concedida(kind: &str) -> String {
    let como = match kind {
        "Run" => ": lo que se lanza tiene todos tus permisos, así que se pide con --allow Run",
        "Listen" => ": abrir una puerta a la red se pide con --allow Listen=8080, o la que sea",
        _ => "",
    };
    format!("el sistema no concede la llave {kind}{como}")
}

/// Las enumeraciones del preludio: IoError, RunError, NetError y NetEvent.
pub fn preludio() -> Vec<(String, Variantes)> {
    let texto = |n: &str| (n.to_string(), Some(ty("Text")));
    let con = || ("con".to_string(), Some(ty("U64")));
    vec![(
        "IoError".into(),
        vec![
            ("NotFound".into(), vec![]),
            ("Denied".into(), vec![]),
            ("Invalid".into(), vec![texto("reason")]),
        ],
    ), (
        "RunError".into(),
        vec![
            ("NotFound".into(), vec![]),
            ("Denied".into(), vec![]),
            ("Invalid".into(), vec![texto("reason")]),
            ("Failed".into(), vec![("code".into(), Some(ty("U8"))), texto("out"), texto("err")]),
        ],
    ), (
        "NetError".into(),
        vec![
            ("InUse".into(), vec![]),
            ("Denied".into(), vec![]),
            ("Closed".into(), vec![]),
            ("Invalid".into(), vec![texto("reason")]),
        ],
    ), (
        "NetEvent".into(),
        vec![
            ("Open".into(), vec![con()]),
            ("Data".into(), vec![con(), ("bytes".into(), Some(ty_args("List", vec![Some(ty("U8"))])))]),
            ("Closed".into(), vec![con()]),
        ],
    )]
}
