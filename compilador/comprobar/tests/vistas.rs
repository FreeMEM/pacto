//! Vistas de texto (F3.3): `lines`, `split` y `trim` no copian; mientras vive una vista, su origen no cambia, y una
//! vista no se guarda sin `.copy()`.

use pacto_sintaxis::analizar;

fn diags(src: &str) -> Vec<pacto_sintaxis::Diag> {
    match analizar(src) {
        Err(d) => vec![d],
        Ok(p) => pacto_comprobar::comprobar(&p, "prueba.pacto").0,
    }
}

/// Los códigos de error de un programa.
fn codigos(src: &str) -> Vec<String> {
    diags(src).iter().map(|d| d.codigo.to_string()).collect()
}

/// Un programa con una función `f` que lleva `cuerpo` y un `main` vacío.
fn en_f(cuerpo: &str) -> String {
    format!("module prueba\n\nfn f() effects {{ alloc }} {{\n{cuerpo}\n}}\n\nfn main() {{}}\n")
}

#[test]
fn leer_vistas_bien() {
    let c = "let t = \"a;b\\nc;d\";\nlet mut n: U64 = 0;\nfor l in t.lines() {\n let p = l.split(\";\");\n if p[0].trim() == \"a\" { n += 1; }\n}\nlet k = t.trim().copy();\nlet mut u = t.trim();\nu = u + \"!\";";
    assert_eq!(codigos(&en_f(c)), Vec::<String>::new());
}

#[test]
fn origen_no_cambia_con_vista_viva() {
    for c in [
        "let mut t = \"a b\";\nlet v = t.trim();\nt = \"c\";\nlet n = v.len();",
        "let mut t = \"a\";\nfor l in t.lines() {\n let p = l.split(\";\");\n t = \"x\";\n}",
        "let t = \"a\";\nlet v = t.trim();\nlet u = t;\nlet n = v.len();",
    ] {
        assert_eq!(codigos(&en_f(c)), vec!["E0505"], "{c}");
    }
}

#[test]
fn vista_sin_vivir_no_protege() {
    for c in [
        "let mut t = \"a b\";\nif true {\n let v = t.trim();\n}\nt = \"c\";",
        "let mut t = \"a b\";\nlet v = t.trim();\nlet n = v.len();\nt = \"c\";",
        "let t = \"a\";\nlet v = t.trim();\nif v.is_empty() { let u = t; } else { let n = v.len(); let u = t; }",
    ] {
        assert_eq!(codigos(&en_f(c)), Vec::<String>::new(), "{c}");
    }
}

#[test]
fn vista_no_se_guarda() {
    for c in [
        "let t = \"a\";\nlet mut l: List[Text] = [];\nl.push(t.trim());",
        "let t = \"a\";\nlet mut fuera: List[Text] = [];\nfor x in t.lines() { fuera.push(x); }",
    ] {
        assert_eq!(codigos(&en_f(c)), vec!["E0506"], "{c}");
    }
    let src = "module prueba\n\nfn f(t: ref Text) -> Text { t.trim() }\n\nfn main() {}\n";
    let d = diags(src);
    assert_eq!(d.iter().map(|d| d.codigo.to_string()).collect::<Vec<_>>(), vec!["E0506"]);
    assert!(d[0].arreglos.iter().any(|a| a.descripcion.contains(".copy()")), "{:?}", d[0].arreglos);
}

#[test]
fn vista_de_temporal_es_e0507() {
    assert_eq!(codigos(&en_f("let v = (\"a\" + \"b\").trim();")), vec!["E0507"]);
}
