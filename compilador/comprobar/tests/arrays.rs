//! Arrays de tamaño fijo (F3.4): `Array[T, N]`, en la pila, sin `alloc`, solo de tipos que se copian.

use pacto_sintaxis::analizar;

fn codigos(src: &str) -> Vec<String> {
    match analizar(src) {
        Err(d) => vec![d.codigo.to_string()],
        Ok(p) => pacto_comprobar::comprobar(&p, "prueba.pacto").0.iter().map(|d| d.codigo.to_string()).collect(),
    }
}

/// Un programa cuya función `f` (sin efectos) lleva `cuerpo`.
fn con_f(cuerpo: &str) -> String {
    format!("module prueba\n\nfn f() {{\n{cuerpo}\n}}\n\nfn main() {{}}\n")
}

const BIEN: &str = "module prueba

fn suma(a: ref Array[U64, 4]) -> U64 {
    let mut s: U64 = 0;
    for x in a {
        s += x;
    }
    s
}

fn pon(a: mut Array[U64, 4], v: U64) {
    a[3] = v;
}

fn main(out: Key[Console]) effects { console.print } {
    let mut a: Array[U64, 4] = [1, 2, 3, 4];
    a[0] = 10;
    pon(mut a, 9);
    let b: Array[I32, 3] = Array.fill(7);
    out.print(suma(ref a));
    out.print(a.len());
    out.print(b[2]);
    for i in 0..a.len() {
        out.print(a[i]);
    }
    let c = a.copy();
    out.print(c[0]);
}
";

#[test]
fn array_bien_y_sin_alloc() {
    assert_eq!(codigos(BIEN), Vec::<String>::new());
}

#[test]
fn array_de_texto_es_error() {
    assert_eq!(codigos(&con_f("let a: Array[Text, 2] = [\"a\", \"b\"];")), vec!["E0702"]);
    assert_eq!(codigos(&con_f("let a: Array[List[U64], 1] = Array.fill([]);")), vec!["E0702"]);
}

#[test]
fn tamano_que_no_es_un_numero_es_error() {
    assert_eq!(codigos(&con_f("let a: Array[U64, U64] = Array.fill(0);")), vec!["E0702"]);
    assert_eq!(codigos(&con_f("let a: Array[U64] = Array.fill(0);")), vec!["E0702"]);
    assert_eq!(codigos(&con_f("let a: Array[U64, 0] = Array.fill(0);")), vec!["E0702"]);
}

#[test]
fn literal_de_otro_tamano_es_error() {
    assert_eq!(codigos(&con_f("let a: Array[U64, 3] = [1, 2];")), vec!["E0707"]);
}

#[test]
fn array_se_mueve_y_se_copia_con_copy() {
    assert_eq!(codigos(&con_f("let a: Array[U64, 2] = [1, 2];\nlet b = a;\nlet c = a[0];")), vec!["E0501"]);
    assert_eq!(codigos(&con_f("let a: Array[U64, 2] = [1, 2];\nlet b = a.copy();\nlet c = a[0];")), Vec::<String>::new());
}

#[test]
fn array_inmutable_no_se_escribe() {
    assert_eq!(codigos(&con_f("let a: Array[U64, 2] = [1, 2];\na[0] = 3;")), vec!["E0401"]);
}

#[test]
fn fill_sin_tipo_escrito_es_error() {
    assert_eq!(codigos(&con_f("let a = Array.fill(0);")), vec!["E0901"]);
}
