//! Qué se quería escribir, cuando un nombre no existe: lo que dicen las tablas de costumbres, un campo escrito como un método,
//! el caso de una enumeración sin ella delante, o el nombre más parecido de los que se ven. En Pacto, `propio/nombrados.pacto`.

use crate::tipos::*;
use crate::{expr::metodo_valor, Comprobador};
use pacto_sintaxis::ast::*;
use pacto_sintaxis::costumbres::{en_pacto, lo_de_dentro};
use pacto_sintaxis::parecidos::quiere_decir;
use pacto_sintaxis::{Arreglo, Pos};

/// Los métodos de los valores, para buscar el parecido. Los que llevan el nombre de un entero salen de `INT_TYPES`.
const METODOS: &[&str] = &[
    "len", "is_empty", "push", "pop", "insert", "swap", "remove", "truncate", "take", "get", "contains", "split", "lines", "trim", "to_upper", "to_lower",
    "parse_int", "parse_float", "starts_with", "ends_with", "join", "to_text", "copy", "byte_len", "bytes", "utf8", "con_cero", "es_nulo", "is_some", "is_none",
    "unwrap_or", "is_ok", "is_err", "to_f64", "to_f32", "to_i64", "hash", "sqrt", "abs", "min", "max",
];
const DE_LLAVE: &[&str] = &[
    "print", "print_error", "read_line", "read_text", "read_bytes", "list", "restrict", "write_text", "write_bytes", "ruta_c", "now_ms", "run", "run_with",
    "listen", "wait", "send", "close",
];
/// Las funciones que no hay que declarar.
const DE_SIEMPRE: &[&str] = &["any", "all", "count", "sum", "first", "max", "min", "Some", "Ok", "Err"];
const TIPOS: &[&str] =
    &["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "F32", "F64", "Bool", "Text", "List", "Array", "Option", "Result", "Key", "IoError", "RunError", "NetError", "NetEvent"];

/// Un nombre sin la ruta de su módulo.
pub(crate) fn corto(n: &str) -> &str {
    n.rsplit('.').next().unwrap_or(n)
}

pub(crate) fn arreglo(que: &'static str, texto: String) -> Vec<Arreglo> {
    vec![Arreglo::nuevo(que, texto)]
}

/// Si el tipo `b` tiene ese método. De uno que no se sabe, todos.
fn lo_tiene(b: &T, m: &str) -> bool {
    if matches!(m, "min" | "max") {
        return b.as_ref().is_none_or(|b| es_numero(&b.name));
    }
    metodo_valor(m).is_some_and(|(tipos, ..)| b.as_ref().is_none_or(|b| tipos.is_none_or(|t| t.contains(&b.name.as_str()))))
}

impl<'a> Comprobador<'a> {
    /// Lo que declara el fichero de `pos` y es de los que se buscan.
    fn de_aqui(&self, pos: Pos, vale: fn(&Item) -> bool) -> impl Iterator<Item = &'a Item> + use<'a> {
        self.prog.items.iter().filter(move |i| i.pos().fichero == pos.fichero && vale(i))
    }

    fn sus_nombres(&self, pos: Pos, vale: fn(&Item) -> bool) -> impl Iterator<Item = &'a str> + use<'a> {
        self.de_aqui(pos, vale).map(|i| corto(i.nombre()))
    }

    /// `Color.Rojo`, de `Rojo`, si es un caso de una enumeración de este fichero. Uno por cada una que lo tenga; si se sabe que es
    /// de `mira`, y es una de ellas, solo el suyo.
    fn su_caso(&self, nombre: &str, mira: &str, pos: Pos) -> Vec<Arreglo> {
        let mut da = vec![];
        for i in self.de_aqui(pos, |i| matches!(i, Item::Enum(_))) {
            let Item::Enum(e) = i else { continue };
            let Some(v) = e.variantes.iter().find(|v| v.nombre == nombre) else { continue };
            let suyo = arreglo("poner_enumeracion", format!("es {}.{nombre}{}", corto(&e.nombre), if v.campos.is_empty() { "" } else { "(…)" }));
            if e.nombre == mira {
                return suyo;
            }
            da.extend(suyo);
        }
        da
    }

    /// De una variable o de lo que va delante de un punto.
    pub(crate) fn otro_valor(&self, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        let mut como = en_pacto("valor", nombre);
        if como.is_empty() {
            como = self.su_caso(nombre, "", pos);
        }
        if como.is_empty() {
            let vars = self.ctx.iter().flat_map(|c| &c.scopes).flat_map(|s| s.keys()).map(String::as_str);
            como = quiere_decir(nombre, vars.chain(self.sus_nombres(pos, |i| matches!(i, Item::Const(_) | Item::Enum(_)))).chain(["None", "true", "false", "Array"]));
        }
        como
    }

    /// De una función.
    pub(crate) fn otra_funcion(&self, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        if let Some(r) = self.records.get(nombre) {
            let campos: Vec<String> = r.campos.iter().map(|c| format!("{}: …", c.nombre)).collect();
            let dentro = if campos.is_empty() { "{}".into() } else { format!("{{ {} }}", campos.join(", ")) };
            return arreglo("escribir_registro", format!("un registro se escribe con sus campos: {} {dentro}", corto(nombre)));
        }
        let mut como = en_pacto("función", nombre);
        if como.is_empty() {
            como = self.su_caso(nombre, "", pos);
        }
        if como.is_empty() {
            let suyas = self.sus_nombres(pos, |i| matches!(i, Item::Fn(_) | Item::Externa(_) | Item::Refinado(_)));
            como = quiere_decir(nombre, suyas.chain(DE_SIEMPRE.iter().copied()));
        }
        como
    }

    /// `x.mueve(…)`, si `mueve` es una función de este fichero que recibe primero algo como `x`.
    fn es_una_funcion(&self, b: &T, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        let suya = self.de_aqui(pos, |i| matches!(i, Item::Fn(_) | Item::Externa(_))).find_map(|i| match i {
            Item::Fn(f) | Item::Externa(Externa { f, .. }) if corto(&f.nombre) == nombre => f.params.first().map(|p| (p, f.params.len())),
            _ => None,
        });
        match suya {
            Some((p, n)) if b.is_some() && self.base_of(&Some(from_node(&p.tipo))).map(|t| t.name) == b.as_ref().map(|b| b.name.clone()) => {
                let modo = match p.modo {
                    Modo::Ref => "ref ",
                    Modo::Mut => "mut ",
                    Modo::Own => "",
                };
                arreglo("llamar_funcion", format!("'{nombre}' es una función: {nombre}({modo}x{})", if n > 1 { ", …" } else { "" }))
            }
            _ => vec![],
        }
    }

    /// De un método que no existe, o que no tiene el tipo `b`. `anchura`: lo que se sabe decir de sus números.
    pub(crate) fn otro_metodo(&self, b: &T, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        if let Some(r) = b.as_ref().and_then(|b| self.records.get(&b.name)) && r.campos.iter().any(|c| c.nombre == nombre) {
            return arreglo("quitar_parentesis", format!("es un campo, y va sin paréntesis: x.{nombre}"));
        }
        let mut como = self.es_una_funcion(b, nombre, pos);
        if como.is_empty() {
            como = crate::expr::otra_anchura(b, nombre);
        }
        let de = match b.as_ref().map_or("", |b| b.name.as_str()) {
            "Array" => "List",
            n @ ("List" | "Text" | "Option" | "Result" | "()") => n,
            n if es_numero(n) => "número",
            n if self.records.contains_key(n) || self.enums.contains_key(n) || self.es_recurso(n) => "type",
            _ => "",
        };
        if como.is_empty() {
            como = en_pacto(de, nombre);
        }
        if como.is_empty() {
            let suyos: Vec<String> = INT_TYPES.iter().flat_map(|t| ["parse_", "wrap_"].map(|p| p.to_string() + &t.to_lowercase())).collect();
            como = quiere_decir(nombre, METODOS.iter().copied().chain(suyos.iter().map(String::as_str)).filter(|m| lo_tiene(b, m)));
        }
        if como.is_empty() {
            como = lo_de_dentro(de);
        }
        como
    }

    /// De un método de una llave.
    pub(crate) fn otro_de_llave(&self, llave: &str, nombre: &str) -> Vec<Arreglo> {
        let como = en_pacto(llave, nombre);
        if como.is_empty() { quiere_decir(nombre, DE_LLAVE.iter().copied().filter(|m| metodo_llave(llave, m).is_some())) } else { como }
    }

    /// De un campo que no tiene el tipo `b`.
    pub(crate) fn otro_campo(&self, b: &T, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        if let Some((_, n, _)) = metodo_valor(nombre) && lo_tiene(b, nombre) {
            return arreglo("poner_parentesis", format!("es un método, y lleva paréntesis: x.{nombre}({})", if n > 0 { "…" } else { "" }));
        }
        match b.as_ref().and_then(|b| self.records.get(&b.name)) {
            Some(r) => quiere_decir(nombre, r.campos.iter().map(|c| c.nombre.as_str())),
            None => self.otro_metodo(b, nombre, pos),
        }
    }

    /// De un tipo.
    pub(crate) fn otro_tipo(&self, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        let como = en_pacto("tipo", nombre);
        if !como.is_empty() {
            return como;
        }
        if nombre.len() == 1 && nombre.as_bytes()[0].is_ascii_uppercase() {
            return arreglo("declarar_tipo", format!("si vale cualquier tipo, dilo detrás del nombre: fn f[{nombre}](x: {nombre}), o type C[{nombre}] {{ x: {nombre} }}"));
        }
        let suyos = self.sus_nombres(pos, |i| matches!(i, Item::Registro(_) | Item::Refinado(_) | Item::Enum(_) | Item::Recurso(_)));
        quiere_decir(nombre, suyos.chain(TIPOS.iter().copied()).chain(self.tipos.iter().map(|t| corto(&t.0))))
    }

    /// De un registro que se escribe o que se abre.
    pub(crate) fn otro_registro(&self, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        quiere_decir(nombre, self.sus_nombres(pos, |i| matches!(i, Item::Registro(_))))
    }

    /// De una enumeración, en un patrón.
    pub(crate) fn otra_enumeracion(&self, nombre: &str, pos: Pos) -> Vec<Arreglo> {
        quiere_decir(nombre, self.sus_nombres(pos, |i| matches!(i, Item::Enum(_))).chain(TIPOS[17..].iter().copied()))
    }

    /// De un caso de esa enumeración.
    pub(crate) fn otra_variante(&self, enumeracion: &str, nombre: &str) -> Vec<Arreglo> {
        quiere_decir(nombre, self.enums.get(enumeracion).into_iter().flatten().map(|v| v.0.as_str()))
    }

    /// De un patrón con un nombre solo, que no es `Some`, `None`, `Ok` ni `Err`.
    pub(crate) fn otro_patron(&self, nombre: &str, mira: &str, pos: Pos) -> Vec<Arreglo> {
        let como = self.su_caso(nombre, mira, pos);
        if como.is_empty() { quiere_decir(nombre, ["Some", "None", "Ok", "Err"]) } else { como }
    }
}
