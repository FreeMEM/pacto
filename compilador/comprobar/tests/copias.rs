//! Nada se copia sin decirlo (F3.3): leer un campo que no se copia lo mueve o es un error con arreglo, de una lista
//! no se saca nada, y `match`/`for` no copian.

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

/// Un programa con el registro `R` y una función `f` que lleva `cuerpo`.
fn con_r(cuerpo: &str) -> String {
    format!("module prueba\n\ntype R {{\n    nombre: Text,\n    n: U64,\n}}\n\nfn f() effects {{ alloc }} {{\n{cuerpo}\n}}\n\nfn main() {{}}\n")
}

#[test]
fn mover_un_campo_bien() {
    for c in ["let r = R { nombre: \"a\", n: 1 };\nlet k = r.n;\nlet x = r.nombre;",
              "let r = R { nombre: \"a\", n: 1 };\nlet x = ref r.nombre;\nlet m = r.n;",
              "let l = [\"a\"];\nlet x = ref l[0];\nlet y = l[0].copy();",
              "let r = R { nombre: \"a\", n: 1 };\nif r.n > 0 {\n let x = r.nombre;\n}"] {
        assert_eq!(codigos(&con_r(c)), Vec::<String>::new(), "{c}");
    }
}

#[test]
fn registro_deshecho_es_e0501() {
    let c = "let r = R { nombre: \"a\", n: 1 };\nlet x = r.nombre;\nlet m = r.n;";
    assert_eq!(codigos(&con_r(c)), vec!["E0501"]);
}

#[test]
fn copia_escondida_es_e0506() {
    let d = diags(&con_r("let l = [\"a\"];\nlet x = l[0];"));
    assert_eq!(d.iter().map(|d| d.codigo).collect::<Vec<_>>(), vec!["E0506"]);
    let acciones: Vec<&str> = d[0].arreglos.iter().map(|a| a.accion.as_str()).collect();
    assert!(acciones.contains(&"prestar") && acciones.contains(&"copiar"), "{acciones:?}");
    let prestado = "module prueba\n\ntype R {\n    nombre: Text,\n    n: U64,\n}\n\nfn h(r: ref R) -> Text { r.nombre }\n\nfn main() {}\n";
    assert_eq!(codigos(prestado), vec!["E0506"]);
    let en_for = "let l = [R { nombre: \"a\", n: 1 }];\nlet mut fuera: List[Text] = [];\nfor r in l { fuera.push(r.nombre); }";
    assert_eq!(codigos(&con_r(en_for)), vec!["E0506"]);
}

#[test]
fn match_que_cambia_lo_mirado_es_e0505() {
    let c = "let mut o = Some(\"a\");\nmatch o {\n Some(x) => { o = None; let n = x.len(); },\n None => {},\n}";
    assert_eq!(codigos(&con_r(c)), vec!["E0505"]);
    // Detrás de lo último que nombra lo ligado, sí.
    let c = "let mut o = Some(\"a\");\nmatch o {\n Some(x) => { let n = x.len(); o = None; },\n None => {},\n}";
    assert_eq!(codigos(&con_r(c)), Vec::<String>::new());
}

#[test]
fn match_sobre_temporal_mueve() {
    let c = "let mut l: List[Text] = [];\nmatch Some(\"a\".copy()) {\n Some(x) => l.push(x),\n None => {},\n}";
    assert_eq!(codigos(&con_r(c)), Vec::<String>::new());
}
