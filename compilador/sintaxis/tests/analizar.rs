//! El analizador acepta todo programa que el prototipo acepta, y el formato da el mismo texto que él.

use pacto_sintaxis::{analizar, fmt_expr};
use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// (programa, oro de su modelo o None si el prototipo no lo analizó).
fn programas() -> Vec<(PathBuf, Option<serde_json::Value>)> {
    let r = repo();
    let mut v = Vec::new();
    for dir in ["ejemplos", "fallos", "compilador/oro/extra"] {
        for f in fs::read_dir(r.join(dir)).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "pacto") {
                let rel = p.strip_prefix(&r).unwrap().to_str().unwrap().replace('/', "__");
                let caso = r.join("compilador/oro/casos").join(rel);
                // Los ejemplos de después del prototipo (F7) no tienen caso.
                if !caso.is_dir() {
                    continue;
                }
                let m = fs::read_to_string(caso.join("modelo/stdout")).unwrap();
                v.push((p, serde_json::from_str(&m).ok()));
            }
        }
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn analiza_todos_los_validos() {
    let mut mal = Vec::new();
    for (p, modelo) in programas() {
        let r = analizar(&fs::read_to_string(&p).unwrap());
        match (modelo.is_some(), r) {
            (true, Err(d)) => mal.push(format!("{}: {} {}", p.display(), d.codigo, d.mensaje)),
            (false, Ok(_)) => mal.push(format!("{}: el prototipo lo rechaza y aquí pasa", p.display())),
            _ => {}
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

#[test]
fn fmt_ida_y_vuelta() {
    let mut mal = Vec::new();
    let mut vistos = 0;
    for (p, modelo) in programas() {
        let Some(m) = modelo else { continue };
        let prog = analizar(&fs::read_to_string(&p).unwrap()).unwrap();
        let fns: Vec<_> = prog.items.iter().filter_map(|i| match i {
            pacto_sintaxis::ast::Item::Fn(f) => Some(f),
            _ => None,
        }).collect();
        for (f, mf) in fns.iter().zip(m["funciones"].as_array().unwrap()) {
            for (clase, cs) in [("requires", &f.requires), ("ensures", &f.ensures)] {
                for (c, mc) in cs.iter().zip(mf[clase].as_array().unwrap()) {
                    vistos += 1;
                    let (real, oro) = (fmt_expr(&c.expr), mc["codigo"].as_str().unwrap());
                    if real != oro {
                        mal.push(format!("{} {}: se esperaba {oro:?} y llega {real:?}", p.display(), f.nombre));
                    }
                }
            }
        }
    }
    assert!(vistos >= 8, "solo {vistos} contratos comparados");
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}
