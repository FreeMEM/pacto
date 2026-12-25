//! El compilador de Pacto escrito en Pacto (`propio/`): cada pieza da lo mismo que la de Rust en todos los `.pacto` del
//! repositorio, también en los que están mal a propósito.

mod arbol;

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

/// Compila `propio/<cual>.pacto` y lo pasa por todos los programas del repositorio y por los `sueltos`. Da lo que ha
/// escrito de cada uno, con su ruta y su fuente.
fn pasa(cual: &str, sueltos: &[String]) -> Vec<(String, String, String)> {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("propio-{cual}"));
    std::fs::create_dir_all(&d).unwrap();
    let bin = d.join("programa");
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", &format!("propio/{cual}.pacto"), "-o", bin.to_str().unwrap()])
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut todos = Vec::new();
    programas(&repo(), &mut todos);
    todos.sort();
    assert!(todos.len() > 200, "faltan programas: hay {}", todos.len());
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
    todos.into_iter().zip(suyas).map(|(ruta, suya)| {
        let fuente = std::fs::read_to_string(repo().join(&ruta)).unwrap();
        (ruta, fuente, suya.split_once('\n').map(|x| x.1).unwrap_or("").to_string())
    }).collect()
}

/// La primera línea en la que no dicen lo mismo.
fn distinta(ruta: &str, fuente: &str, suya: &[String], de_rust: &str) -> Option<String> {
    let de_rust: Vec<&str> = de_rust.lines().collect();
    let i = (0..suya.len().max(de_rust.len())).find(|&i| suya.get(i).map(String::as_str) != de_rust.get(i).copied())?;
    let que = if ruta.contains("suelto") { fuente } else { "" };
    Some(format!("{ruta} {que:?}: pacto {:?}, rust {:?}", suya.get(i), de_rust.get(i)))
}

#[test]
fn el_lexico_da_las_mismas_fichas() {
    // Lo que no sale en ningún programa: cada error, y las rarezas de números, letras y textos con `f`.
    let sueltos = ["a ñandú Ωmega _x1 'región 0x_fF 1_000 1.5e-9 2.5e 0..3 7.x 1.0E+3", "\"sin cerrar", "f\"sin {x", "f\"a {\"b\"} {{c}} {f\"{ {1} }\"}\"",
                   "f\"a } b\"", "f\"{\nx}\"", "a && b", "a || b", "!a", "a != b", "€", "x '1", "\"\\q\"", "\"\\ñ\"", "\"\\", "\"ñ\\0\\t\\\\\\\"\" x",
                   "// solo\r\n\t/// doc ñ\n", "", "\"a\\\n\"", "f\"ñ{x}ñ\" y", "a#b", "× ÷", "<<=>>=+%=..->",
                   "170141183460469231731687303715884105727", "170141183460469231731687303715884105728", "00000000000000000000000000000000000000000000000001",
                   "0x7fffffffffffffffffffffffffffffff", "0x80000000000000000000000000000000", "0x", "0x_"].map(String::from);
    let mal: Vec<String> = pasa("fichas", &sueltos).iter().filter_map(|(ruta, fuente, suya)| {
        let suya: Vec<String> = suya.lines().filter(|l| l.split(' ').nth(2) != Some("comentario")).map(por_su_valor).collect();
        distinta(ruta, fuente, &suya, &fichas(fuente))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.join("\n"));
}

/// Una línea de `propio/arbol.pacto` con su número (entre `#`), que sale como está escrito, por su valor.
fn numero_por_su_valor(l: &str) -> String {
    let v: Vec<&str> = l.split('#').collect();
    if v.len() != 3 || l.contains(" error ") {
        return l.into();
    }
    let (signo, t) = v[1].strip_prefix('-').map_or((1, v[1]), |t| (-1, t));
    let n = match t.strip_prefix("0x") {
        Some(h) => (signo * i128::from_str_radix(h, 16).unwrap()).to_string(),
        None if t.contains('.') => t.parse::<f64>().unwrap().to_string(),
        None => (signo * t.parse::<i128>().unwrap()).to_string(),
    };
    format!("{}#{n}#", v[0])
}

/// Programas estropeados: a los cortos del repositorio se les quita, repite, cambia o corta alguna ficha, siempre igual.
fn estropeados(cuantos: usize) -> Vec<String> {
    let mut rutas = Vec::new();
    programas(&repo().join("compilador/oro"), &mut rutas);
    programas(&repo().join("ejemplos"), &mut rutas);
    rutas.sort();
    let trozos: Vec<Vec<String>> = rutas.iter().filter_map(|r| {
        let fuente = std::fs::read_to_string(repo().join(r)).unwrap();
        (fuente.len() < 3000).then(|| en_trozos(&fuente))?
    }).collect();
    let mut semilla = 20261225u64;
    let mut azar = |n: usize| {
        semilla ^= semilla << 13;
        semilla ^= semilla >> 7;
        semilla ^= semilla << 17;
        (semilla % n as u64) as usize
    };
    (0..cuantos).map(|_| {
        let mut t = trozos[azar(trozos.len())].clone();
        for _ in 0..1 + azar(2) {
            let i = azar(t.len());
            match azar(5) {
                0 => drop(t.remove(i)),
                1 => t.insert(i, t[i].clone()),
                2 => t.truncate(i + 1),
                3 => {
                    let j = azar(t.len());
                    t.swap(i, j);
                }
                _ => {
                    let otro = &trozos[azar(trozos.len())];
                    t[i] = otro[azar(otro.len())].clone();
                }
            }
        }
        t.concat()
    }).collect()
}

/// Un programa partido por donde empieza cada ficha, con lo que haya entre ellas; `None` si no se puede leer.
fn en_trozos(fuente: &str) -> Option<Vec<String>> {
    let toks = tokenize(fuente).ok()?.0;
    let mut v = vec![String::new()];
    let (mut linea, mut col, mut k) = (1, 1, 0);
    for c in fuente.chars() {
        while k < toks.len() && (toks[k].pos.linea, toks[k].pos.columna) == (linea, col) {
            v.push(String::new());
            k += 1;
        }
        v.last_mut().unwrap().push(c);
        (linea, col) = if c == '\n' { (linea + 1, 1) } else { (linea, col + 1) };
    }
    v.retain(|t| !t.is_empty());
    Some(v)
}

#[test]
fn el_analizador_da_el_mismo_arbol() {
    // Lo que no sale en ningún programa. Lo que no empieza por `module` va dentro de una función.
    let mut sueltos: Vec<String> = include_str!("arbol/sueltos.txt").lines().filter(|l| !l.is_empty()).map(|l| {
        if l.starts_with("module") { l.replace('⏎', "\n") } else { format!("module m\nfn f() {{ {l} }}\n") }
    }).collect();
    sueltos.extend(estropeados(std::env::var("PACTO_ESTROPEADOS").map_or(2000, |n| n.parse().unwrap())));
    let mal: Vec<String> = pasa("arbol", &sueltos).iter().filter_map(|(ruta, fuente, suya)| {
        let suya: Vec<String> = suya.lines().map(numero_por_su_valor).collect();
        distinta(ruta, fuente, &suya, &arbol::arbol(fuente))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.join("\n"));
}
