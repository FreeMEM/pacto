//! Números con decimales (F3.2): el léxico los lee, el comprobador los tipa sin mezclarlos con los enteros.

use pacto_sintaxis::lexico::{tokenize, Tk};
use pacto_sintaxis::analizar;

/// Los códigos de error de un programa, o el de sintaxis si no se analiza.
fn codigos(src: &str) -> Vec<String> {
    match analizar(src) {
        Err(d) => vec![format!("sintaxis {}: {}", d.codigo, d.mensaje)],
        Ok(p) => pacto_comprobar::comprobar(&p, "prueba.pacto").0.iter().map(|d| d.codigo.to_string()).collect(),
    }
}

/// Un programa con una función `f` que lleva `cuerpo` y un `main` vacío.
fn en_f(cuerpo: &str) -> String {
    format!("module prueba\n\nfn g(n: U64) -> U64 {{ n }}\n\nfn f() effects {{ alloc }} {{\n{cuerpo}\n}}\n\nfn main() {{}}\n")
}

#[test]
fn decimales_bien() {
    let src = en_f(
        "let x: F64 = 1.5;\nlet y = x * 2.0 + 1.0e-3;\nlet z: F32 = 0.5;\nlet w = z / 2.0;\nlet n = y.to_i64();\n\
         let r = (y.sqrt() + x.abs()).to_text();\nlet m = 3.to_f64() + x;\nlet b = x < y;\nlet c = -x;\nlet d: F32 = w.to_f32() + z;\nlet e = 0.1 + 0.2 == 0.3;",
    );
    assert_eq!(codigos(&src), Vec::<String>::new());
}

#[test]
fn mezclar_es_e0707() {
    for c in ["let a = 1.5 + 1;", "let a: F32 = 0.5;\nlet b: F64 = 0.5;\nlet c = a + b;", "let a = 5.5 % 2.0;"] {
        assert_eq!(codigos(&en_f(c)), vec!["E0707"], "{c}");
    }
}

#[test]
fn decimal_no_sirve_de_entero() {
    for c in ["let l = [1, 2];\nlet a = l[1.0];", "for i in 0.0..3.0 {}", "let a = g(2.0);"] {
        assert_eq!(codigos(&en_f(c)), vec!["E0707"], "{c}");
    }
}

#[test]
fn rango_sigue_siendo_rango() {
    assert_eq!(codigos(&en_f("for i in 0..3 {}\nlet a = 1.5e3;\nlet b = 7.to_f64();\nlet l = [1];\nlet c = l.len();")), Vec::<String>::new());
    let (t, _) = tokenize("0..3").unwrap();
    let tk: Vec<Tk> = t.into_iter().map(|t| t.tk).collect();
    assert_eq!(tk, vec![Tk::Int(0), Tk::P(".."), Tk::Int(3), Tk::Eof]);
    let (t, _) = tokenize("1.5e3 2.0e-2 7.x").unwrap();
    let tk: Vec<Tk> = t.into_iter().map(|t| t.tk).collect();
    assert_eq!(tk, vec![Tk::Float(1500.0, "1.5e3".into()), Tk::Float(0.02, "2.0e-2".into()), Tk::Int(7), Tk::P("."), Tk::Ident("x".into()), Tk::Eof]);
}
