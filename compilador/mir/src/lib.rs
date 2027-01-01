//! La MIR de Pacto: cada función es un grafo de bloques sobre lugares (variables con campos, índices y cargas de
//! variantes), con los movimientos y las liberaciones explícitos y **cada comprobación como instrucción** (`Check`),
//! para poder quitar en F3 las que se demuestren. `pacto-llvm` la convierte en LLVM IR.

mod aprovechar;
mod bajar;
mod demostrar;
mod mostrar;
mod par;

pub use aprovechar::aprovechar;
pub use bajar::bajar;
pub use demostrar::{demostrar, Informe, Quedan};
pub use mostrar::mostrar;
pub use par::{es_cuerpo_par, nombre_visible};
pub use pacto_comprobar::tipado::{Fijo, IntT, TPrograma, TN};
use pacto_sintaxis::Pos;

pub type LocalId = usize;
pub type BloqueId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseMir {
    /// El valor vive en la variable. Si necesita liberarse, lleva una bandera.
    Valor,
    /// La variable guarda la dirección del valor (parámetros `ref` y `mut`, vistas): leerla es leer lo apuntado.
    Puntero,
}

#[derive(Clone, Debug)]
pub struct LocalMir {
    pub nombre: String,
    pub ty: TN,
    pub clase: ClaseMir,
    /// Está escrita en el programa: no es un temporal ni lo que devuelve la función.
    pub escrita: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Proy {
    Campo(usize),
    Indice(Op),
    /// El campo `f` de la variante `v` (de una enumeración, `Option` o `Result`).
    Carga(usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lugar {
    pub local: LocalId,
    pub proy: Vec<Proy>,
}

impl Lugar {
    pub fn de(local: LocalId) -> Lugar {
        Lugar { local, proy: vec![] }
    }

    pub fn con(&self, p: Proy) -> Lugar {
        let mut l = self.clone();
        l.proy.push(p);
        l
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Int(i128, IntT),
    /// Un decimal de 32 o 64 bits (el de 32, ya redondeado).
    Float(f64, u8),
    Bool(bool),
    Unit,
    /// Un `CPtr` nulo del tipo dado.
    Nulo(TN),
}

/// Lo que se lee: un lugar (se carga el valor tal cual) o una constante.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Lugar(Lugar),
    Const(Const),
}

#[derive(Clone, Debug)]
pub enum ArgM {
    Valor(Op),
    Ref(Lugar),
    Mut(Lugar),
}

#[derive(Clone, Debug)]
pub enum Valor {
    Usa(Op),
    /// `+ - * / %` sin comprobar (la comprobación es un `Check` anterior). `%` de `MIN` entre `-1` da 0.
    Arit(&'static str, Op, Op, IntT),
    /// Comparación entre dos valores del tipo dado.
    Cmp(&'static str, Op, Op, TN),
    No(Op),
    /// De un entero a otro (el `Check::Rango` va antes si estrecha).
    Conv(Op, IntT, IntT),
    /// Los bits de un entero que caben en otro, sin comprobar nada: `x.wrap_i16()`.
    Recorta(Op, IntT, IntT),
    Texto(String),
    Concat(Op, Op),
    Lista(TN, Vec<Op>),
    /// La dirección de una constante que es una lista, un registro o un caso (`TPrograma::fijas`), para una variable `Puntero`.
    Fija(usize),
    /// Una `List` escrita que nadie cambia ni entrega (`aprovechar`): su memoria es del programa y no se suelta.
    ListaFija(TN, Vec<Fijo>),
    /// Una `List` escrita, no muy grande, a la que nadie mete ni quita nada ni la entrega (`aprovechar`): lo que lleva está en la
    /// pila.
    ListaPila(TN, Vec<Op>),
    Registro(String, Vec<Op>),
    Variante(TN, usize, Vec<Op>),
    Llama(String, Vec<ArgM>),
    /// Una función de fuera (F7), por su nombre en Pacto. La posición, para R0011.
    Externa(String, Vec<ArgM>, Pos),
    /// `par for`: reparte el rango (los dos primeros argumentos) entre los hilos, que llaman a la función.
    Par(String, Vec<ArgM>),
    /// Una operación de la biblioteca de ejecución o del propio IR (métodos de valores y de llaves).
    Intr(String, Vec<Op>, Pos),
    /// Copia a fondo.
    Copia(Lugar),
    /// La dirección de un lugar (para una variable `Puntero`).
    Direccion(Lugar),
    /// Un texto prestado: su cabecera con `cap` 0 (una vista, que nadie libera).
    Vista(Lugar),
    /// Un `Array` (el tipo del destino) con todos sus elementos iguales al operando.
    Relleno(Op),
    /// La etiqueta de una variante.
    Etiqueta(Lugar),
    /// El texto de un valor, como lo escribe `print`.
    Mostrar(Op),
    /// `+ - * /` entre decimales de estos bits, IEEE 754 sin banderas (nunca para el programa).
    AritF(&'static str, Op, Op, u8),
    NegF(Op, u8),
    /// De un entero o un decimal a un decimal de estos bits (redondeando al más cercano).
    AFlot(Op, u8),
    /// De un decimal a `I64`, truncando hacia cero (su `Check::AEntero` va antes).
    AEntero(Op),
}

#[derive(Clone, Debug)]
pub enum Check {
    Desborde { op: &'static str, a: Op, b: Op, t: IntT, pos: Pos },
    DivCero { b: Op, pos: Pos },
    /// R0013 si `b` no está entre 0 y los bits de `t` menos uno.
    Desplaza { b: Op, t: IntT, pos: Pos },
    /// `del_final`: lo que se pide está a `i + 1` del final, y así lo dice si no está.
    Indice { lista: Lugar, i: Op, del_final: bool, pos: Pos },
    /// R0004 si `a..b` no está en la lista: `a <= b` y `b` no pasa de su largo. `mete`: es `0..b`, y en `b` se va a meter algo.
    Trozo { lista: Lugar, a: Op, b: Op, mete: bool, pos: Pos },
    /// `en`: la función que dice el diagnóstico si no es la actual (los parámetros se comprueban en la llamada,
    /// pero el intérprete lo hace ya dentro de la función llamada).
    Rango { v: Op, de: IntT, a: IntT, pos: Pos, en: Option<String> },
    Refinado { nombre: String, v: Op, pos: Pos, en: Option<String> },
    Requires { f: String, cond: Op, frase: Option<String>, pos: Pos },
    Ensures { f: String, cond: Op, frase: Option<String>, resultado: Op, pos: Pos },
    /// Antes de llamar a `f` (en la llamada): R0009 si ya van demasiadas llamadas anidadas (`LLAMADAS`).
    Recursion { f: String, pos: Pos },
    /// Un decimal que se pasa a `I64`: R0003 si es NaN o, truncado, no cabe.
    AEntero { v: Op, pos: Pos },
}

#[derive(Clone, Debug)]
pub enum Instr {
    Asigna(Lugar, Valor),
    Bandera(LocalId, bool),
    /// Libera la variable si su bandera está puesta, y la quita.
    LiberaSi(LocalId),
    /// Lo mismo, de una `ListaPila` o de otra variable por la que pasa: libera lo que llevan sus elementos, y no su memoria.
    VaciaSi(LocalId),
    /// Libera un lugar que seguro que tiene valor (un campo antes de reasignarlo).
    Libera(Lugar),
    Check(Check),
}

#[derive(Clone, Debug)]
pub enum Fin {
    Salta(BloqueId),
    Si(Op, BloqueId, BloqueId),
    /// Según una etiqueta (`i32`): (valor, destino) y el destino si no es ninguno.
    Segun(Op, Vec<(i64, BloqueId)>, BloqueId),
    Devuelve(Op),
    Inalcanzable,
}

#[derive(Clone, Debug)]
pub struct BloqueMir {
    pub instr: Vec<Instr>,
    pub fin: Fin,
}

#[derive(Clone, Debug)]
pub struct FuncionMir {
    pub nombre: String,
    /// Los parámetros son los primeros locales.
    pub n_params: usize,
    pub ret: TN,
    pub locales: Vec<LocalMir>,
    pub bloques: Vec<BloqueMir>,
    /// Lleva la cuenta de llamadas anidadas (R0009). Las condiciones de los refinados no.
    pub cuenta_llamadas: bool,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Mir {
    pub prog: TPrograma,
    pub funciones: Vec<FuncionMir>,
}

impl Mir {
    pub fn funcion(&self, n: &str) -> &FuncionMir {
        self.funciones.iter().find(|f| f.nombre == n).expect("función")
    }
}

/// El nombre de la función que comprueba un refinado.
pub fn fn_refinado(nombre: &str) -> String {
    format!("refinado.{nombre}")
}

impl FuncionMir {
    /// El tipo de un lugar.
    pub fn tipo(&self, prog: &TPrograma, l: &Lugar) -> TN {
        let mut t = self.locales[l.local].ty.clone();
        for p in &l.proy {
            t = match (prog.base(&t), p) {
                (TN::Rec(r), Proy::Campo(i)) => prog.registro(&r)[*i].1.clone(),
                (TN::List(a) | TN::Array(a, _), Proy::Indice(_)) => *a,
                (TN::Opt(a), Proy::Carga(_, _)) => *a,
                (TN::Res(a, b), Proy::Carga(v, _)) => if *v == 0 { *a } else { *b },
                (TN::Enum(e), Proy::Carga(v, f)) => prog.enumeracion(&e)[*v].1[*f].clone(),
                (t, p) => panic!("proyección {p:?} sobre {t:?}"),
            };
        }
        t
    }

    pub fn tipo_op(&self, prog: &TPrograma, o: &Op) -> TN {
        match o {
            Op::Lugar(l) => self.tipo(prog, l),
            Op::Const(Const::Int(_, t)) => TN::Int(*t),
            Op::Const(Const::Float(_, b)) => TN::Float(*b),
            Op::Const(Const::Bool(_)) => TN::Bool,
            Op::Const(Const::Unit) => TN::Unit,
            Op::Const(Const::Nulo(t)) => t.clone(),
        }
    }
}

/// ¿Hay que liberar algo al tirar un valor de este tipo?
pub fn necesita_liberar(prog: &TPrograma, t: &TN) -> bool {
    match t {
        TN::Text | TN::List(_) | TN::Recurso(_) => true,
        TN::Refin(_) => necesita_liberar(prog, &prog.base(t)),
        TN::Opt(a) => necesita_liberar(prog, a),
        TN::Res(a, b) => necesita_liberar(prog, a) || necesita_liberar(prog, b),
        TN::Rec(r) => prog.registro(r).iter().any(|(_, t)| necesita_liberar(prog, t)),
        TN::Enum(e) => prog.enumeracion(e).iter().any(|(_, f)| f.iter().any(|t| necesita_liberar(prog, t))),
        _ => false,
    }
}

/// Las palabras de 8 bytes que ocupa un valor de este tipo, como mucho.
pub fn palabras(prog: &TPrograma, t: &TN) -> u64 {
    let varias = |v: &[TN]| v.iter().fold(0, |n: u64, t| n.saturating_add(palabras(prog, t)));
    match prog.base(t) {
        TN::Text | TN::List(_) => 3,
        TN::Array(a, n) => palabras(prog, &a).saturating_mul(n),
        TN::Opt(a) => palabras(prog, &a).saturating_add(1),
        TN::Res(a, b) => palabras(prog, &a).max(palabras(prog, &b)).saturating_add(1),
        TN::Rec(r) => prog.registro(&r).iter().fold(0, |n: u64, (_, t)| n.saturating_add(palabras(prog, t))),
        TN::Enum(e) => prog.enumeracion(&e).iter().map(|(_, f)| varias(f)).max().unwrap_or(0).saturating_add(1),
        _ => 1,
    }
}
