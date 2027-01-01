//! Lo que se escribe por costumbre de otros lenguajes, y cómo es en Pacto. Cuando el análisis falla, se mira lo que hay alrededor de
//! la ficha del fallo y, si se reconoce, el error lo dice. El mismo que `propio/costumbres.pacto`: la tabla tiene que ser igual.

use crate::lexico::{ABRE_F, Tk, Token};
use crate::{Arreglo, Diag};

/// `hay`: las fichas de alrededor; la del fallo lleva un `·` delante, y a solas es cualquiera. `^`: ahí empieza una sentencia. `¦`
/// separa lo que vale en un sitio. `NOMBRE`, `TIPO` (un nombre con mayúscula), `ENTERO`, `DECIMAL`, `TEXTO`, y `e#`: una letra
/// y cifras. `ALGO`: una palabra, un número, un texto o una llave que se abre.
///
/// `donde`, separado por ` + `: `arriba`, fuera de toda llave; `dentro:`, la palabra de la llave abierta; `manda:`, la última palabra
/// clave de la sentencia; `abre:`, el último paréntesis o corchete abierto (`f(` si es el de una llamada o una firma); `pide:`, lo que
/// se esperaba.
struct Costumbre {
    hay: &'static str,
    donde: &'static str,
    /// Si la primera palabra no existe en Pacto: entonces lo que se dice es eso.
    falta: bool,
    consejo: &'static str,
}

const fn c(hay: &'static str, donde: &'static str, falta: bool, consejo: &'static str) -> Costumbre {
    Costumbre { hay, donde, falta, consejo }
}

/// La primera que encaja es la que vale.
const COSTUMBRES: &[Costumbre] = &[
    // Palabras con las que empieza una sentencia.
    c("^ loop ·ALGO", "", true, "un bucle sin final es while true { … }"),
    c("^ elif ·ALGO", "", true, "es else if"),
    c("^ var¦val¦auto¦final ·ALGO", "", true, "una variable es let x = …;, o let mut x = …; si luego cambia"),
    c("^ const ·", "", false, "dentro de una función es let x = …; las const van fuera, con las fn"),
    c("^ switch¦when ·ALGO", "", true, "elegir entre varios casos es match x { 1 => …, _ => … }"),
    c("^ try¦throw¦raise ·ALGO", "", true, "lo que puede fallar devuelve Result[T, Text]: Err(…) para avisar, y ? o match al llamarlo"),
    c("^ do ·ALGO", "", true, "es while true { …; if not c { break; } }"),
    c("^ unless ·ALGO", "", true, "es if not …"),
    c("^ until ·ALGO", "", true, "es while not …"),
    c("^ foreach ·ALGO", "", true, "es for x in l { … }"),
    c("^ print¦println¦printf¦echo¦puts ·ALGO", "", true, "para escribir en pantalla, out.print(…), con out: Key[Console] en main"),
    c("^ await ·ALGO", "", true, "no hay async: para repartir un trabajo entre núcleos, par for"),
    c("^ assert ·ALGO", "", true, "es if not c { … }, o un contrato en la firma: requires c"),
    // Lo que va fuera de las funciones.
    c("·struct¦class¦record¦interface", "arriba", true, "es type Nombre { campo: Tipo }"),
    c("·def¦func¦function¦fun¦proc", "arriba", true, "es fn"),
    c("·import¦from¦include¦using¦require", "arriba", true, "es use carpeta.modulo, sin ';'"),
    c("·public¦export", "arriba", true, "es pub"),
    c("·private", "arriba", true, "quítalo: lo que no lleva pub solo se ve en su módulo"),
    c("·static¦var¦val¦final", "arriba", true, "lo que vale en todo el programa es const NOMBRE: Tipo = …;"),
    c("·async", "arriba", true, "para repartir un trabajo entre núcleos, par for"),
    c("·let", "arriba", false, "lo que vale en todo el programa es const NOMBRE: Tipo = …;"),
    c("·typedef", "arriba", true, "un tipo no tiene otro nombre; con una condición, es type Nota = U8 where value <= 10"),
    c("·mod¦namespace¦package", "arriba", true, "cada fichero es un módulo, y su nombre va arriba del todo: module carpeta.nombre level 1"),
    c("·union", "arriba", true, "es enum Nombre { Uno(x: U8), Otro }"),
    c("·;", "arriba + manda:use", false, "quítalo: use no lleva ';'"),
    c("} ·effects", "arriba", false, "va en la firma, antes del cuerpo: fn f() effects { alloc } { … }"),
    // Las firmas y los tipos.
    c("type TIPO = ·{", "", false, "quita el '=': type P { … }"),
    c("( TIPO ·", "dentro:enum + abre:f(", false, "cada dato lleva su nombre: A(valor: U8)"),
    c(", TIPO ·", "dentro:enum + abre:f(", false, "cada dato lleva su nombre: A(valor: U8)"),
    c("·{", "dentro:enum", false, "los datos de un caso van entre paréntesis: A(x: U8)"),
    c("·=", "dentro:enum", false, "un caso no lleva número: si hace falta, que lo dé una fn con un match"),
    c("·;", "dentro:enum¦type", false, "se separan con comas"),
    c("·pub", "dentro:type", false, "quítalo: los campos no lo llevan"),
    c("NOMBRE ·TIPO", "dentro:type", false, "entre el campo y su tipo van dos puntos: x: U8"),
    c("·mut", "manda:fn + abre:f( + pide:un parámetro", false, "va delante del tipo: x: mut U8"),
    c("·ref", "manda:fn + abre:f( + pide:un parámetro", false, "va delante del tipo: x: ref U8"),
    c("·=", "manda:fn + abre:f( + pide:)", false, "un parámetro no lleva un valor por si falta: pásalo siempre, o haz otra fn"),
    c("(¦, TIPO ·NOMBRE", "manda:fn + abre:f(", false, "el nombre va delante: x: U8"),
    c("NOMBRE ·)¦,", "manda:fn + abre:f( + pide::", false, "cada parámetro dice su tipo: x: U8"),
    c(") ·:¦=>", "manda:fn", false, "lo que devuelve va detrás de ->: fn f() -> U8"),
    c("·throws", "manda:fn", true, "lo que puede fallar devuelve Result[T, Text]"),
    c("·where", "manda:fn", false, "lo que tiene que cumplir un tipo va con él: fn f[T: Num](x: T)"),
    c("effects ·NOMBRE", "", false, "van entre llaves: effects { alloc }"),
    c("fn NOMBRE ·<", "", false, "los tipos van entre corchetes: fn f[T](x: T)"),
    c("TIPO ·<", "", false, "los tipos van entre corchetes: List[U8]"),
    c("·[", "pide:un tipo", false, "una lista es List[U8], y si su largo no cambia, Array[U8, 4]"),
    c("-> ( ·", "", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("TIPO¦] ·?¦|", "manda:fn¦let¦type", false, "lo que puede faltar es Option[T]"),
    // Los bucles y las decisiones.
    c("for ·( NOMBRE ,", "", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("for ·(", "", false, "es for i in 0..n { … }"),
    c("for NOMBRE ·=", "", false, "es for i in 0..n { … }"),
    c("for NOMBRE ·:¦of", "", false, "es for x in l"),
    c("·by", "manda:for", true, "para ir de dos en dos: for i in 0..n step 2"),
    c("·,", "manda:for + pide:{", false, "para recorrer dos cosas, un for dentro de otro"),
    c("·for", "manda:for + pide:]¦)", false, "aquí cabe un solo for: para dos, bucles de los de siempre, uno dentro de otro"),
    c("·then¦do", "manda:if¦while¦for", true, "quítalo: el cuerpo va entre llaves"),
    c("·:", "manda:if¦while¦for¦else + pide:{", false, "el cuerpo va entre llaves: if c { … }"),
    c("·..", "manda:for + abre:(", false, "quita los paréntesis: for i in 0..n, y detrás step 2 o reversed si hace falta"),
    c("·..", "", false, "un rango no se guarda: va en for i in 0..n, en l[a..b] o en x in 0..=9"),
    c("·=", "manda:if¦while", false, "para comparar es =="),
    c("case ·ALGO", "dentro:match", true, "quítalo: cada caso empieza por su patrón"),
    c("·else", "dentro:match + pide:un patrón", false, "los demás casos son _ => …"),
    c("·->", "dentro:match", false, "es =>"),
    c("( ·( )", "pide:un patrón", false, "para lo que no lleva nada, Ok(_)"),
    c("? ? ·", "", false, "lo que vale si falta es o.unwrap_or(v)"),
    c("? ·ENTERO¦DECIMAL¦NOMBRE¦TEXTO :", "", false, "es if c { a } else { b }"),
    // Las variables y las cuentas.
    c("^ NOMBRE ·: =", "", false, "una variable nueva es let x = …;"),
    c("·: =", "", false, "quita los dos puntos"),
    c("let ·(", "", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("let mut ·(", "", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("·;", "manda:let + pide:=", false, "una variable nace con su valor: let x: U8 = 0;"),
    c("·else", "manda:let + pide:;", false, "si puede no encajar, di con qué: let Some(x) = … else { … };"),
    c("·if", "manda:let¦return", false, "va delante: if c { a } else { b }"),
    c("·if", "pide:;", false, "va delante: if c { … }"),
    c("= new ·ALGO", "", true, "un registro se escribe con sus campos: Punto { x: 1, y: 2 }"),
    c("·as", "", true, "let y: U8 = x; lo convierte si cabe, y x.wrap_u8() se queda con los bits que caben"),
    c("·is¦instanceof", "", true, "si falta o no lo dicen o.is_none() y o.is_some(); lo demás, == o match"),
    c("+ ·+ ;¦)¦}", "", false, "es x += 1;"),
    c("·+ + NOMBRE", "", false, "es x += 1;"),
    c("- - ·;¦)¦}", "", false, "es x -= 1;"),
    c("* ·*", "", false, "no hay potencias: escribe x * x"),
    c("==¦!= ·=", "", false, "sobra un '='"),
    c("< ·>", "", false, "distinto es !="),
    c(".. ·.", "", false, "son dos puntos, y el final no entra: 0..3 es 0, 1 y 2"),
    c("·. ENTERO", "", false, "lleva un cero delante: 0.5"),
    c("ENTERO . ·", "", false, "lleva una cifra detrás del punto: 5.0"),
    c(". ·ENTERO", "", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("ENTERO ·e#", "", false, "lleva un punto: 1.0e6"),
    c("ENTERO ·b#¦o#", "", false, "los enteros van en decimal o con 0x: 0xFF"),
    c("ENTERO¦DECIMAL ·u8¦u16¦u32¦u64¦usize¦i8¦i16¦i32¦i64¦f32¦f64", "", false, "el tipo se dice al guardarlo: let x: U8 = 3;"),
    // Lo demás.
    c("= lambda ·", "", true, "no hay funciones sin nombre: usa [f(x) for x in l], sum(…), any(…) o una fn aparte"),
    c("·|", "", false, "no hay funciones sin nombre: usa [f(x) for x in l], sum(…), any(…) o una fn aparte"),
    c("·fn", "dentro:fn¦if¦while¦for¦match¦else", false, "cada fn va fuera de las demás, y no hay funciones sin nombre; si esta ya está fuera, más arriba falta una '}'"),
    c("·&", "", false, "se presta con ref, o con mut si va a cambiar: f(ref x), y en la firma x: ref U8"),
    c("NOMBRE ·: :", "", false, "lo de un módulo o de un enum va detrás de un punto: dic.pon, Color.Rojo"),
    c("NOMBRE ·=", "abre:f(", false, "los argumentos van en su orden y sin nombre: f(3)"),
    c("·:", "abre:[", false, "un trozo es l[a..b], l[a..] o l[..b]"),
    c("·,", "abre:(", false, "no hay tuplas: haz un type con un campo para cada cosa"),
    c("{ TEXTO ·:", "", false, "no hay diccionarios escritos: use bibliotecas.dic, let mut d = dic.nuevo();, y dic.pon(mut d, \"a\", 1)"),
    c("TEXTO ·TEXTO", "pide:;", false, "un texto va en una sola línea, con \\n donde salta, y dos se juntan con +"),
    c("·/ *", "", false, "los comentarios empiezan por // y acaban con la línea"),
    c("·*", "", false, "quítalo: lo prestado se usa tal cual"),
    c("·NOMBRE¦ENTERO¦DECIMAL¦TEXTO", "abre:f( + pide:)", false, "entre uno y otro va una ','"),
    c("·NOMBRE¦ENTERO¦DECIMAL¦TEXTO", "abre:[ + pide:]", false, "entre uno y otro va una ','"),
];

/// Los nombres que no existen: qué se buscaba (un tipo, un valor, una función, o el tipo que tiene el método; `""`, cualquiera), las
/// palabras (`*`, las que no estén en otra línea) y cómo es.
const NOMBRES: &[(&str, &str, &str)] = &[
    ("tipo", "usize size_t uint unsigned ulong uint64_t UInt", "es U64"),
    ("tipo", "int Int Integer integer isize long Long int64_t", "es I64"),
    ("tipo", "Float float double Double", "es F64, o F32 si basta con menos"),
    ("tipo", "byte Byte char Char rune", "es U8"),
    ("tipo", "string String str Str", "es Text"),
    ("tipo", "bool boolean Boolean", "es Bool"),
    ("tipo", "Vec vec vector Vector ArrayList list array Seq Slice", "es List[T]"),
    ("tipo", "Map HashMap BTreeMap Dict dict Dictionary Set HashSet", "use bibliotecas.dic, let mut d = dic.nuevo();, dic.pon(mut d, \"a\", 1), y dic.da(ref d, ref \"a\"), que da un Option"),
    ("tipo", "Optional Maybe", "es Option[T]"),
    ("tipo", "Either Expected", "es Result[T, E]"),
    ("tipo", "void Void Unit None unit", "lo que no da nada no lleva ->: fn f(x: U8) { … }"),
    ("valor", "null nil NULL nullptr undefined", "lo que puede faltar es Option[T]: Some(x) si está, None si falta"),
    ("valor", "True TRUE", "es true"),
    ("valor", "False FALSE", "es false"),
    ("valor", "self this", "lo que recibe una función lleva su nombre: fn mueve(p: mut Punto), y se llama mueve(mut p)"),
    ("valor", "console System Console stdout std", "para escribir en pantalla, out.print(…), con out: Key[Console] en main"),
    ("valor", "Math math", "son métodos del número: x.sqrt(), x.abs(), x.min(y)"),
    ("valor", "List Vec Array vector", "una lista se escribe [1, 2, 3], y vacía, []"),
    ("valor", "Text String", "un texto vacío es \"\", y de una List[U8] sale con l.utf8()"),
    ("valor", "Map HashMap Dict Dictionary", "use bibliotecas.dic, let mut d = dic.nuevo();, dic.pon(mut d, \"a\", 1), y dic.da(ref d, ref \"a\"), que da un Option"),
    ("valor", "pass", "un bloque sin nada es {}"),
    ("valor", "U8 U16 U32 U64 I8 I16 I32 I64 F32 F64 u8 u16 u32 u64 usize i8 i16 i32 i64 f32 f64", "de un tipo no sale nada: para convertir, let y: U8 = x;, y el mayor se escribe, 255"),
    ("función", "print println printf puts echo", "para escribir en pantalla, out.print(…), con out: Key[Console] en main"),
    ("función", "input readline read_line gets", "con una llave en main, tec: Key[Console], tec.read_line() da un Option[Text]"),
    ("función", "len size strlen", "es x.len()"),
    ("función", "str string String Text to_string repr", "es x.to_text(), o f\"{x}\""),
    ("función", "int Int parseInt atoi", "de un texto, t.parse_int(), que da un Option[I64]; de un número con decimales, x.to_i64()"),
    ("función", "float Float double parseFloat atof", "de un texto, t.parse_float(), que da un Option[F64]; de un entero, x.to_f64()"),
    ("función", "U8 U16 U32 U64 I8 I16 I32 I64", "let y: U8 = x; lo convierte si cabe, y x.wrap_u8() se queda con los bits que caben"),
    ("función", "F32 F64", "es x.to_f64() o x.to_f32()"),
    ("función", "range", "un rango es a..b: for i in 0..n"),
    ("función", "zip", "recorre una con su cuenta y mira la otra: for i, x in a { … b[i] … }"),
    ("función", "abs fabs sqrt", "es un método: x.abs(), x.sqrt()"),
    ("función", "pow", "no hay potencias: escribe x * x"),
    ("función", "round", "dentro de un texto, con dos decimales: f\"{x:.2}\", y el entero más cercano de un positivo es (x + 0.5).to_i64()"),
    ("función", "hex bin", "dentro de un texto, en base 16: f\"{n:x}\", y en base 2: f\"{n:b}\""),
    ("función", "format sprintf", "un texto con datos dentro es f\"hola {nombre}\", y con dos decimales, f\"{x:.2}\""),
    ("función", "sort sorted", "use bibliotecas.ordena, y ordena.lista(mut l), u ordena.por(mut l, claves) para ordenar por otra cosa"),
    ("función", "list Vec vec Array array vector", "una lista se escribe [1, 2, 3], y vacía, []"),
    ("función", "dict Dict Map HashMap", "use bibliotecas.dic, let mut d = dic.nuevo();, dic.pon(mut d, \"a\", 1), y dic.da(ref d, ref \"a\"), que da un Option"),
    ("función", "assert debug_assert", "es if not c { … }, o un contrato en la firma: requires c"),
    ("función", "exit quit", "el código con el que acaba lo da main: fn main(…) -> U8"),
    ("función", "panic abort todo unimplemented unreachable", "si no puede pasar, requires c en la firma; si puede, devuelve Err(…)"),
    ("función", "ord chr", "la letra es un byte: b'a' es 97, y [b].utf8() da su texto"),
    ("List", "iter iter_mut into_iter", "quítalo: una lista se recorre tal cual, for x in l"),
    ("List", "map", "es [f(x) for x in l]"),
    ("List", "filter", "es [x for x in l if …]"),
    ("List", "collect to_vec to_list", "quítalo: [f(x) for x in l] ya da una lista"),
    ("List", "sum", "es sum(x for x in l)"),
    ("List", "any all", "es any(x > 0 for x in l), y lo mismo con all"),
    ("List", "count", "cuántos cumplen algo es count(x > 0 for x in l), y cuántos hay, l.len()"),
    ("List", "max min", "es max(x for x in l), que da un Option, y lo mismo con min"),
    ("List", "fold reduce", "es sum(…), max(…), o un for con un let mut"),
    ("List", "for_each forEach each", "es for x in l { … }"),
    ("List", "zip", "recorre una con su cuenta y mira la otra: for i, x in a { … b[i] … }"),
    ("List", "sort sorted sort_by sort_by_key sort_unstable", "use bibliotecas.ordena, y ordena.lista(mut l), u ordena.por(mut l, claves) para ordenar por otra cosa"),
    ("List", "append add push_back add_last", "es l.push(x), y para juntar dos, l += otra"),
    ("List", "extend concat append_all addAll", "es l += otra"),
    ("List", "first front head", "es l[0], o l.get(0), que da un Option"),
    ("List", "last back peek top", "es l[-1]"),
    ("List", "clear", "es l = []"),
    ("List", "find index index_of indexOf position", "es first(i for i, x in l if x == y), que da un Option"),
    ("List", "erase delete remove_at removeAt", "es l.remove(i)"),
    ("List", "pop_front popleft shift", "es l.remove(0)"),
    ("List", "push_front unshift prepend", "es l.insert(0, x)"),
    ("List", "slice subList skip", "un trozo es l[a..b], l[a..] o l[..b]"),
    ("List", "from_utf8 decode to_string to_text", "de una List[U8] sale un texto con l.utf8(), y de una List[Text], con l.join(\", \")"),
    ("Text", "chars char_at charAt as_bytes", "t.bytes() da sus bytes, y b'a' es el de una letra"),
    ("Text", "get push pop insert remove swap append add concat", "un texto no se cambia por dentro: haz otro con +, o mira t.bytes()"),
    ("Text", "replace", "es t.split(a).join(b)"),
    ("Text", "find index index_of indexOf", "si está lo dice t.contains(x), y t.split(x) lo parte"),
    ("Text", "substring substr slice", "es t.bytes()[a..b].utf8(), que da un Option[Text]"),
    ("Text", "startsWith startswith", "es t.starts_with(x)"),
    ("Text", "endsWith endswith", "es t.ends_with(x)"),
    ("Text", "toUpperCase upper to_uppercase", "es t.to_upper()"),
    ("Text", "toLowerCase lower to_lowercase", "es t.to_lower()"),
    ("Text", "strip trim_start trim_end", "es t.trim()"),
    ("Text", "pad_start padStart pad_left padLeft rjust pad_end padEnd pad_right padRight ljust center", "dentro de otro texto, a la derecha: f\"{t:>10}\", o a la izquierda: f\"{t:<10}\""),
    ("Text", "parse to_int toInt", "es t.parse_int(), que da un Option[I64]"),
    ("número", "pow powi", "no hay potencias: escribe x * x"),
    ("número", "clamp", "es x.max(a).min(b)"),
    ("número", "floor trunc round ceil", "x.to_i64() le quita los decimales, y el más cercano de un positivo es (x + 0.5).to_i64()"),
    ("número", "toFixed to_fixed", "dentro de un texto, con dos decimales: f\"{x:.2}\""),
    ("número", "hex to_hex toHex bin to_bin to_binary", "dentro de un texto, en base 16: f\"{n:x}\", y en base 2: f\"{n:b}\""),
    ("número", "zfill pad_start padStart pad_left rjust", "dentro de un texto, con ceros hasta tres cifras: f\"{n:03}\", y con espacios: f\"{n:3}\""),
    ("número", "to_int toInt", "es x.to_i64()"),
    ("número", "wrapping_add wrapping_sub wrapping_mul", "es a +% b, a -% b o a *% b"),
    ("número", "is_digit isdigit is_ascii_digit is_alphabetic isalpha is_alphanumeric is_whitespace isspace", "es b in b'0'..=b'9', b in b'a'..=b'z' o b in [b' ', b'\\t']"),
    ("número", "is_some is_none unwrap unwrap_or expect", "quítalo: un número está siempre"),
    ("Option", "unwrap expect unwrap_or_else unwrap_or_default value get or_else", "es o.unwrap_or(v), o let Some(x) = o else { … };"),
    ("Option", "ok_or ok_or_else", "es let Some(x) = o else { return Err(…); };"),
    ("Option", "*", "está dentro de un Option: if let Some(x) = o { … }"),
    ("Result", "unwrap expect unwrap_or_else unwrap_or_default value get", "es let Ok(x) = r else { … };, o r?"),
    ("Result", "*", "está dentro de un Result: if let Ok(x) = r { … }, o r?"),
    ("Console", "println printf write writeln puts log", "es out.print(x), que ya salta de línea"),
    ("Console", "input readline readln gets read", "es tec.read_line(), que da un Option[Text]"),
    ("llave", "Files File Fs Disk", "para leer ficheros, Key[FsRead]; para escribirlos, Key[FsWrite]"),
    ("llave", "Stdin Stdout Terminal Io IO", "es Key[Console]"),
    ("llave", "Time Timer", "es Key[Clock]"),
    ("llave", "Process Exec Shell Command", "es Key[Run]"),
    ("llave", "Net Network Socket Http", "para atender conexiones, Key[Listen]"),
    ("()", "*", "lo de antes no da nada: ponlo en otra línea"),
    ("", "size length count", "es x.len()"),
    ("", "isEmpty empty", "es x.is_empty()"),
    ("", "includes has contains_key", "es x.contains(y)"),
    ("", "to_string toString to_str to_owned", "es x.to_text(), o f\"{x}\""),
    ("", "clone cloned", "es x.copy()"),
    ("", "as_str as_ref as_mut borrow", "quítalo: se presta con ref o con mut"),
    ("type", "*", "un type no lleva métodos: llama a la función, f(ref x), o f(mut x) si lo cambia"),
];

/// Cómo se escribe en Pacto un nombre que no existe, si es una costumbre.
pub fn en_pacto(que: &str, nombre: &str) -> Vec<Arreglo> {
    let suyo = nombre.to_ascii_uppercase();
    if que == "tipo" && ["U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64", "F32", "F64"].contains(&suyo.as_str()) {
        return vec![Arreglo::nuevo("como_en_pacto", format!("es {suyo}"))];
    }
    let busca = |de: &str, n: &str| NOMBRES.iter().find(|x| x.0 == de && x.1.split(' ').any(|p| p == n));
    busca(que, nombre).or_else(|| busca("", nombre)).map(|x| Arreglo::nuevo("como_en_pacto", x.2)).into_iter().collect()
}

/// Cómo se usa lo que lleva dentro algo de ese tipo, para un método que no es suyo ni se parece a ninguno.
pub fn lo_de_dentro(que: &str) -> Vec<Arreglo> {
    NOMBRES.iter().find(|x| x.0 == que && x.1 == "*").map(|x| Arreglo::nuevo("como_en_pacto", x.2)).into_iter().collect()
}

/// Dónde está la ficha del fallo.
#[derive(Default)]
struct Sitio {
    abre: &'static str,
    dentro: &'static str,
    manda: &'static str,
    arriba: bool,
}

/// El fallo, con el consejo si es una costumbre de las de la tabla.
pub(crate) fn aconseja(f: &[Token], mut d: Diag) -> Diag {
    // Los demás ya dicen qué pasa.
    if d.codigo != "E0001" || !(d.mensaje.starts_with("se esperaba") || d.mensaje.starts_with("falta ';'")) {
        return d;
    }
    let Some(i) = f.iter().position(|t| t.pos == d.pos) else { return d };
    // Lo que empieza una línea no es de la de antes: a la de antes le falta el final.
    if i > 0 && f[i - 1].pos.linea < f[i].pos.linea && texto(&f[i]) != "else" && d.mensaje.starts_with("se esperaba ';'") {
        return d.con(vec![Arreglo::nuevo("anadir_punto_y_coma", "añade ';' al final de la línea de antes")]);
    }
    let s = sitio(f, i);
    for x in COSTUMBRES {
        if let Some(primera) = encajan(f, i, x.hay) && x.donde.split(" + ").all(|c| es_ahi(&s, &d.mensaje, c)) {
            if x.falta {
                let palabra = f[primera..].iter().find(|t| !matches!(t.tk, Tk::P(_))).map_or("", texto);
                d.mensaje = format!("Pacto no tiene '{palabra}'");
            }
            return d.con(vec![Arreglo::nuevo("como_en_pacto", x.consejo)]);
        }
    }
    d
}

fn texto(t: &Token) -> &str {
    match &t.tk {
        Tk::Ident(s) => s,
        Tk::Kw(s) | Tk::P(s) => s,
        _ => "",
    }
}

fn es(t: &Token, que: &str) -> bool {
    que.is_empty() || que.split('¦').any(|q| match (q, &t.tk) {
        ("NOMBRE", Tk::Ident(_)) | ("ENTERO", Tk::Int(_)) | ("DECIMAL", Tk::Float(..)) | ("TEXTO", Tk::Str(_)) => true,
        ("TIPO", Tk::Ident(s)) => s.starts_with(crate::lexico::es_mayuscula),
        ("ALGO", Tk::P(s)) => matches!(*s, "{" | ABRE_F),
        ("ALGO", tk) => *tk != Tk::Eof,
        (_, Tk::Ident(s)) if q.len() == 2 && q.ends_with('#') => {
            s.len() > 1 && s.as_bytes()[0] == q.as_bytes()[0] && s.bytes().skip(1).all(|c| c.is_ascii_digit())
        }
        _ => texto(t) == q,
    })
}

/// Si alrededor de `i` están esas fichas, la primera.
fn encajan(f: &[Token], i: usize, hay: &str) -> Option<usize> {
    let (empieza, hay) = hay.strip_prefix("^ ").map_or((false, hay), |h| (true, h));
    let son: Vec<&str> = hay.split(' ').collect();
    let primera = i.checked_sub(son.iter().position(|x| x.starts_with('·'))?)?;
    if empieza && primera > 0 && !es(&f[primera - 1], ";¦{¦}") {
        return None;
    }
    son.iter().enumerate().all(|(k, x)| f.get(primera + k).is_some_and(|t| es(t, x.trim_start_matches('·')))).then_some(primera)
}

fn es_ahi(s: &Sitio, mensaje: &str, donde: &str) -> bool {
    let (que, cual) = donde.split_once(':').unwrap_or((donde, ""));
    let vale = |x: &str| cual.split('¦').any(|c| c == x);
    match que {
        "" => true,
        "arriba" => s.arriba && mensaje.starts_with("se esperaba fn,"),
        "dentro" => vale(s.dentro),
        "manda" => vale(s.manda),
        "abre" => vale(s.abre),
        _ => cual.split('¦').any(|c| mensaje.starts_with(&format!("se esperaba '{c}'"))),
    }
}

/// Mira hacia atrás desde `i`: lo que se abre y sigue abierto, y las palabras de la sentencia.
fn sitio(f: &[Token], i: usize) -> Sitio {
    let mut s = Sitio::default();
    let (mut cerrados, mut en_la_sentencia, mut en_llaves) = (0, true, false);
    for k in (0..i).rev() {
        let t = texto(&f[k]);
        if matches!(t, ")" | "]" | "}") {
            cerrados += 1;
            en_la_sentencia &= t != "}";
            continue;
        }
        if matches!(t, "(" | "[" | "{") && cerrados > 0 {
            cerrados -= 1;
            continue;
        }
        if cerrados > 0 {
            continue;
        }
        if en_llaves {
            if let Some(p) = ["enum", "type", "match", "fn", "if", "while", "for", "else"].into_iter().find(|p| *p == t) {
                s.dentro = p;
                return s;
            }
            if matches!(t, ";" | "{") {
                return s;
            }
            continue;
        }
        if s.abre.is_empty() && t == "(" {
            s.abre = if k > 0 && es(&f[k - 1], "NOMBRE¦)¦]") { "f(" } else { "(" };
        } else if s.abre.is_empty() && t == "[" {
            s.abre = "[";
        }
        en_llaves = t == "{";
        en_la_sentencia &= !en_llaves && t != ";";
        if en_la_sentencia && s.manda.is_empty() {
            let claves = ["use", "type", "enum", "fn", "module", "const", "let", "for", "while", "if", "match", "return", "else"];
            s.manda = claves.into_iter().find(|p| *p == t).unwrap_or("");
        }
    }
    s.arriba = !en_llaves;
    s
}
