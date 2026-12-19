//! Las comprobaciones que `demostrar` quita y las que deja, sobre programas pequeños.

use pacto_mir::{bajar, demostrar, mostrar, Informe, Mir};

fn mir(src: &str) -> Mir {
    let p = pacto_sintaxis::analizar(src).unwrap();
    let (errores, _) = pacto_comprobar::comprobar(&p, "");
    assert!(errores.is_empty(), "{:?}", errores.iter().map(|d| &d.mensaje).collect::<Vec<_>>());
    let t = pacto_comprobar::tipado::tipar(&p).unwrap();
    bajar(&t)
}

/// La MIR tras demostrar, escrita, y el informe.
fn tras(src: &str) -> (String, Informe) {
    let mut m = mir(src);
    let inf = demostrar(&mut m);
    (mostrar(&m), inf)
}

/// El texto de la función `nombre` dentro de la MIR entera.
fn funcion<'a>(m: &'a str, nombre: &str) -> &'a str {
    let ini = m.find(&format!("fn {nombre}(")).unwrap_or_else(|| panic!("sin fn {nombre} en:\n{m}"));
    let resto = &m[ini..];
    let fin = resto[1..].find("\nfn ").map(|i| i + 1).unwrap_or(resto.len());
    &resto[..fin]
}

#[test]
fn constantes_que_caben_no_se_comprueban() {
    let (m, inf) = tras("module t\nfn main() {\n    let x: U8 = 100;\n    let y = x + 27;\n}\n");
    assert!(!funcion(&m, "main").contains("check desborde"), "{m}");
    assert_eq!(inf.quitadas, 1, "{m}");
}

#[test]
fn parametro_sin_cota_se_comprueba() {
    let (m, inf) = tras("module t\nfn f(a: U8) -> U8 {\n    a + 1\n}\nfn main() {\n    let y = f(1);\n}\n");
    assert!(funcion(&m, "f").contains("check desborde + U8 @3:7"), "{m}");
    assert!(inf.quedan.iter().any(|q| q.funcion == "f" && q.tipo == "desbordamiento" && q.pos.linea == 3), "{m}");
}

#[test]
fn division_por_constante_no_cero() {
    let (m, _) = tras("module t\nfn f(a: U64) -> U64 {\n    a / 4\n}\nfn main() {\n    let y = f(9);\n}\n");
    assert!(!funcion(&m, "f").contains("check divcero"), "{m}");
}

#[test]
fn bucle_que_crece_termina_y_comprueba() {
    let src = "module t\nfn main() {\n    let mut x: U64 = 1;\n    let mut i: U64 = 0;\n    while i < 10 {\n        x = x * 2;\n        i += 1;\n    }\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "main").contains("check desborde * U64"), "{m}");
}
