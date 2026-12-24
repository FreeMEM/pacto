//! El compilador de Pacto escrito en Pacto (`propio/`): cada pieza da lo mismo que la de Rust en todos los `.pacto` del
//! repositorio, también en los que están mal a propósito.

use pacto_sintaxis::lexico::{Tk, tokenize};
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (como en `nativo.rs`).
fn biblioteca() -> PathBuf {
    let compilador = repo().join("compilador");
    let destino = compilador.join("target/rt-pruebas");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
        .current_dir(&compilador).output().unwrap();
    assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
    destino.join("release/libpacto_rt.a")
}

/// Los `.pacto` que hay bajo `d`, como rutas relativas al repositorio.
fn programas(d: &Path, sale: &mut Vec<String>) {
    for e in std::fs::read_dir(d).unwrap() {
        let p = e.unwrap().path();
        let nombre = p.file_name().unwrap().to_str().unwrap();
        if p.is_dir() {
            if !matches!(nombre, "target" | "node_modules" | "pactocode") && !nombre.starts_with('.') {
                programas(&p, sale);
            }
        } else if nombre.ends_with(".pacto") {
            sale.push(p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string());
        }
    }
}

/// Lo que tiene que escribir `propio/fichas.pacto` de un programa, con los números por su valor.
fn fichas(fuente: &str) -> String {
    let toks = match tokenize(fuente) {
        Ok((t, _)) => t,
        Err(e) => {
            let arreglo = e.arreglos.first().map(|a| a.descripcion.as_str()).unwrap_or("");
            return format!("{} {} error {} {} | {arreglo}\n", e.pos.linea, e.pos.columna, e.codigo, e.mensaje);
        }
    };
    let mut s = String::new();
    for t in toks {
        let (clase, texto) = match &t.tk {
            Tk::Int(n) => ("entero", n.to_string()),
            Tk::Float(x) => ("decimal", x.to_string()),
            Tk::Str(x) => ("texto", x.clone()),
            Tk::Ident(x) => ("nombre", x.clone()),
            Tk::Region(x) => ("region", x.clone()),
            Tk::Kw(x) => ("clave", x.to_string()),
            Tk::P(x) => ("signo", x.to_string()),
            Tk::Eof => ("fin", String::new()),
        };
        s += &format!("{} {} {clase} {:?}\n", t.pos.linea, t.pos.columna, texto.as_bytes());
    }
    s
}

/// Una línea de `propio/fichas.pacto` con el número, que sale como está escrito, por su valor.
fn por_su_valor(l: &str) -> String {
    let mut v = l.splitn(4, ' ');
    let (Some(linea), Some(col), Some(clase @ ("entero" | "decimal")), Some(bytes)) = (v.next(), v.next(), v.next(), v.next()) else { return l.into() };
    let t: String = bytes.trim_matches(['[', ']']).split(", ").map(|b| b.parse::<u8>().unwrap() as char).collect();
    let n = match t.strip_prefix("0x") {
        Some(h) => i128::from_str_radix(h, 16).unwrap().to_string(),
        None if clase == "entero" => t.parse::<i128>().unwrap().to_string(),
        None => t.parse::<f64>().unwrap().to_string(),
    };
    format!("{linea} {col} {clase} {:?}", n.as_bytes())
}

#[test]
fn el_lexico_da_las_mismas_fichas() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let bin = d.join("fichas");
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", "propio/fichas.pacto", "-o", bin.to_str().unwrap()])
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut todos = Vec::new();
    programas(&repo(), &mut todos);
    todos.sort();
    assert!(todos.len() > 400, "faltan programas: hay {}", todos.len());
    // Lo que no sale en ningún programa: cada error, y las rarezas de números, letras y textos con `f`.
    let sueltos = ["a ñandú Ωmega _x1 'región 0x_fF 1_000 1.5e-9 2.5e 0..3 7.x 1.0E+3", "\"sin cerrar", "f\"sin {x", "f\"a {\"b\"} {{c}} {f\"{ {1} }\"}\"",
                   "f\"a } b\"", "f\"{\nx}\"", "a && b", "a || b", "!a", "a != b", "€", "x '1", "\"\\q\"", "\"\\ñ\"", "\"\\", "\"ñ\\0\\t\\\\\\\"\" x",
                   "// solo\r\n\t/// doc ñ\n", "", "\"a\\\n\"", "f\"ñ{x}ñ\" y", "a#b", "× ÷", "<<=>>=+%=..->"];
    for (i, t) in sueltos.iter().enumerate() {
        let p = d.join(format!("suelto{i}.pacto"));
        std::fs::write(&p, t).unwrap();
        todos.push(p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string());
    }
    let o = Command::new(&bin).args(&todos).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let sale = String::from_utf8(o.stdout).unwrap();
    let suyas: Vec<&str> = sale.strip_prefix("= ").unwrap().split("\n= ").collect();
    assert_eq!(suyas.len(), todos.len());
    let mut mal = Vec::new();
    for (ruta, suya) in todos.iter().zip(suyas) {
        let fuente = std::fs::read_to_string(repo().join(ruta)).unwrap();
        let suya: Vec<String> = suya.lines().skip(1).filter(|l| l.split(' ').nth(2) != Some("comentario")).map(por_su_valor).collect();
        let de_rust = fichas(&fuente);
        let de_rust: Vec<String> = de_rust.lines().map(String::from).collect();
        if let Some(i) = (0..suya.len().max(de_rust.len())).find(|&i| suya.get(i) != de_rust.get(i)) {
            mal.push(format!("{ruta}: pacto {:?}, rust {:?}", suya.get(i), de_rust.get(i)));
        }
    }
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.join("\n"));
}
