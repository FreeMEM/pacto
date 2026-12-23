//! Cambiar el signo de un entero sin signo solo vale para el cero: es E0709, no un fallo al ejecutar.

use pacto_sintaxis::analizar;

fn codigos(cuerpo: &str) -> Vec<String> {
    let src = format!("module prueba\n\ntype T {{ n: U16 }}\n\nfn f(a: U32, b: I32, t: ref T, l: ref List[U8]) effects {{ alloc }} {{\n{cuerpo}\n}}\n\nfn main() {{}}\n");
    let p = analizar(&src).unwrap_or_else(|d| panic!("{}: {src}", d.mensaje));
    pacto_comprobar::comprobar(&p, "prueba.pacto").0.iter().map(|d| d.codigo.to_string()).collect()
}

#[test]
fn sin_signo_es_e0709() {
    for c in ["let x: I32 = -a;", "let x: I32 = if b > 0 { b } else { -a };", "let x = -t.n;", "let x = -l[0];", "let x = -(a + 1);", "let x = -l.len();"] {
        assert_eq!(codigos(c), vec!["E0709"], "{c}");
    }
}

#[test]
fn con_signo_y_literales_valen() {
    for c in ["let x = -b;", "let x = -5;", "let x: I64 = -(3 + 4);", "let c: I64 = a;\nlet x = -c;", "let x = -1.5;"] {
        assert_eq!(codigos(c), Vec::<String>::new(), "{c}");
    }
}
