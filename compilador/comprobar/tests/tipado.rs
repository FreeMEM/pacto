//! El tipado completo que necesita `pacto build`: cada expresión con un tipo concreto.

use pacto_comprobar::tipado::{tipar, TExpr, TK, TN};
use pacto_sintaxis::analizar;
use std::path::Path;

fn raiz() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Recorre todas las expresiones de un programa tipado.
fn cada_expr(e: &TExpr, f: &mut dyn FnMut(&TExpr)) {
    f(e);
    e.hijos(&mut |h| cada_expr(h, f));
}

fn tiene_desconocido(t: &TN) -> bool {
    match t {
        TN::Desconocido => true,
        TN::List(a) | TN::Opt(a) => tiene_desconocido(a),
        TN::Res(a, b) => tiene_desconocido(a) || tiene_desconocido(b),
        _ => false,
    }
}

#[test]
fn tipa_todos_los_validos() {
    let mut vistos = 0;
    for dir in ["ejemplos", "compilador/oro/extra", "fallos", "compilador/oro/flotante"] {
        for f in std::fs::read_dir(raiz().join(dir)).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_none_or(|x| x != "pacto") {
                continue;
            }
            let src = std::fs::read_to_string(&f).unwrap();
            let Ok(p) = analizar(&src) else { continue };
            let (errores, _) = pacto_comprobar::comprobar(&p, "");
            if !errores.is_empty() {
                continue;
            }
            vistos += 1;
            let t = tipar(&p).unwrap_or_else(|e| panic!("{}: {:?}", f.display(), e.iter().map(|d| &d.mensaje).collect::<Vec<_>>()));
            for func in &t.funciones {
                for l in &func.locales {
                    assert!(!tiene_desconocido(&l.ty), "{}: local {} sin tipo", f.display(), l.nombre);
                }
                func.cada_expr(&mut |e| cada_expr(e, &mut |x| {
                    assert!(!tiene_desconocido(&x.ty), "{}:{}: expresión sin tipo: {:?}", f.display(), x.pos.linea, x.k);
                }));
            }
        }
    }
    assert!(vistos >= 20, "solo {vistos} programas válidos");
}

fn tipo_del_literal(src: &str, valor: i128) -> TN {
    let p = analizar(src).unwrap();
    let t = tipar(&p).unwrap();
    let mut hallado = None;
    for func in &t.funciones {
        func.cada_expr(&mut |e| cada_expr(e, &mut |x| {
            if matches!(x.k, TK::Int(v) if v == valor) {
                hallado = Some(x.ty.clone());
            }
        }));
    }
    hallado.expect("no está el literal")
}

#[test]
fn literal_toma_el_tipo_del_contexto() {
    let u8 = tipo_del_literal("module t\nfn main() {\n    let x: U8 = 200;\n}\n", 200);
    assert_eq!(u8.nombre(), "U8");
    let u16 = tipo_del_literal("module t\nfn f(a: U16) -> U16 { a }\nfn main() {\n    let y = f(7);\n}\n", 7);
    assert_eq!(u16.nombre(), "U16");
    let i64 = tipo_del_literal("module t\nfn main() {\n    let z = 5;\n}\n", 5);
    assert_eq!(i64.nombre(), "I64");
}

#[test]
fn lista_vacia_sin_pista_es_e0901() {
    let src = "module t\nfn main(out: Key[Console]) effects { alloc, console.print } {\n    let xs = [];\n    out.print(xs.len().to_text());\n}\n";
    let p = analizar(src).unwrap();
    assert!(pacto_comprobar::comprobar(&p, "").0.is_empty());
    let errores = tipar(&p).expect_err("debe pedir el tipo");
    assert_eq!(errores[0].codigo, "E0901");
    assert_eq!(errores[0].pos.linea, 3);
    assert_eq!(errores[0].arreglos[0].accion, "anotar_tipo");
}
