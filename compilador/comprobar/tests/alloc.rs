//! Reservar memoria es un efecto (F3.4): `alloc`. Una función sin él no reserva memoria en el montón.

use pacto_sintaxis::analizar;

fn diags(src: &str) -> Vec<pacto_sintaxis::Diag> {
    match analizar(src) {
        Err(d) => vec![d],
        Ok(p) => pacto_comprobar::comprobar(&p, "prueba.pacto").0,
    }
}

fn codigos(src: &str) -> Vec<String> {
    diags(src).iter().map(|d| d.codigo.to_string()).collect()
}

/// Un programa con una función `f(t: ref Text, l: mut List[U64], n: U64)` de cuerpo `cuerpo` y efectos `efectos`.
fn con_f(efectos: &str, cuerpo: &str) -> String {
    let e = if efectos.is_empty() { String::new() } else { format!(" effects {{ {efectos} }}") };
    format!("module prueba\n\ntype R {{\n    a: U64,\n    b: Bool,\n}}\n\nfn f(t: ref Text, l: mut List[U64], n: U64, out: Key[Console]){e} {{\n{cuerpo}\n}}\n\nfn main() {{}}\n")
}

#[test]
fn push_sin_alloc_es_e0201() {
    assert_eq!(codigos(&con_f("", "l.push(1);")), vec!["E0201"]);
    assert_eq!(codigos(&con_f("alloc", "l.push(1);")), Vec::<String>::new());
}

#[test]
fn concatenar_en_un_if_es_e0201() {
    assert_eq!(codigos(&con_f("", "if n > 0 {\n    let x = t + \"!\";\n}")), vec!["E0201"]);
}

#[test]
fn to_text_en_una_llave_es_e0201() {
    let d = diags(&con_f("console.print", "out.print(n.to_text());"));
    assert_eq!(d.iter().map(|d| d.codigo.to_string()).collect::<Vec<_>>(), vec!["E0201"]);
    assert!(d[0].mensaje.contains("'alloc'"), "{}", d[0].mensaje);
}

#[test]
fn cada_operacion_que_reserva_lo_pide() {
    for c in ["let x = [1, 2];", "let x = t.lines();", "let x = t.split(\";\");", "let x = t.to_upper();",
              "let x = t.copy();", "let x = n.to_text();"] {
        assert_eq!(codigos(&con_f("", c)), vec!["E0201"], "{c}");
    }
}

#[test]
fn llamar_a_una_funcion_con_alloc_lo_pide() {
    let src = "module prueba\n\nfn g() -> List[U64] effects { alloc } {\n    [1]\n}\n\nfn f() -> U64 {\n    g().len()\n}\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0201"]);
}

#[test]
fn las_llaves_que_dan_texto_nuevo_lo_piden() {
    let src = "module prueba\n\nfn main(disk: Key[FsRead]) -> Result[(), IoError] effects { fs.read } {\n    let t = disk.read_text(\"a\")?;\n    Ok(())\n}\n";
    assert_eq!(codigos(src), vec!["E0201"]);
}

#[test]
fn alloc_sin_usar_es_w0201() {
    let src = con_f("alloc", "let x = n + 1;");
    let p = analizar(&src).unwrap();
    let (errores, avisos) = pacto_comprobar::comprobar(&p, "prueba.pacto");
    assert!(errores.is_empty());
    assert_eq!(avisos.iter().map(|d| d.codigo.to_string()).collect::<Vec<_>>(), vec!["W0201"]);
}

#[test]
fn alloc_en_un_contrato_es_e0202() {
    let src = "module prueba\n\nfn f(a: ref Text, b: ref Text) requires (a + b).len() > 0 {\n}\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0202"]);
}

#[test]
fn lo_que_no_reserva_no_lo_pide() {
    for c in ["let x: List[U64] = [];", "let x = t.trim();", "let x = l.pop();", "let r = R { a: n, b: true };",
              "let o = Some(n);", "let k = t.len();", "let c = t.contains(\"a\");", "let m = n.copy();"] {
        assert_eq!(codigos(&con_f("", c)), Vec::<String>::new(), "{c}");
    }
    for c in ["out.print(42);", "out.print(n);", "out.print(true);", "out.print(t);"] {
        assert_eq!(codigos(&con_f("console.print", c)), Vec::<String>::new(), "{c}");
    }
}

/// Escribir una lista, un registro o una variante construye su texto: eso sí reserva.
#[test]
fn escribir_una_lista_o_un_registro_lo_pide() {
    for c in ["out.print(l);", "out.print(R { a: n, b: true });", "out.print(Some(n));"] {
        assert_eq!(codigos(&con_f("console.print", c)), vec!["E0201"], "{c}");
    }
}

/// `old(x)` de algo que no se copia solo lo copia entero al entrar: reserva memoria, y en un contrato es E0202.
/// Se escribe `old(l.len())`, que no copia nada (F3.4).
#[test]
fn old_de_una_lista_es_e0202() {
    let src = "module t\nfn g(l: mut List[U64])\n    ensures l.len() == old(l).len()\n{\n    l[0] = 3;\n}\n";
    assert_eq!(codigos(src), vec!["E0202"]);
    let bien = "module t\nfn g(l: mut List[U64])\n    ensures l.len() == old(l.len())\n{\n    l[0] = 3;\n}\n";
    assert!(codigos(bien).is_empty(), "{:?}", codigos(bien));
}

#[test]
fn copiar_un_registro_de_numeros_no_reserva() {
    let con = |campo: &str| format!("module prueba\n\ntype D {{\n    n: Array[U8, 4],\n    {campo},\n}}\n\ntype R {{\n    d: D,\n    o: Option[U64],\n}}\n\nfn f(r: ref R) -> R {{\n    r.copy()\n}}\n\nfn main() {{}}\n");
    assert_eq!(codigos(&con("x: F32")), Vec::<String>::new());
    assert_eq!(codigos(&con("x: Text")), vec!["E0201"]);
    assert_eq!(codigos(&con("x: List[U8]")), vec!["E0201"]);
}

/// En un registro genérico cuentan los tipos con los que se usa, no el nombre de sus parámetros.
#[test]
fn copiar_un_registro_generico_mira_sus_tipos() {
    let con = |cond: &str, de: &str| format!("module prueba\n\ntype Caja[T] {{\n    dentro: T,\n}}\n\nfn f[T{cond}](c: ref Caja[{de}], x: T) -> T {{\n    let d = c.copy();\n    x\n}}\n\nfn main() {{}}\n");
    assert_eq!(codigos(&con(": Copy", "T")), Vec::<String>::new());
    assert_eq!(codigos(&con(": Copy", "U64")), Vec::<String>::new());
    assert_eq!(codigos(&con(": Copy", "Text")), vec!["E0201"]);
    assert_eq!(codigos(&con("", "Caja[Text]")), vec!["E0201"]);
}
