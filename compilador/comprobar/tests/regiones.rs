//! Regiones (F3.3): una función devuelve algo prestado de sus parámetros si escribe la región, y en la llamada el
//! resultado protege a los argumentos de esa región.

use pacto_sintaxis::analizar;

fn codigos(src: &str) -> Vec<String> {
    match analizar(src) {
        Err(d) => vec![d.codigo.to_string()],
        Ok(p) => pacto_comprobar::comprobar(&p, "prueba.pacto").0.iter().map(|d| d.codigo.to_string()).collect(),
    }
}

#[test]
fn regiones_bien() {
    let src = "module prueba\n\ntype E {\n    n: U64,\n}\n\n\
        fn mayor['a](l: ref['a] List[E]) -> ref['a] E {\n    let mut m: U64 = 0;\n    for i in 0..l.len() {\n        if l[i].n > l[m].n { m = i; }\n    }\n    ref l[m]\n}\n\n\
        fn campo['a](t: ref['a] Text) -> ref['a] Text { t.trim() }\n\n\
        fn largo['a](a: ref['a] Text, b: ref['a] Text) -> ref['a] Text {\n    if a.len() >= b.len() { a } else { b }\n}\n\n\
        fn main() effects { alloc } {\n    let l = [E { n: 1 }, E { n: 3 }];\n    let g = mayor(ref l);\n    let k = g.n;\n    let t = \" x \";\n    let c = campo(ref t);\n    let u = largo(ref t, ref c);\n}\n";
    assert_eq!(codigos(src), Vec::<String>::new());
}

#[test]
fn origen_protegido_tras_la_llamada() {
    let src = "module prueba\n\ntype E {\n    n: U64,\n}\n\nfn primero['a](l: ref['a] List[E]) -> ref['a] E { ref l[0] }\n\n\
        fn main() effects { alloc } {\n    let mut l = [E { n: 1 }];\n    let g = primero(ref l);\n    l.push(E { n: 2 });\n    let n = g.n;\n}\n";
    assert_eq!(codigos(src), vec!["E0505"]);
}

#[test]
fn lo_devuelto_cuelga_de_la_region() {
    let src = "module prueba\n\nfn f['a](a: ref['a] Text, b: ref Text) -> ref['a] Text { b }\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0503"]);
}

#[test]
fn sin_region_sigue_siendo_e0503_y_region_desconocida_e0508() {
    let f08 = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fallos/f08_prestamo_devuelto.pacto")).unwrap();
    assert!(codigos(&f08).contains(&"E0503".to_string()));
    let src = "module prueba\n\nfn f['a](x: ref['b] Text) -> ref['a] Text { x }\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0508"]);
}

#[test]
fn apostrofo_suelto_es_e0001() {
    for s in ["module p\nfn f['](x: ref Text) {}\nfn main() {}\n", "module p\nfn f['1](x: ref Text) {}\nfn main() {}\n"] {
        assert_eq!(codigos(s), vec!["E0001"], "{s}");
    }
}

/// Un préstamo que no es un texto se devuelve con `return` en cada rama, no como valor de un `if` o un `match`.
#[test]
fn prestamo_por_ramas_es_e0503() {
    let src = "module prueba\n\nfn f['a](a: ref['a] List[U64], b: ref['a] List[U64]) -> ref['a] List[U64] {\n    if a.len() > 0 { a } else { b }\n}\n\nfn main() {}\n";
    assert_eq!(codigos(src), vec!["E0503"]);
    let bien = "module prueba\n\nfn f['a](a: ref['a] List[U64], b: ref['a] List[U64]) -> ref['a] List[U64] {\n    if a.len() > 0 {\n        return a;\n    }\n    b\n}\n\nfn main() {}\n";
    assert_eq!(codigos(bien), Vec::<String>::new());
}

/// Un literal de texto se presta con `ref`, con región o sin ella; algo recién hecho, solo sin ella (E0507). Con `mut`,
/// ninguno de los dos (E0403).
#[test]
fn literal_prestado() {
    let bien = "module prueba\n\nfn limpio['a](t: ref['a] Text) -> ref['a] Text { t.trim() }\n\nfn lee(t: ref Text) -> U64 { t.len() }\n\n\
        fn main() {\n    let c = limpio(ref \"  abc  \");\n    let n = lee(ref \"a\");\n    let k = c.len() + n;\n}\n";
    assert_eq!(codigos(bien), Vec::<String>::new());
    let hecho = "module prueba\n\nfn lee(t: ref Text) -> U64 { t.len() }\n\n\
        fn main() effects { alloc } {\n    let n = lee(ref \"a\" + \"b\");\n}\n";
    assert_eq!(codigos(hecho), Vec::<String>::new());
    let mal = "module prueba\n\nfn limpio['a](t: ref['a] Text) -> ref['a] Text { t.trim() }\n\nfn cambia(t: mut Text) {}\n\n\
        fn main() effects { alloc } {\n    let c = limpio(ref \"a\" + \"b\");\n    cambia(mut \"x\");\n    cambia(mut \"a\" + \"b\");\n}\n";
    assert_eq!(codigos(mal), vec!["E0507", "E0403", "E0403"]);
}

/// `mut['a]`: la función puede cambiar lo prestado y devolver un préstamo de ello.
#[test]
fn mut_region_bien() {
    let src = "module prueba\n\ntype E {\n    n: U64,\n}\n\n\
        fn primero['a](l: mut['a] List[E]) -> ref['a] E effects { alloc } {\n    l.push(E { n: 2 });\n    ref l[0]\n}\n\n\
        fn main() effects { alloc } {\n    let mut l = [E { n: 1 }];\n    let g = primero(mut l);\n    let k = g.n;\n}\n";
    assert_eq!(codigos(src), Vec::<String>::new());
}

/// Lo devuelto por una función con `mut['a]` protege al argumento igual que con `ref['a]`.
#[test]
fn mut_region_protege_tras_la_llamada() {
    let src = "module prueba\n\ntype E {\n    n: U64,\n}\n\n\
        fn primero['a](l: mut['a] List[E]) -> ref['a] E effects { alloc } {\n    l.push(E { n: 2 });\n    ref l[0]\n}\n\n\
        fn main() effects { alloc } {\n    let mut l = [E { n: 1 }];\n    let g = primero(mut l);\n    l.push(E { n: 3 });\n    let k = g.n;\n}\n";
    assert_eq!(codigos(src), vec!["E0505"]);
}

/// Un parámetro propio no lleva región: no hay préstamo del que colgar.
#[test]
fn own_no_lleva_region() {
    for s in ["module p\n\nfn f['a](t: own['a] Text) -> ref['a] Text { ref t }\n\nfn main() {}\n",
              "module p\n\nfn f['a](t: ['a] Text) -> ref['a] Text { ref t }\n\nfn main() {}\n"] {
        assert_eq!(codigos(s), vec!["E0001"], "{s}");
    }
}
