//! El compilador de Pacto escrito en Pacto (`propio/`): cada pieza da lo mismo que la de Rust en todos los `.pacto` del
//! repositorio, también en los que están mal a propósito.

mod arbol;
mod pasos;
mod puerta;
#[allow(dead_code)]
#[path = "../src/salida.rs"]
mod salida;
mod tipado;

use pacto_sintaxis::modulos::cargar;
use pacto_sintaxis::lexico::{Tk, tokenize};
use std::collections::BTreeMap;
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
            return format!("{} {} error {} {}{}\n", e.pos.linea, e.pos.columna, e.codigo, e.mensaje, arbol::arreglos(&e));
        }
    };
    let mut s = String::new();
    for t in toks {
        let (clase, texto) = match &t.tk {
            Tk::Int(n) => ("entero", n.to_string()),
            Tk::Float(x, _) => ("decimal", x.to_string()),
            Tk::Str(x) | Tk::Sigue(x) => ("texto", x.clone()),
            Tk::Como(x) => ("como", x.clone()),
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

/// Compila `propio/<cual>.pacto`. Da su carpeta, para lo que escriba la prueba, y el ejecutable. Cada uno se compila una
/// sola vez: si lo hicieran varias pruebas a la vez, una lo lanzaría mientras otra lo escribe.
fn compila(cual: &str) -> (PathBuf, PathBuf) {
    use std::sync::{Arc, Mutex, OnceLock};
    static HECHOS: Mutex<BTreeMap<String, Arc<OnceLock<()>>>> = Mutex::new(BTreeMap::new());
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("propio-{cual}"));
    let bin = d.join("programa");
    let suyo = HECHOS.lock().unwrap().entry(cual.to_string()).or_default().clone();
    suyo.get_or_init(|| {
        std::fs::create_dir_all(&d).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", &format!("propio/{cual}.pacto"), "--deprisa", "-o", bin.to_str().unwrap()])
            .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
        assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
    });
    (d, bin)
}

/// Compila `propio/<cual>.pacto` y lo pasa por todos los programas del repositorio y por los `sueltos`. Da lo que ha
/// escrito de cada uno, con su ruta y su fuente.
fn pasa(cual: &str, sueltos: &[String]) -> Vec<(String, String, String)> {
    let (d, bin) = compila(cual);
    let mut todos = Vec::new();
    programas(&repo(), &mut todos);
    todos.sort();
    assert!(todos.len() > 200, "faltan programas: hay {}", todos.len());
    for (i, t) in sueltos.iter().enumerate() {
        let p = d.join(format!("suelto{i}.pacto"));
        std::fs::write(&p, t).unwrap();
        todos.push(p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string());
    }
    // De mil en mil: las rutas de todos no caben en una orden.
    let sale: String = todos.chunks(1000).map(|v| {
        let o = Command::new(&bin).args(v).current_dir(repo()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }).collect();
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
                   "// solo\r\n\t/// doc ñ\n", "", "\"a\\\n\"", "f\"ñ{x}ñ\" y", "a#b", "× ÷", "<<=>>=+%=..->", "a/=b%=c/%=", "a // ñ", "/// ñ",
                   "170141183460469231731687303715884105727", "170141183460469231731687303715884105728", "00000000000000000000000000000000000000000000000001",
                   "0x7fffffffffffffffffffffffffffffff", "0x80000000000000000000000000000000", "0x", "0x_",
                   r#"b'a'b' ' b'~' b'\'' b'\\' b'\0'b'\n' b'\t' b'\r' b'\"' b'0'..=b'9' b'"' ab 'a b f"{b'}'}{b'"'}{b'{'}""#,
                   "b''", "b'", "b'a", "b'ab'", "b'ñ'", "b'€'", "b'\t'", "b'\u{7f}'", "b'\u{85}'", "b'\u{a0}'", "b'\n'", r"b'\q'", r"b'\ñ'", r"b'\'", r"b'\",
                   "b\"a\"", "_b'a'", "'a'", "'ñ'", "'{'", "'\t'", "'\n'", r"'\n'", r"'\''", r"'\ñ'", r"'\'", "''", "'''", "'", "'hola'",
                   r#"f"{x:5}{y:>{n}.2}{z:0{n}x}{a:.{b}}" x"#, r#"f"{x:{f"{y:{n}}"}}{{:5}}""#, r#"f"{x:""#, r#"f"{x:5""#, r#"f"{x:5"#, r#"f"{x:{""#, r#"f"{x:{n}""#,
                   r#"f"{x:{n}a{m}}""#, r#"f"{(a:b)}{[a:b]}{ {a:b} }{a:b}""#, r#"f"{P { a: 1 }:ñ}""#, r#"f"{:}""#, r#"f"{x:\n}""#, "f\"{x:\n5}\"", r#"f"{x:5//}""#, r#"f"{x:5}//{x}""#,
                   r#"f"{b':':5}{":":5}""#, r#"f"{x::5}{x:5:}""#].map(String::from);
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

/// Los programas cortos del repositorio.
fn cortos() -> Vec<String> {
    let mut rutas = Vec::new();
    programas(&repo().join("compilador/oro"), &mut rutas);
    programas(&repo().join("ejemplos"), &mut rutas);
    rutas.sort();
    rutas.iter().map(|r| std::fs::read_to_string(repo().join(r)).unwrap()).filter(|t| t.len() < 3000).collect()
}

/// Números al azar menores que el que se pide, siempre los mismos.
fn al_azar() -> impl FnMut(usize) -> usize {
    let mut semilla = 20261225u64;
    move |n| {
        semilla ^= semilla << 13;
        semilla ^= semilla >> 7;
        semilla ^= semilla << 17;
        (semilla % n as u64) as usize
    }
}

/// Programas estropeados: a los que se den se les quita, repite, cambia o corta alguna ficha, siempre igual.
fn estropeados(buenos: &[String], cuantos: usize) -> Vec<String> {
    let trozos: Vec<Vec<String>> = buenos.iter().filter_map(|t| en_trozos(t)).collect();
    let mut azar = al_azar();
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

/// Lo que no sale en ningún programa, y programas estropeados. Lo que no empieza por `module` va dentro de una función.
fn raros() -> Vec<String> {
    let mut v: Vec<String> = include_str!("arbol/sueltos.txt").lines().filter(|l| !l.is_empty()).map(|l| {
        if l.starts_with("module") { l.replace('⏎', "\n") } else { format!("module m\nfn f() {{ {l} }}\n") }
    }).collect();
    v.extend(estropeados(&cortos(), cuantos_estropeados()));
    v
}

fn cuantos_estropeados() -> usize {
    std::env::var("PACTO_ESTROPEADOS").map_or(2000, |n| n.parse().unwrap())
}

#[test]
fn el_analizador_da_el_mismo_arbol() {
    let mut sueltos = raros();
    sueltos.extend(arbol::costumbres().into_iter().map(|c| c.0));
    let mal: Vec<String> = pasa("arbol", &sueltos).iter().filter_map(|(ruta, fuente, suya)| {
        let suya: Vec<String> = suya.lines().map(numero_por_su_valor).collect();
        distinta(ruta, fuente, &suya, &arbol::arbol(fuente))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.join("\n"));
}

/// Una ficha como está escrita y lo que hay detrás hasta la siguiente: espacios y comentarios.
struct Escrita {
    ficha: String,
    hueco: String,
    /// Dentro de un `f"…"` no se puede saltar de línea ni poner comentarios.
    en_f: bool,
}

/// Las fichas de un programa que se puede leer, y lo que haya delante de la primera.
fn escritas(fuente: &str) -> Option<(String, Vec<Escrita>)> {
    let toks = tokenize(fuente).ok()?.0;
    let empieza: Vec<usize> = {
        let (mut linea, mut col, mut k, mut v) = (1, 1, 0, Vec::new());
        for (i, c) in fuente.char_indices().chain([(fuente.len(), ' ')]) {
            while k < toks.len() && (toks[k].pos.linea, toks[k].pos.columna) == (linea, col) {
                v.push(i);
                k += 1;
            }
            (linea, col) = if c == '\n' { (linea + 1, 1) } else { (linea, col + 1) };
        }
        v
    };
    let (mut v, mut efes) = (Vec::new(), 0);
    for k in 0..toks.len() - 1 {
        // Un comentario detrás de la última ficha también es suyo.
        let t = &fuente[empieza[k]..if k + 2 < toks.len() { empieza[k + 1] } else { fuente.len() }];
        let largo = match &toks[k].tk {
            Tk::P("f\"") => { efes += 1; t.len() }
            Tk::P("\"") => { efes -= 1; 1 }
            // El trozo de texto de un f"…", con su llave si detrás va una expresión.
            Tk::Str(_) | Tk::Sigue(_) if efes > 0 && !t.starts_with('"') => {
                if matches!(toks[k + 1].tk, Tk::P("\"")) { t.len() } else { t.trim_end().len() }
            }
            Tk::Str(_) | Tk::Sigue(_) => {
                let b = t.as_bytes();
                let mut i = 1;
                while b[i] != b'"' { i += if b[i] == b'\\' { 2 } else { 1 }; }
                i + 1
            }
            _ => t.find(char::is_whitespace).unwrap_or(t.len()).min(t.find("//").unwrap_or(t.len())),
        };
        v.push(Escrita { ficha: t[..largo].into(), hueco: t[largo..].into(), en_f: efes > 0 });
    }
    Some((fuente[..empieza[0]].into(), v))
}

/// Lo que el formato no puede cambiar: las fichas como están escritas, sin la coma de detrás de lo último, y los comentarios.
fn lo_escrito(fuente: &str) -> (Vec<String>, Vec<String>) {
    let (delante, v) = escritas(fuente).unwrap();
    let comentarios = std::iter::once(&delante).chain(v.iter().filter(|e| !e.en_f).map(|e| &e.hueco)).flat_map(|h| h.lines())
        .map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    // En un f"…", el `)` va con la llave que cierra la expresión.
    let sobra = |k: usize| v[k].ficha == "," && v.get(k + 1).is_some_and(|e| e.ficha.starts_with([')', ']', '}']));
    let fichas = (0..v.len()).filter(|&k| !sobra(k)).map(|k| {
        // En un f"…", lo que hay detrás de una expresión acaba en su llave; los espacios se pueden mover.
        if v[k].en_f { v[k].ficha.clone() + v[k].hueco.trim() } else { v[k].ficha.clone() }
    }).collect();
    (fichas, comentarios)
}

/// Un programa con cada hueco entre fichas cambiado por lo que diga `hueco`, que recibe el que había.
fn con_huecos(fuente: &str, mut hueco: impl FnMut(&str) -> String) -> Option<String> {
    let (delante, v) = escritas(fuente)?;
    Some(v.iter().fold(delante, |s, e| s + &e.ficha + &if e.en_f { e.hueco.clone() } else { hueco(&e.hueco) }))
}

/// Lo que da `propio/formas.pacto` de unos programas sueltos.
fn formas(sueltos: &[String]) -> Vec<String> {
    let v = pasa("formas", sueltos);
    v.into_iter().map(|(_, _, suya)| suya.trim_end().to_string() + "\n").collect()
}

#[test]
fn el_formato_solo_mueve_los_espacios() {
    let mut azar = al_azar();
    let mut todos = Vec::new();
    programas(&repo(), &mut todos);
    let mut entran: Vec<String> = todos.iter().map(|r| std::fs::read_to_string(repo().join(r)).unwrap()).collect();
    // Uno que pasa por todas las reglas, con lo que tiene que salir.
    entran.push(include_str!("formato/antes.txt").into());
    entran.extend(raros());
    // Con comentarios en cualquier sitio, en su línea o detrás de algo.
    let cortos = cortos();
    for k in 0..cuantos_estropeados() {
        let t = &cortos[azar(cortos.len())];
        let Some((_, v)) = escritas(t) else { continue };
        let donde = [azar(v.len()), azar(v.len()), azar(v.len())];
        let mut i = 0;
        entran.extend(con_huecos(t, |h| {
            i += 1;
            if !donde.contains(&(i - 1)) { return h.into(); }
            format!("{h}{}// c{k}.{i}{}", if azar(2) == 0 { " " } else { "\n" }, if azar(4) == 0 { "\n\n" } else { "\n" })
        }));
    }
    // El mismo programa en una línea y con cada ficha en la suya: tiene que salir igual.
    let parejas = entran.len();
    for t in cortos.iter().filter(|t| pacto_sintaxis::analizar(t).is_ok()) {
        if escritas(t).is_none_or(|(d, v)| d.contains("//") || v.iter().any(|e| !e.en_f && e.hueco.contains("//"))) { continue; }
        entran.push(con_huecos(t, |_| " ".into()).unwrap());
        entran.push(con_huecos(t, |_| "\n".into()).unwrap());
    }
    assert!(entran.len() > parejas + 100, "faltan parejas");

    let salen = formas(&entran).split_off(todos.len());
    assert_eq!(salen[todos.len()], include_str!("formato/despues.txt"));
    let mut mal = Vec::new();
    let mut bien = Vec::new();
    for (entra, sale) in entran.iter().zip(&salen) {
        if pacto_sintaxis::analizar(entra).is_err() {
            if sale.trim_end() != arbol::arbol(entra).trim_end() { mal.push(format!("otro error: {sale}{entra}")); }
        } else if pacto_sintaxis::analizar(sale).is_err() || lo_escrito(entra) != lo_escrito(sale) {
            mal.push(format!("cambia algo: {entra}\n=>\n{sale}"));
        } else {
            bien.push(sale.clone());
        }
    }
    for k in (parejas..entran.len()).step_by(2) {
        if salen[k] != salen[k + 1] { mal.push(format!("dos formas:\n{}\n=>\n{}", salen[k], salen[k + 1])); }
    }
    assert!(bien.len() > todos.len(), "casi ninguno se puede leer");
    for (antes, luego) in bien.iter().zip(&formas(&bien)[todos.len()..]) {
        if antes != luego { mal.push(format!("la segunda vez cambia:\n{antes}\n=>\n{luego}")); }
    }
    mal.sort_by_key(String::len);
    assert!(mal.is_empty(), "{} mal:\n{}", mal.len(), mal.iter().take(4).map(String::as_str).collect::<Vec<_>>().join("\n----\n"));
}

#[test]
fn pacto_fmt() {
    let (d, bin) = compila("fmt");
    let d = d.join("programas");
    let _ = std::fs::remove_dir_all(&d);
    let pon = |ruta: &str, t: &str| {
        std::fs::create_dir_all(d.join(ruta).parent().unwrap()).unwrap();
        std::fs::write(d.join(ruta), t).unwrap();
    };
    let lee = |ruta: &str| std::fs::read_to_string(d.join(ruta)).unwrap();
    let (feo, bonito) = ("module a\nfn f()->U8{1}", "module a\n\nfn f() -> U8 { 1 }\n");
    for r in ["a.pacto", "dentro/b.pacto", "dentro/mas/c.pacto", "target/d.pacto", ".oculta/e.pacto", "otra/fuera.pacto"] {
        pon(r, feo);
    }
    pon("dentro/bonito.pacto", bonito);
    pon("dentro/nota.txt", feo);
    // Lo que se escribe, lo que dice si falla y cómo acaba.
    let fmt = |ops: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("fmt").args(ops).env("PACTO_FMT", &bin).current_dir(&d).output().unwrap();
        (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap(), o.status.code())
    };
    let de = |a: &str, b: &str, c: i32| (a.to_string(), b.to_string(), Some(c));

    // Ni --check ni --ver escriben.
    assert_eq!(fmt(&["--check", "a.pacto", "dentro"]),
               de("a.pacto\ndentro/b.pacto\ndentro/mas/c.pacto\n", "3 de 4 no tienen su formato: pacto fmt se lo pone\n", 1));
    assert_eq!(fmt(&["--ver", "a.pacto"]), de(bonito, "", 0));
    assert_eq!(lee("a.pacto"), feo);
    // Escribe lo que cambia, y la segunda vez no hay nada que cambiar.
    assert_eq!(fmt(&["a.pacto", "dentro"]), de("a.pacto\ndentro/b.pacto\ndentro/mas/c.pacto\n", "", 0));
    assert_eq!((lee("a.pacto").as_str(), lee("dentro/mas/c.pacto").as_str(), lee("dentro/nota.txt").as_str()), (bonito, bonito, feo));
    assert_eq!(fmt(&["a.pacto", "dentro"]), de("", "", 0));
    assert_eq!(fmt(&["--check", "a.pacto", "dentro"]), de("", "", 0));
    // De toda la carpeta, ni `target` ni lo oculto.
    assert_eq!(fmt(&["."]), de("otra/fuera.pacto\n", "", 0));
    assert_eq!((lee("target/d.pacto").as_str(), lee(".oculta/e.pacto").as_str()), (feo, feo));
    // Uno que no se puede leer no se toca, y los demás sí.
    pon("a.pacto", feo);
    pon("mal.pacto", "module m\nfn f( { }");
    assert_eq!(fmt(&["mal.pacto", "a.pacto"]),
               de("mal.pacto:2:7: error[E0001] se esperaba 'un parámetro' y hay '{'\na.pacto\n", "no se ha podido con 1\n", 1));
    assert_eq!((lee("mal.pacto").as_str(), lee("a.pacto").as_str()), ("module m\nfn f( { }", bonito));
    // De su carpeta no se sale.
    pon("otra/fuera.pacto", feo);
    for r in ["../otra/fuera.pacto", d.join("otra/fuera.pacto").to_str().unwrap()] {
        let (sale, _, codigo) = fmt(&["--root", "dentro", r]);
        assert!(codigo == Some(1) && sale.starts_with("no puedo leer"), "{sale}");
    }
    assert_eq!(lee("otra/fuera.pacto"), feo);
    assert_eq!(fmt(&["--root", "otra", "fuera.pacto"]), de("fuera.pacto\n", "", 0));
    // Lo que se pide mal.
    assert!(fmt(&[]).1.starts_with("Uso: pacto fmt"));
    assert!(fmt(&["--chek", "a.pacto"]).1.starts_with("no conozco la opción --chek"));
    assert_eq!(fmt(&["no_esta"]).2, Some(1));
    assert_eq!(fmt(&["target"]).0, "target/d.pacto\n");
}

/// `pacto mejora`: cambia los bucles a mano y arregla los avisos que se arreglan solos, y nada más; el programa hace lo mismo, y la segunda vez no hay nada que cambiar.
#[test]
fn pacto_mejora() {
    let (d, bin) = compila("orden");
    let d = d.join("mejora");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("dentro/target")).unwrap();
    let suyo = |cual: &str| std::fs::read_to_string(repo().join("compilador/pacto/tests/mejora").join(cual)).unwrap();
    let pon = |ruta: &str, t: &str| std::fs::write(d.join(ruta), t).unwrap();
    let lee = |ruta: &str| std::fs::read_to_string(d.join(ruta)).unwrap();
    let pacto = |ops: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(ops).env("PACTO_ORDEN", &bin).current_dir(&d).output().unwrap();
        (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap(), o.status.code())
    };
    let de = |a: &str, b: &str, c: i32| (a.to_string(), b.to_string(), Some(c));
    let (antes, despues, dice) = (suyo("antes.pacto"), suyo("despues.pacto"), suyo("dice.txt"));
    pon("antes.pacto", &antes);
    // Llega hasta el final: si se para, lo de detrás no se compara.
    let (hace, dice_al_correr, como) = pacto(&["run", "antes.pacto"]);
    assert!(hace.lines().count() > 4 && como == Some(0), "{hace}\n{dice_al_correr}");
    assert_eq!(pacto(&["mejora", "--ver", "antes.pacto"]), de(&dice, "", 0));
    assert_eq!(lee("antes.pacto"), antes);
    assert_eq!(pacto(&["mejora", "antes.pacto"]), de(&dice, "", 0));
    assert_eq!(lee("antes.pacto"), despues);
    assert_eq!(pacto(&["run", "antes.pacto"]).0, hace);
    assert_eq!(pacto(&["mejora", "antes.pacto"]), de("", "nada que mejorar\n", 0));
    // Sin su formato, lo demás se queda como está. De una carpeta, los que no están en `target`; y uno con errores no se toca.
    let feo = |x: &str| format!("module a\nfn f(l:ref List[U64])->Bool{{ {x} }}\nfn main(){{}}");
    let bucle = feo("for x in l{ if x>3{ return true; } } false");
    let roto = feo("for x in l{ if y>3{ return true; } } false");
    for (r, t) in [("dentro/a.pacto", &bucle), ("dentro/target/b.pacto", &bucle), ("dentro/mal.pacto", &roto)] { pon(r, t); }
    assert_eq!(pacto(&["mejora", "dentro"]),
               de("dentro/a.pacto:2: any(x>3 for x in l)\n", "dentro/mal.pacto tiene errores: míralos con pacto check dentro/mal.pacto\n", 1));
    assert_eq!((lee("dentro/a.pacto"), lee("dentro/target/b.pacto"), lee("dentro/mal.pacto")), (feo("any(x>3 for x in l)"), bucle, roto));
    // La barra que pone la terminal al completar el nombre: los módulos se encuentran igual.
    pon("dentro/suya.pacto", "module dentro.suya level 1\n\npub fn tres() -> U64 { 3 }\n");
    pon("dentro/mal.pacto", "module dentro.mal level 1\n\nuse dentro.suya\n\nfn main() { let _n = suya.tres(); }\n");
    assert_eq!(pacto(&["mejora", "dentro/"]), de("", "nada que mejorar\n", 0));
    // Lo que se pide mal.
    assert_eq!(pacto(&["mejora"]), de("", "Uso: pacto mejora [--ver] RUTA ...\n", 2));
    assert_eq!(pacto(&["mejora", "--no"]).2, Some(2));
    assert_eq!(pacto(&["mejora", "no_esta"]).2, Some(2));
}

/// `pacto arregla`: arregla lo que solo se arregla de una manera; lo demás se queda como está, y se dice cuánto es.
#[test]
fn pacto_arregla() {
    let (d, bin) = compila("orden");
    let d = d.join("arregla");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("dos")).unwrap();
    let suyo = |cual: &str| std::fs::read_to_string(repo().join("compilador/pacto/tests/arregla").join(cual)).unwrap();
    let pon = |ruta: &str, t: &str| std::fs::write(d.join(ruta), t).unwrap();
    let lee = |ruta: &str| std::fs::read_to_string(d.join(ruta)).unwrap();
    let pacto = |ops: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(ops).env("PACTO_ORDEN", &bin).current_dir(&d).output().unwrap();
        (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap(), o.status.code())
    };
    let de = |a: &str, b: &str, c: i32| (a.to_string(), b.to_string(), Some(c));
    let (antes, despues, dice) = (suyo("antes.pacto"), suyo("despues.pacto"), suyo("dice.txt"));
    pon("antes.pacto", &antes);
    assert_eq!(pacto(&["check", "antes.pacto"]).2, Some(1));
    assert_eq!(pacto(&["arregla", "--ver", "antes.pacto"]), de(&dice, "", 0));
    assert_eq!(lee("antes.pacto"), antes);
    assert_eq!(pacto(&["arregla", "antes.pacto"]), de(&dice, "", 0));
    assert_eq!(lee("antes.pacto"), despues);
    assert_eq!(pacto(&["run", "antes.pacto"]).2, Some(0));
    assert_eq!(pacto(&["arregla", "antes.pacto"]), de("", "nada que arreglar\n", 0));
    // El efecto que le falta a un módulo lo nota después quien lo usa, que va antes. Lo que no se sabe arreglar se queda.
    pon("dos/a.pacto", "module dos.a level 1\n\nuse dos.b\n\nfn main(k: Key[Console]) effects { console.print } {\n    k.print(b.nombra(3));\n    k.print(nada);\n}\n");
    pon("dos/b.pacto", "module dos.b level 1\n\n/// Con su número.\npub fn nombra(n: U64) -> Text { f\"n{n}\" }\n");
    assert_eq!(pacto(&["arregla", "dos"]), de("dos/b.pacto:4: añade 'alloc' a effects de 'nombra'\ndos/a.pacto:6: añade 'alloc' a effects de 'main'\n",
               "dos/a.pacto: 1 error(es) sin arreglar: míralos con pacto check dos/a.pacto\n", 1));
    assert!(lee("dos/a.pacto").contains("effects { alloc, console.print } {\n    k.print(b.nombra(3));\n    k.print(nada);"));
    // Un efecto de fuera lo decide una persona; y de dos enumeraciones con ese caso, también. Sin su formato, lo demás no se toca.
    for (t, quedan) in [("module a\nfn f(k:ref Key[Console]){ k.print(3); }\nfn main(){}", 1),
                        ("module a\nenum A { Uno, Dos }\nenum B { Uno, Tres }\nfn f(_b:B){}\nfn main(){ f(Uno); }", 1),
                        // Cambiar lo que se recibe, o lo de la lista, tiene dos maneras; y de poner un `mut` no puede salir otro error.
                        ("module a\nfn f(l:List[U8]) effects{alloc}{ l.push(1); for x in l { x+=1; } }\nfn main(){}", 2),
                        ("module a\nfn f(l:List[List[U8]]) effects{alloc}{ for x in l { x.push(1); } }\nfn main(){}", 1),
                        ("module a\nfn main( {}", 1)] {
        pon("dos/b.pacto", t);
        assert_eq!(pacto(&["arregla", "dos/b.pacto"]), de("", &format!("dos/b.pacto: {quedan} error(es) sin arreglar: míralos con pacto check dos/b.pacto\n"), 1));
        assert_eq!(lee("dos/b.pacto"), t);
    }
    pon("dos/b.pacto", "module a\nenum B { Uno, Tres }\nfn f(_b:ref B){}\nfn main(){ let b=B.Uno;f(b); f(mut b); f(Tres); }");
    assert_eq!(pacto(&["arregla", "dos/b.pacto"]).2, Some(0));
    assert_eq!(lee("dos/b.pacto"), "module a\nenum B { Uno, Tres }\nfn f(_b:ref B){}\nfn main(){ let b=B.Uno;f(ref b); f(ref b); f(ref B.Tres); }");
    // Lo que se pide mal.
    assert_eq!(pacto(&["arregla"]), de("", "Uso: pacto arregla [--ver] RUTA ...\n", 2));
    assert_eq!(pacto(&["arregla", "--no"]).2, Some(2));
    assert_eq!(pacto(&["arregla", "no_esta"]).2, Some(2));
}

/// `pacto prueba`: da con lo que falla, y con la entrada más corta; dice lo que no puede probar; y en el nivel 2 eso también es
/// un fallo.
#[test]
fn pacto_prueba() {
    let (_, bin) = compila("orden");
    let prueba = |ops: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("prueba").args(ops).env("PACTO_ORDEN", &bin).current_dir(repo()).output().unwrap();
        (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap(), o.status.code())
    };
    for p in ["fallan", "bien"] {
        let ruta = format!("compilador/oro/prueba/{p}.pacto");
        let (sale, mal, codigo) = prueba(&[&ruta]);
        assert_eq!((sale, mal, codigo), (std::fs::read_to_string(repo().join(ruta.replace(".pacto", ".esperado"))).unwrap(), String::new(), Some(1)), "{p}");
    }
    // Lo que se puede romper sin que lo note nadie. Todo se queda como estaba: si no, la siguiente rotura saldría distinta.
    let r = "compilador/oro/prueba/rompe.pacto";
    assert_eq!(prueba(&[r, "--rompe", r]), (std::fs::read_to_string(repo().join("compilador/oro/prueba/rompe.esperado")).unwrap(), String::new(), Some(0)));
    let f = "compilador/oro/prueba/fallan.pacto";
    let (sale, mal, codigo) = prueba(&[f, "--rompe", f]);
    assert!(sale.ends_with(&format!("no rompo {f}: antes tiene que cumplirse todo\n")) && mal.is_empty() && codigo == Some(1), "{sale}{mal}");
    assert_eq!(prueba(&[r, "--rompe", "otro.pacto"]), (String::new(), format!("este programa no lleva otro.pacto; lleva: {r}\n"), Some(2)));
    assert_eq!(prueba(&[r, "--rompe"]).1, "--rompe pide un fichero\n");
    // Las bibliotecas, con otra semilla: lo que prometen no depende de ella.
    for (p, cuantas) in [("bibliotecas", 37), ("http", 32)] {
        let (sale, mal, codigo) = prueba(&[&format!("compilador/oro/prueba/{p}.pacto"), "--casos", "2000", "--semilla", "7"]);
        assert!(codigo == Some(0) && mal.is_empty() && sale.lines().count() == cuantas && sale.lines().all(|l| l.contains(": bien, ")), "{sale}{mal}");
    }

    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prueba");
    std::fs::create_dir_all(&d).unwrap();
    let con = |fuente: &str, ops: &[&str]| {
        let ruta = d.join("m.pacto");
        std::fs::write(&ruta, fuente).unwrap();
        let mut todas = vec![ruta.to_str().unwrap()];
        todas.extend(ops);
        prueba(&todas)
    };
    // Lo que no se puede probar solo cuenta en el nivel 2.
    let f = "fn f(c: ref Key[Console]) -> U64 ensures result == 1 { 1 }\nfn g(x: Bool, y: ()) -> Bool ensures result == x { x }\n";
    for (nivel, codigo) in [(1, 0), (2, 1)] {
        assert_eq!(con(&format!("module m level {nivel}\n{f}"), &["--casos", "20"]),
                   ("f: sin probar, pide una llave\ng: bien, los 2 casos que hay\n".into(), String::new(), Some(codigo)));
    }
    // Si hay pocas entradas distintas, pasan todas: la que falla sale siempre, aunque solo haya una.
    let pocas = "module m
type Dado = U8 where value >= 1 and value <= 6
enum Que { Nada, Uno(x: Bool), Dos(d: Option[Bool]) }
fn dado(d: Dado) -> U8 ensures result < 6 { d }
fn que(q: Que, b: Bool) -> Bool ensures result { true }
fn ninguna() -> U8 ensures result == 1 { 1 }
fn dos(a: I8, b: Bool) -> Bool ensures result { a != -77 or b }
";
    let (sale, mal, codigo) = con(pocas, &[]);
    assert!(mal.is_empty() && codigo == Some(1), "{mal}");
    for l in ["dado: FALLA con\n  d = 6\n", "que: bien, los 12 casos que hay\n", "ninguna: bien, el único caso que hay\n", "dos: FALLA con\n  a = -77\n  b = false\n"] {
        assert!(sale.contains(l), "{l}{sale}");
    }
    // Da igual entre cuántos núcleos se repartan.
    let o = |hilos: &str| Command::new(env!("CARGO_BIN_EXE_pacto")).args(["prueba", r, "--rompe", r, "--casos", "500"])
        .env("PACTO_ORDEN", &bin).env("PACTO_HILOS", hilos).current_dir(repo()).output().unwrap().stdout;
    assert_eq!(o("1"), o("7"));
    // En el nivel 0 los contratos no se miran al ejecutar, pero aquí sí.
    let (sale, _, codigo) = con("module m level 0\nfn g(a: U64) -> U64 ensures result == a { a / 2 }\n", &[]);
    assert!(codigo == Some(1) && sale.starts_with("g: FALLA con\n  a = 1\nfallo en ejecución[R0002]"), "{sale}");
    assert!(con("module m\nfn g() {}\n", &[]).0.ends_with("ninguna función promete nada con 'ensures'\n"));
    let (_, mal, codigo) = con("module m\nfn g() { let x: U8 = \"\"; }\n", &[]);
    assert!(codigo == Some(1) && mal.starts_with("error[E0707]"), "{mal}");
    // Lo que se pide mal.
    assert!(prueba(&[]).1.starts_with("Uso: pacto prueba"));
    assert_eq!(prueba(&["--casos", "x"]).1, "--casos pide un número\n");
    assert_eq!(prueba(&["--otra", "a.pacto"]), (String::new(), "opción desconocida '--otra'\n".into(), Some(2)));
    assert_eq!(prueba(&["no_esta.pacto"]), (String::new(), "no puedo leer no_esta.pacto\n".into(), Some(1)));
    assert_eq!(prueba(&["ejemplos/gastos_sqlite.pacto"]).2, Some(2));
}

/// Los errores y los avisos de un programa, que empieza en `ruta`, como los escribe `propio/errores.pacto`.
fn errores(ruta: &str, fuente: &str) -> String {
    let leer = |r: &str| std::fs::read_to_string(repo().join(r)).map_err(|e| e.to_string());
    let c = cargar(ruta, fuente.to_string(), &leer);
    let (errores, avisos) = match &c.prog {
        Some(p) => pacto_comprobar::comprobar(p, ""),
        None => (c.errores, vec![]),
    };
    errores.iter().chain(&avisos).map(|e| {
        format!("{}:{}:{} {} [{}] {}{}\n", e.pos.fichero, e.pos.linea, e.pos.columna, e.codigo, e.funcion.as_deref().unwrap_or(""), e.mensaje, arbol::arreglos(e))
    }).collect()
}

/// Los programas de `arbol/modulos.txt`, y otros en los que se estropea un módulo de los que usan. Deja los módulos donde
/// los busca `propio/errores.pacto`.
fn con_modulos() -> (Vec<String>, Vec<String>) {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("propio-errores");
    let escribe = |ruta: &str, fuente: &str| {
        let p = d.join(ruta);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, fuente).unwrap();
    };
    let mut hechos = Vec::new();
    let mut modulos = Vec::new();
    for l in include_str!("arbol/modulos.txt").lines() {
        let l = format!("{}\n", l.replace('⏎', "\n"));
        match l.split_once(".pacto: ") {
            Some((ruta, fuente)) if l.starts_with("mods/") => {
                escribe(&format!("{ruta}.pacto"), fuente);
                modulos.push((ruta.replace('/', "."), fuente.to_string()));
            }
            _ => hechos.push(l),
        }
    }
    let parejas: Vec<(&String, &(String, String))> = hechos.iter()
        .flat_map(|h| modulos.iter().filter(|m| h.contains(&format!("use {}\n", m.0))).map(move |m| (h, m))).collect();
    let mut rotos = Vec::new();
    for (h, (nombre, fuente)) in &parejas {
        for malo in estropeados(std::slice::from_ref(fuente), cuantos_estropeados() / parejas.len()) {
            let suyo = format!("mods.roto{}", rotos.len());
            let ultimo = nombre.rsplit('.').next().unwrap();
            let alias = suyo.rsplit('.').next().unwrap();
            escribe(&format!("{}.pacto", suyo.replace('.', "/")), &malo.replacen(nombre.as_str(), &suyo, 1));
            rotos.push(h.replace(nombre.as_str(), &suyo).replace(&format!(" {ultimo}."), &format!(" {alias}.")));
        }
    }
    (hechos, rotos)
}

#[test]
fn el_comprobador_ve_los_mismos_errores() {
    let mut sueltos: Vec<String> = include_str!("arbol/declaraciones.txt").lines().chain(include_str!("arbol/firmas.txt").lines())
        .chain(include_str!("arbol/expresiones.txt").lines()).chain(include_str!("arbol/propiedad.txt").lines()).chain(include_str!("arbol/casos.txt").lines()).chain(include_str!("arbol/orden.txt").lines()).map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    sueltos.extend(arbol::costumbres().into_iter().map(|c| c.0));
    let (hechos, rotos) = con_modulos();
    sueltos.extend(hechos);
    let hechos = sueltos.len();
    sueltos.extend(rotos);
    sueltos.extend(estropeados(&sueltos[..hechos], cuantos_estropeados()));
    sueltos.extend(estropeados(&cortos(), cuantos_estropeados()));
    sueltos.extend(raros());
    let salen = pasa("errores", &sueltos);
    let todos = salen.len() - sueltos.len();
    let mal: Vec<String> = salen.iter().filter_map(|(ruta, fuente, suya)| {
        distinta(ruta, fuente, &suya.lines().map(String::from).collect::<Vec<_>>(), &errores(ruta, fuente))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    // Que cada programa hecho a mano diga algo, menos los que están bien a propósito.
    let mudos = salen[todos..todos + hechos].iter().filter(|(_, _, suya)| suya.trim().is_empty()).count();
    assert!(mudos <= 1, "{mudos} no dicen nada");
}

/// A quien escribe como en otro lenguaje se le dice cómo es en Pacto.
#[test]
fn los_errores_dicen_como_es_en_pacto() {
    let mal: Vec<String> = arbol::costumbres().iter().filter_map(|(fuente, dice)| {
        let errores = match pacto_sintaxis::analizar(fuente) {
            Ok(p) => pacto_comprobar::comprobar(&p, "").0,
            Err(e) => vec![e],
        };
        let sale = errores.iter().map(|e| {
            e.arreglos.iter().fold(format!("{} {}", e.codigo, e.mensaje), |da, a| format!("{da} ▸ {}", a.descripcion))
        }).collect::<Vec<_>>().join(" ⏐ ");
        (sale != *dice).then(|| format!("{fuente}  tenía que decir: {dice}\n  y dice:           {sale}"))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.join("\n"));
}

/// Lo que tiene que escribir `propio/tipado.pacto` de un programa: su árbol con tipos o, si no se pueden saber, el error.
/// Nada, si el comprobador no lo da por bueno.
fn tipado_de(ruta: &str, fuente: &str) -> String {
    let leer = |r: &str| std::fs::read_to_string(repo().join(r)).map_err(|e| e.to_string());
    let Some(p) = cargar(ruta, fuente.to_string(), &leer).prog else { return String::new() };
    if !pacto_comprobar::comprobar(&p, "").0.is_empty() {
        return String::new();
    }
    match pacto_comprobar::tipado::tipar(&p) {
        Ok(t) => tipado::programa(&t),
        Err(errores) => errores.iter().map(|e| {
            format!("{}:{}:{} {} {}{}\n", e.pos.fichero, e.pos.linea, e.pos.columna, e.codigo, e.mensaje, arbol::arreglos(e))
        }).collect(),
    }
}

/// Las líneas de los registros y las enumeraciones, por orden alfabético: cada uno apunta las copias en el suyo.
fn tipos_en_orden(mut v: Vec<String>) -> Vec<String> {
    let hasta = v.iter().take_while(|l| l.starts_with("0 registro ") || l.starts_with("0 enum ")).count();
    v[..hasta].sort();
    v
}

#[test]
fn el_tipador_da_los_mismos_tipos() {
    let mut sueltos: Vec<String> = include_str!("arbol/tipos.txt").lines().map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    let hechos = sueltos.len();
    sueltos.extend(estropeados(&sueltos, cuantos_estropeados()));
    sueltos.extend(estropeados(&cortos(), cuantos_estropeados()));
    let salen = pasa("tipado", &sueltos);
    let todos = salen.len() - sueltos.len();
    let mal: Vec<String> = salen.iter().filter_map(|(ruta, fuente, suya)| {
        distinta(ruta, fuente, &tipos_en_orden(suya.lines().map(numero_por_su_valor).collect()), &tipos_en_orden(tipado_de(ruta, fuente).lines().map(String::from).collect()).join("\n"))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    // Todo lo que está hecho a mano pasa el comprobador.
    let mudos: Vec<&String> = salen[todos..todos + hechos].iter().filter(|(_, _, suya)| suya.trim().is_empty()).map(|x| &x.1).collect();
    println!("{} dicen algo", salen.iter().filter(|x| !x.2.trim().is_empty()).count());
    assert!(mudos.is_empty(), "no pasan el comprobador:\n{mudos:?}");
}

/// Lo que tiene que escribir `propio/pasos.pacto` de un programa. Nada, si no se puede compilar.
fn pasos_de(ruta: &str, fuente: &str) -> String {
    let leer = |r: &str| std::fs::read_to_string(repo().join(r)).map_err(|e| e.to_string());
    let Some(p) = cargar(ruta, fuente.to_string(), &leer).prog else { return String::new() };
    if !pacto_comprobar::comprobar(&p, "").0.is_empty() {
        return String::new();
    }
    pacto_comprobar::tipado::tipar(&p).map(|t| {
        let mut m = pacto_mir::bajar(&t);
        pasos::programa(&m) + &pasos::quedan(&mut m)
    }).unwrap_or_default()
}

/// Una línea de `propio/pasos.pacto` con los números con decimales, que salen como están escritos, por su valor.
fn decimales_por_su_valor(l: &str) -> String {
    if !l.contains("decimal:") {
        return l.into();
    }
    l.split(' ').map(|x| {
        let v: Vec<&str> = x.split(':').collect();
        match v[..] {
            ["decimal", n, "F32"] => format!("decimal:{}:F32", n.parse::<f32>().unwrap()),
            ["decimal", n, "F64"] => format!("decimal:{}:F64", n.parse::<f64>().unwrap()),
            _ => x.into(),
        }
    }).collect::<Vec<_>>().join(" ")
}

#[test]
fn la_bajada_da_los_mismos_pasos() {
    let mut sueltos: Vec<String> = include_str!("arbol/tipos.txt").lines().chain(include_str!("arbol/pasos.txt").lines()).chain(include_str!("arbol/demuestra.txt").lines())
        .chain(include_str!("arbol/para.txt").lines())
        .map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    sueltos.extend(estropeados(&sueltos, cuantos_estropeados()));
    sueltos.extend(estropeados(&cortos(), cuantos_estropeados()));
    let salen = pasa("pasos", &sueltos);
    let mal: Vec<String> = salen.iter().filter_map(|(ruta, fuente, suya)| {
        distinta(ruta, fuente, &suya.lines().map(decimales_por_su_valor).collect::<Vec<_>>(), &pasos_de(ruta, fuente))
    }).collect();
    println!("{} dicen algo", salen.iter().filter(|x| !x.2.trim().is_empty()).count());
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// Un programa como lo escribe `pacto build --emit-llvm`; nada, si no se puede compilar.
fn llvm_de(ruta: &str, fuente: &str) -> String {
    let leer = |r: &str| std::fs::read_to_string(repo().join(r)).map_err(|e| e.to_string());
    let c = cargar(ruta, fuente.to_string(), &leer);
    let Some(p) = c.prog else { return String::new() };
    if !pacto_comprobar::comprobar(&p, "").0.is_empty() {
        return String::new();
    }
    let otros: Vec<(String, String)> = c.ficheros[1..].iter().map(|x| (x.ruta.clone(), x.fuente.clone())).collect();
    pacto_comprobar::tipado::tipar(&p).map(|t| {
        let mut m = pacto_mir::bajar(&t);
        pacto_mir::demostrar(&mut m);
        pacto_mir::aprovechar(&mut m);
        pacto_llvm::generar(&m, fuente, ruta, &otros, pacto_llvm::Destino::X86_64)
    }).unwrap_or_default()
}

/// Un programa con números con decimales al azar, de todos los tamaños, y los que quedan justo entre dos.
fn con_decimales() -> String {
    let mut azar = al_azar();
    let mut s = String::from("module m\n");
    for (t, enteros, pasos, menor, mayor) in [("F64", 17, 53, -340, 306), ("F32", 9, 24, -60, 45)] {
        for i in 0..1500 {
            let cifras: String = (0..1 + azar(enteros + 3)).map(|_| (b'0' + azar(10) as u8) as char).collect();
            let mut n = format!("{}.{cifras}e{}", azar(10), menor + azar((mayor - menor) as usize) as i32);
            // Con un bit más de los que caben: a la misma distancia de los dos que tiene al lado, o casi.
            if i % 3 == 0 {
                let entero = (1u128 << pasos) + ((azar(1 << 20) as u128) << azar(pasos - 20)) * 2 + 1;
                n = format!("{}.{}", entero, ["0", "00000000000000000000001", "5"][azar(3)]);
            }
            s += &format!("fn f{t}{i}() -> {t} {{ {}{n} }}\n", ["", "-"][azar(2)]);
        }
    }
    s
}

#[test]
fn el_generador_escribe_el_mismo_llvm() {
    let mut sueltos: Vec<String> = [include_str!("arbol/tipos.txt"), include_str!("arbol/pasos.txt"), include_str!("arbol/demuestra.txt"), include_str!("arbol/llvm.txt")]
        .iter().flat_map(|t| t.lines()).map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    sueltos.extend(estropeados(&sueltos, cuantos_estropeados()));
    sueltos.extend(estropeados(&cortos(), cuantos_estropeados()));
    sueltos.push(con_decimales());
    let salen = pasa("llvm", &sueltos);
    let mal: Vec<String> = salen.iter().filter_map(|(ruta, fuente, suya)| {
        // La última línea va en blanco, y se pierde al separar un programa del siguiente.
        distinta(ruta, fuente, &suya.lines().map(String::from).collect::<Vec<_>>(), llvm_de(ruta, fuente).trim_end())
    }).collect();
    println!("{} dicen algo", salen.iter().filter(|x| !x.2.trim().is_empty()).count());
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// Lo que dice `pacto check` de un programa, en texto y en JSON.
fn informes(ruta: &str, fuente: &str) -> String {
    let leer = |r: &str| std::fs::read_to_string(repo().join(r)).map_err(|e| e.to_string());
    let c = cargar(ruta, fuente.to_string(), &leer);
    let (mut errores, avisos) = match &c.prog {
        Some(p) => pacto_comprobar::comprobar(p, ""),
        None => (c.errores, vec![]),
    };
    if errores.is_empty() && let Some(p) = &c.prog && let Err(e) = pacto_comprobar::tipado::tipar(p) {
        errores = e;
    }
    format!("{}{}\n", salida::en_texto(&c.ficheros, &errores, &avisos), salida::en_json(&c.ficheros, &errores, &avisos, None))
}

#[test]
fn check_cuenta_lo_mismo() {
    let mut sueltos: Vec<String> = [include_str!("arbol/declaraciones.txt"), include_str!("arbol/firmas.txt"), include_str!("arbol/expresiones.txt"),
        include_str!("arbol/propiedad.txt"), include_str!("arbol/casos.txt"), include_str!("arbol/orden.txt"), include_str!("arbol/informe.txt"), include_str!("arbol/tipos.txt")]
        .iter().flat_map(|t| t.lines()).map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    // Saltos de línea y letras que no se ven, delante y dentro de la línea que se enseña.
    for raro in ["\r\n", "\r", "\u{b}", "\u{c}", "\u{1c}", "\u{1e}", "\u{85}", "\u{2028}", "\u{2029}", "\u{7f}", "\u{1}", "\u{8}", "\t", "ñ", "\u{e2}", "\u{2020}", "\\", "\u{a0}", "\u{ad}", "\u{1680}", "\u{200b}", "\u{202f}", "\u{2064}", "\u{2065}", "\u{3000}", "\u{feff}", "\u{1f600}"] {
        sueltos.push(format!("module m\n// a{raro}b\nfn f() {{ x }}\n"));
        sueltos.push(format!("module m\nfn f() -> Text {{ let a = \"{raro}\"; x }}\n"));
        sueltos.push(format!("module m\nfn f() {{ x }} // {raro}"));
        sueltos.push(format!("module m\nfn f() {{ {raro} }}\n"));
    }
    sueltos.extend(arbol::costumbres().into_iter().map(|c| c.0));
    sueltos.extend(raros());
    let mal: Vec<String> = pasa("informes", &sueltos).iter().filter_map(|(ruta, fuente, suya)| {
        distinta(ruta, fuente, &suya.trim_end().split('\n').map(String::from).collect::<Vec<_>>(), &informes(ruta, fuente))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// Mira cada programa de la lista, repartidos en ocho hilos.
fn a_la_vez(todos: &[String], mira: impl Fn(&str) + Sync) {
    let van = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| while let Some(r) = todos.get(van.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) { mira(r) });
        }
    });
}

/// `check`, `resumen`, `explica`, `modelo`, `enlazar`, `build` y `run` de `propio/orden.pacto` contra los de `pacto`: lo que dicen, su código y lo que hace lo compilado.
#[test]
fn la_orden_hace_lo_mismo() {
    let (_, bin) = compila("orden");
    let sale = |c: &mut Command| {
        let o = c.env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let suya = |a: &[&str]| sale(Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", &bin).args(a));
    let de_rust = |a: &[&str]| sale(Command::new(env!("CARGO_BIN_EXE_pacto")).args(a));
    let con_uso = |a: &[&str]| {
        let (x, y) = (suya(a), de_rust(a));
        assert_eq!((x.0, x.2.lines().next().unwrap_or_default()), (y.0, y.2.lines().next().unwrap_or_default()), "{a:?}");
    };
    for a in [&[][..], &["check"], &["build"], &["nada", "x"], &["enlazar"], &["enlazar", "x"], &["build", "ejemplos/hola.pacto", "-x"], &["build", "ejemplos/hola.pacto", "--target", "sparc"], &["build", "ejemplos/hola.pacto", "--target"]] {
        con_uso(a);
    }
    assert_eq!(suya(&["check", "no_existe.pacto"]), (Some(1), String::new(), "no puedo leer no_existe.pacto\n".into()));
    let en = |d: &str| {
        let mut v: Vec<String> = std::fs::read_dir(repo().join(d)).unwrap().map(|e| format!("{d}/{}", e.unwrap().file_name().to_str().unwrap()))
            .filter(|r| r.ends_with(".pacto")).collect();
        v.sort();
        v
    };
    a_la_vez(&[en("fallos"), en("compilador/oro/avisos"), en("ejemplos"), en("compilador/oro/modulos-mal"), en("compilador/oro/genericos-mal"), en("compilador/oro/bits-mal"), en("compilador/oro/constantes-mal")].concat(), |r| {
        for a in [&["check", r][..], &["check", r, "--json"]] {
            assert_eq!(suya(a), de_rust(a), "{a:?}");
        }
    });
    // El resumen, el modelo y la explicación: los programas del repositorio, y la huella de textos con letras raras y de todos los largos cerca de un bloque.
    let raros = Path::new(env!("CARGO_TARGET_TMPDIR")).join("huellas");
    std::fs::create_dir_all(&raros).unwrap();
    std::fs::write(raros.join("todas.pacto"), (0..70).map(|k| format!("use m{k}.{{f{k}}}\n")).fold(String::from("module todas\n"), |a, b| a + &b)
        + "fn main() -> () {}\n").unwrap();
    for k in 0..70 {
        let raro = ["\u{ad}\u{301}ñ", "\u{1}\u{7f}\u{1f}", "\u{85}\u{2028}", "\\t\\n\\\"\\\\", "日本🙂"][k % 5];
        std::fs::write(raros.join(format!("m{k}.pacto")), format!("module m{k}\n/// Vale.\npub fn f{k}() -> F64 {{\n    let _t = \"{}{raro}\";\n    \
            let _n = 0xff_ff;\n    {k}.50e-{k}\n}}\n", "x".repeat(k))).unwrap();
    }
    let raros = raros.join("todas.pacto").to_str().unwrap().to_string();
    let mut todos = [en("ejemplos"), en("fallos"), en("bibliotecas"), en("propio"), en("compilador/oro/genericos"), en("compilador/oro/modulos"),
        en("compilador/oro/modulos-mal"), en("compilador/oro/externo"), en("compilador/oro/vistas"), en("compilador/oro/flotante")].concat();
    todos.push(raros);
    let modelo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/arbol/modelo.pacto").to_str().unwrap().to_string();
    todos.push(modelo);
    todos.extend([en("compilador/oro/textos-mal"), en("compilador/oro/genericos-mal"), en("compilador/oro/par"), en("compilador/oro/bits"), en("compilador/oro/constantes")].concat());
    a_la_vez(&todos, |r| {
        for a in [&["explica", r][..], &["modelo", r, "--comprobaciones"]] { assert_eq!(suya(a), de_rust(a), "{a:?}"); }
        let x = suya(&["resumen", r]);
        assert_eq!(x, de_rust(&["resumen", r]), "{r}");
        assert!(!r.ends_with("todas.pacto") || x.1.matches("sha256").count() == 71, "{x:?}");
    });
    bibliotecas_de_c(&bin);
    // Lo compilado, y lo que no se puede compilar.
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("orden");
    std::fs::create_dir_all(&tmp).unwrap();
    let todos: Vec<String> = [en("ejemplos"), en("compilador/oro/modulos"), en("compilador/oro/constantes"), en("compilador/oro/salida"), en("compilador/oro/salida-mal"), en("compilador/oro/textos"),
        en("compilador/oro/externo"), en("compilador/oro/externo-mal"), en("compilador/oro/genericos-mal")].concat();
    let hechos = std::sync::atomic::AtomicUsize::new(0);
    a_la_vez(&todos, |r| {
        let nombre = tmp.join(r.replace('/', "_"));
        let (uno, otro) = (nombre.with_extension("suyo"), nombre.with_extension("rust"));
        let x = suya(&["build", r, "-o", uno.to_str().unwrap()]);
        assert_eq!(x, de_rust(&["build", r, "-o", otro.to_str().unwrap()]), "{r}");
        // El de SQLite guarda su base de datos donde se le lanza.
        if x.0 != Some(0) || r.contains("sqlite") { return; }
        let corre = |b: &Path| sale(Command::new(b).stdin(std::process::Stdio::null()));
        assert_eq!(corre(&uno), corre(&otro), "{r}");
        hechos.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(hechos.into_inner() > 10);
    // Lo que se ejecuta: lo mismo compilado que interpretado, con sus llaves, sus opciones y su plazo.
    let todos: Vec<String> = [en("ejemplos"), en("fallos"), en("compilador/oro/constantes"), en("compilador/oro/salida"), en("compilador/oro/bucles"), en("compilador/oro/saca")].concat();
    a_la_vez(&todos, |r| if !r.contains("sqlite") && !r.contains("sin_fin") { assert_eq!(suya(&["run", r]), de_rust(&["run", r]), "{r}") });
    let saluda = "compilador/oro/opciones/saluda.pacto";
    for a in [&["run", saluda, "a", "b c", "--root"][..], &["run", saluda, "--root", ".", "--deny", "Console", "a"], &["run", saluda, "--", "--deny"],
        &["run", "ejemplos/hola.pacto", "sobra"], &["run", "ejemplos/hola.pacto", "--limite", "x"], &["run", "ejemplos/hola.pacto", "--limite", "20"],
        &["run", "ejemplos/gastos.pacto", "--root", "datos"], &["run", "no_existe.pacto", "--root", "."],
        &["run", "compilador/oro/lanza/bien.pacto"], &["run", "compilador/oro/lanza/bien.pacto", "--allow", "Run"]] {
        let (x, y) = (suya(a), de_rust(a));
        // El de Rust dice además por qué no se puede leer un fichero.
        if a[1] == "no_existe.pacto" { assert_eq!((x.0, x.1), (y.0, y.1)) } else { assert_eq!(x, y, "{a:?}") }
    }
    assert_eq!(suya(&["run", "ejemplos/hola.pacto", "--json"]).0, Some(2));
    // Compilado se sabe que pasó del plazo, pero no por dónde iba.
    let x = suya(&["run", "fallos/f16_bucle_sin_fin.pacto", "--limite", "0.5"]);
    assert!(x.0 == Some(3) && x.2.contains("R0010"), "{x:?}");
    // El LLVM de los otros destinos.
    for destino in ["x86_64", "aarch64", "wasm32-wasip1", "amigaos4", "morphos", "powerpc"] {
        let hace = |f: &dyn Fn(&[&str]) -> (Option<i32>, String, String), n: &str| {
            let ruta = format!("compilador/target/tmp/orden/{destino}-{n}.ll");
            assert_eq!(f(&["build", "ejemplos/gastos.pacto", "--target", destino, "--emit-llvm", "-o", &ruta]).0, Some(0), "{destino}");
            std::fs::read_to_string(repo().join(ruta)).unwrap()
        };
        assert!(hace(&suya, "suyo") == hace(&de_rust, "rust"), "{destino}: distinto LLVM");
    }
}

/// Un `main` con `n` trozos seguidos de la misma forma, de cada una de las que tardaban demasiado.
fn enormes(n: usize) -> Vec<(&'static str, String)> {
    let hace = |antes: &str, trozo: &dyn Fn(usize) -> String| {
        let suyo: String = (1..=n).map(trozo).collect();
        format!("module g\n\nfn main(c: Key[Console]) effects {{ console.print, alloc }} {{\n    let l: List[U64] = [1, 2, 3];\n    let mut s: U64 = 3;\n{antes}{suyo}    c.print(s);\n}}\n")
    };
    vec![
        ("match", hace("", &|k| format!("    s = s +% match s {{ {k} => 1, 7 => 2, _ => 3 }};\n"))),
        ("while", hace("", &|k| format!("    let mut i{k}: U64 = 0; while i{k} < l.len() {{ if l[i{k}] > 2 {{ break; }} i{k} += 1; }}\n"))),
        ("for", hace("", &|k| format!("    for i in 0..l.len() {{ s = s +% l[i] * {k}; }}\n"))),
        ("let", hace("    let x0 = s;\n", &|k| format!("    let x{k} = x{} +% {k};\n", k - 1))),
        ("la misma cuenta", hace("", &|k| format!("    let x{k} = s +% 5; if x{k} < {k} {{ s = x{k}; }}\n"))),
        ("la misma cuenta sin nombre", hace("    let x = s;\n", &|k| format!("    if l[x & 1] == {k} {{ s = s +% x; }}\n"))),
        ("la misma cuenta en un bucle", hace("    let mut x: U64 = 0;\n    let mut y: U64 = 0;\n    while x < s {\n", &|k| format!("    if l[x & 1] == {k} {{ s = s +% x; }} else {{ y += 1; if y > 7 {{ y = 0; }} }}\n")).replace("    c.print(s);", "    x += 1; }\n    c.print(s + y);")),
        ("condiciones", hace("", &|k| format!("    let b{k} = s > {k}; if b{k} and s < {} {{ s = s +% l[0]; }}\n", k + 9))),
        ("imprimir", hace("", &|k| format!("    c.print(f\"{{s}} y {k}\");\n"))),
        ("bytes", hace("    let t = \"a\" + s.to_text();\n", &|k| format!("    let b{k} = t.bytes(); s = s +% b{k}.len();\n"))),
    ]
}

/// Una función enorme se compila deprisa. Los topes van holgados: cada una tarda menos de un segundo, y si el tiempo vuelve a crecer mucho
/// más que la función, se pasa de largo.
#[test]
fn una_funcion_enorme_no_se_dispara() {
    let (_, bin) = compila("orden");
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("enormes");
    std::fs::create_dir_all(&d).unwrap();
    for (k, (que, fuente)) in enormes(1500).into_iter().enumerate() {
        let ruta = d.join(format!("e{k}.pacto")).strip_prefix(repo()).unwrap().to_str().unwrap().to_string();
        std::fs::write(repo().join(&ruta), &fuente).unwrap();
        let t = std::time::Instant::now();
        let de_rust = llvm_de(&ruta, &fuente);
        let uno = t.elapsed();
        let t = std::time::Instant::now();
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", &bin).env("PACTO_RT", biblioteca())
            .args(["build", &ruta, "--emit-llvm", "-o", &format!("{ruta}.ll")]).current_dir(repo()).output().unwrap();
        let otro = t.elapsed();
        assert!(o.status.success(), "{que}: {}", String::from_utf8_lossy(&o.stderr));
        assert!(!de_rust.is_empty() && std::fs::read_to_string(repo().join(format!("{ruta}.ll"))).unwrap() == de_rust, "{que}: distinto LLVM");
        println!("{que}: {uno:?} y {otro:?}");
        assert!(uno.as_secs() < 8 && otro.as_secs() < 3, "{que}: {uno:?} el de Rust y {otro:?} el de Pacto");
    }
}

/// Lo muy anidado se compila igual con los dos: el de Pacto se llama a sí mismo unas seis veces por nivel, y con 2.000
/// llamadas anidadas no pasaba de 300 niveles.
#[test]
fn lo_muy_anidado_se_compila() {
    let (_, bin) = compila("orden");
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("anidados");
    std::fs::create_dir_all(&d).unwrap();
    let n = 1000;
    let si: String = (0..n).map(|i| format!("if a == {} {{ consola.print({i}); }} else ", i + 10)).collect();
    let casos = [
        ("una suma", format!("consola.print({}a);", "a + ".repeat(n))),
        ("else if", format!("{si}{{ consola.print(a); }}")),
        ("un texto con huecos", format!("consola.print(f\"{}\");", "x{a}".repeat(n))),
        ("if dentro de if", format!("{}consola.print(a);{}", "if a < 10 { ".repeat(n), " }".repeat(n))),
        ("paréntesis", format!("consola.print({}a{});", "(".repeat(n), " + 1)".repeat(n))),
    ];
    for (k, (que, cuerpo)) in casos.iter().enumerate() {
        let ruta = d.join(format!("a{k}.pacto")).strip_prefix(repo()).unwrap().to_str().unwrap().to_string();
        let fuente = format!("module t\n\nfn main(consola: Key[Console]) effects {{ alloc, console.print }} {{\n    let a: I64 = 3;\n    {cuerpo}\n}}\n");
        std::fs::write(repo().join(&ruta), &fuente).unwrap();
        let construye = |propio: &str| {
            let ll = format!("{ruta}{propio}.ll");
            let o = Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", propio).env("PACTO_ORDEN", &bin).env("PACTO_RT", biblioteca())
                .args(["build", &ruta, "--emit-llvm", "-o", &ll]).current_dir(repo()).output().unwrap();
            assert!(o.status.success(), "{que}, PACTO_PROPIO={propio}: {}", String::from_utf8_lossy(&o.stderr));
            std::fs::read_to_string(repo().join(ll)).unwrap()
        };
        assert!(construye("0") == construye("1"), "{que}: distinto LLVM");
    }
}

/// Programas que siguen valiendo casi siempre: a los que se den se les cambia algún número o algún signo por otro.
fn cambiados(buenos: &[String], cuantos: usize) -> Vec<String> {
    const SIGNOS: [&[&str]; 4] = [&["+", "-", "*", "/", "%"], &["<", "<=", ">", ">=", "==", "!="], &["and", "or"], &["true", "false"]];
    let trozos: Vec<Vec<String>> = buenos.iter().filter_map(|t| en_trozos(t)).collect();
    let mut azar = al_azar();
    (0..cuantos).map(|_| {
        let mut t = trozos[azar(trozos.len())].clone();
        let mut faltan = 1 + azar(3);
        for _ in 0..200 {
            let i = azar(t.len());
            let (solo, resto) = t[i].split_at(t[i].find(|c: char| c.is_whitespace()).unwrap_or(t[i].len()));
            let otro = if !solo.is_empty() && solo.bytes().all(|c| c.is_ascii_digit()) {
                ["0", "1", "2", "3", "7", "200", "255", "256", "70000", "9223372036854775807"][azar(10)]
            } else if let Some(v) = SIGNOS.iter().find(|v| v.contains(&solo)) {
                v[azar(v.len())]
            } else {
                continue;
            };
            t[i] = format!("{otro}{resto}");
            faltan -= 1;
            if faltan == 0 { break; }
        }
        t.concat()
    }).collect()
}

/// `traza` interpreta en Pacto (`propio/maquina.pacto`) lo mismo que `pacto_ejecutar`: los eventos, lo que se escribe, con qué
/// acaba y qué lo paró, en todos los programas del repositorio, en `arbol/traza.txt`, en
/// `arbol/para.txt` y en programas cambiados al azar.
#[test]
fn la_traza_cuenta_lo_mismo() {
    let (d, bin) = compila("orden");
    let datos = d.join("datos");
    let mut todos = Vec::new();
    programas(&repo(), &mut todos);
    let mut sueltos: Vec<String> = include_str!("arbol/traza.txt").lines().chain(include_str!("arbol/para.txt").lines()).map(|l| format!("module m\n{}\n", l.replace('⏎', "\n"))).collect();
    // Los que escriben en disco se dejarían ficheros unos a otros, y los que miran la hora no dicen dos veces lo mismo.
    let cambiables: Vec<String> = cortos().into_iter().chain(sueltos.clone())
        .filter(|t| t.contains("fn main") && ["FsWrite", "Clock", "extern"].iter().all(|x| !t.contains(x))).collect();
    sueltos.extend(cambiados(&cambiables, cuantos_estropeados()));
    sueltos.extend(estropeados(&cambiables, cuantos_estropeados() / 4));
    for (i, t) in sueltos.iter().enumerate() {
        let p = d.join(format!("traza{i}.pacto"));
        std::fs::write(&p, t).unwrap();
        todos.push(p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string());
    }
    let sale = |c: &mut Command, raiz: &Path| {
        // Cada uno en su carpeta, con lo mismo dentro: así no importa quién escriba antes.
        std::fs::create_dir_all(raiz.join("datos")).unwrap();
        for f in std::fs::read_dir(repo().join("datos")).unwrap().flatten().filter(|f| f.path().is_file()) {
            std::fs::copy(f.path(), raiz.join("datos").join(f.file_name())).unwrap();
        }
        let mut h = c.arg("--root").arg(raiz).arg("--stdin").current_dir(repo())
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        // Si acaba sin leerlo, da igual.
        let _ = std::io::Write::write_all(&mut h.stdin.take().unwrap(), "Ana\r\n12\nuna\rlínea\n\nfin".as_bytes());
        let o = h.wait_with_output().unwrap();
        std::fs::remove_dir_all(raiz).unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (vale, mal) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(Vec::new()));
    let mira = |r: &str, mas: &[&str]| {
        let suya = datos.join(r.replace('/', "_") + &mas.join("_"));
        let x = sale(Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", &bin).args(["traza", r, "--limite", "0.6"]).args(mas), &suya);
        let y = sale(Command::new(env!("CARGO_BIN_EXE_pacto")).args(["traza", r, "--limite", "0.6"]).args(mas), &suya);
        // Al que se le acaba el tiempo se le acaba en cualquier sitio, y puede que solo al más lento de los dos.
        if x.1.contains("R0010") || y.1.contains("R0010") { return; }
        if x.1.contains("\"codigo\": 0,\n \"diag") || x.1.contains("\"codigo\": 3,\n \"diag") { vale.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        if x == y || std::fs::read_to_string(repo().join(r)).unwrap().contains("now_ms") && x.0 == y.0 { return; }
        let i = x.1.lines().zip(y.1.lines()).position(|(a, b)| a != b);
        let linea = |t: &str| i.and_then(|i| t.lines().nth(i).map(|l| l.chars().take(200).collect::<String>()));
        mal.lock().unwrap().push(format!("{r} {mas:?}: pacto {:?} {:?} {:.300}, rust {:?} {:?} {:.300}", x.0, linea(&x.1), x.2, y.0, linea(&y.1), y.2));
    };
    a_la_vez(&todos, |r| {
        mira(r, &[]);
        // Las llaves que se niegan y las que hay que pedir, y solo comprobar.
        if r.contains("oro/lanza") { mira(r, &["--allow", "Run"]); }
        if r.contains("oro/red/") {
            mira(r, &["--allow", "Listen"]);
            mira(r, &["--allow", "Listen=8081"]);
        }
        if r.starts_with("ejemplos") || r.contains("oro/extra") {
            mira(r, &["--deny", "Console"]);
            mira(r, &["--sin-ejecutar"]);
        }
    });
    let mal = mal.into_inner().unwrap();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    let vale = vale.into_inner();
    println!("{vale} se han ejecutado de {}", todos.len());
    assert!(vale > 300, "solo se han ejecutado {vale}");
    let de = |a: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", &bin).args(a).current_dir(repo()).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let x = de(&["traza", "fallos/f16_bucle_sin_fin.pacto", "--limite", "0.3"]);
    assert!(x.0 == Some(0) && x.1.contains("el programa lleva más de 0.3 s sin terminar"), "{x:?}");
    assert_eq!(de(&["traza", "ejemplos/hola.pacto", "--limite", "x"]), (Some(2), String::new(), "--limite pide un número de segundos\n".into()));
    assert_eq!(de(&["traza", "no_existe.pacto"]).0, Some(1));
    assert_eq!(de(&["traza"]).0, Some(2));
}

/// Las bibliotecas de C de `propio/biblioteca.pacto` contra las de `biblioteca.rs`: lo que está mal en `pacto.toml` y cada tipo
/// de Pacto contra cada tipo de C.
fn bibliotecas_de_c(orden: &Path) {
    // Fuera del repositorio, para que no haya un pacto.toml más arriba.
    let d = std::env::temp_dir().join(format!("pacto-bibliotecas-{}", std::process::id()));
    std::fs::create_dir_all(d.join("sub")).unwrap();
    let construye = |c: &mut Command, r: &str| {
        let o = c.args(["build", r, "-o", "sale"]).env("PACTO_RT", biblioteca()).current_dir(&d).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let las_dos = |r: &str| {
        let x = construye(Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", orden), r);
        assert_eq!(x, construye(&mut Command::new(env!("CARGO_BIN_EXE_pacto")), r), "{r}: {:?}", std::fs::read_to_string(d.join("pacto.toml")));
        x
    };
    std::fs::write(d.join("sub/x.pacto"), "module sub.x level 1\nextern \"C\" lib \"x\" { fn uno() -> I32; }\nfn main() -> () {}\n").unwrap();
    std::fs::write(d.join("x.c"), "int uno(void) { return 1; }\n").unwrap();
    assert!(las_dos("sub/x.pacto").2.contains("no hay pacto.toml"));
    let bien = "nivel = 'c'\nmotivo = 'prueba'\n";
    for (t, dice) in [
        ("[otra]\n".into(), "no está en pacto.toml"), ("biblioteca = 1\n".into(), "no está en pacto.toml"),
        ("[biblioteca]\nx = 1\n".into(), "no está en pacto.toml"), ("[biblioteca.x]\n".into(), "falta nivel"),
        ("[biblioteca.x]\nnivel = 1\n".into(), "falta nivel"), ("[biblioteca.x]\nnivel = 'rust'\n".into(), "aún no se sabe"),
        ("[biblioteca.x]\nnivel = 'c'\nmotivo = ' '\n".into(), "falta el motivo"),
        (format!("[biblioteca.x]\n{bien}cabecera = 3\n"), "'cabecera' es un texto"), (format!("[biblioteca.x]\n{bien}pkg-config = ['a', 1]\n"), "'pkg-config' es"),
        (format!("[biblioteca.x]\n{bien}trozos = 'no.c'\n"), "no existe el trozo"), (format!("[biblioteca.x]\n{bien}trozos = '/x.c'\n"), "de dentro"),
        (format!("[biblioteca.x]\n{bien}trozos = 'x.h'\n"), "de dentro"), (format!("[biblioteca.x]\n{bien}trozos = '.c'\n"), "de dentro"),
        (format!("[biblioteca.x]\n{bien}trozos = 'sub/../x.c'\n"), "de dentro"), (format!("[biblioteca.x]\n{bien}cabecera = 'no_esta.h'\n"), "clang no puede leer"),
        (format!("[biblioteca.x]\n{bien}cabecera = 'a\"b.h'\n"), "no es el nombre de una cabecera"), (format!("[biblioteca.x]\n{bien}"), "no declara 'uno'"),
        (format!("[biblioteca.x]\n{bien}pkg-config = '-x'\n"), "no es un paquete"), (format!("[biblioteca.x]\n{bien}pkg-config = 'no-hay-tal-cosa'\n"), "pkg-config"),
        (format!("[biblioteca.x]\n{bien}pkg-config = 'x'\nversion = 3\n"), "version es un texto"), (format!("[biblioteca.x]\n{bien}trozos = './x.c'\n"), ""),
    ] {
        std::fs::write(d.join("pacto.toml"), &t).unwrap();
        let x = las_dos("sub/x.pacto");
        assert_eq!((x.0, x.2.contains(dice)), (Some(if dice.is_empty() { 0 } else { 1 }), true), "{t}: {x:?}");
    }
    // Una función por cada pareja, y se compara todo lo que dicen.
    let de_c = ["int", "unsigned int", "char", "signed char", "unsigned char", "short", "unsigned short", "long", "unsigned long long", "float", "double",
        "_Bool", "enum E", "En", "void *", "const void *", "char *", "const char *", "const char *const", "const unsigned char *", "int *restrict", "const int *",
        "Nums", "volatile long *", "double *", "const double *", "struct S *", "const struct S *", "struct S **", "S", "struct S", "size_t", "const Id", "Id *",
        "Fijo *", "Fijo", "Dos *", "void (*)(int)", "Llama", "int[4]", "const float[3]", "char **", "const char *const *", "long double", "void *const"];
    let de_pacto = ["I8", "U8", "I16", "U16", "I32", "U32", "I64", "U64", "F32", "F64", "Bool", "CPtr[()]", "CPtr[U8]", "CPtr[I32]", "CPtr[F64]", "CPtr[CPtr[U8]]",
        "R", "ref R", "Option[R]", "ref Text", "ref List[U8]", "mut List[I32]", "ref List[I32]", "ref Array[F64, 4]", "mut Array[F32, 3]", "mut I32", "mut U64", "mut U8"];
    let mut h = String::from("#include <stddef.h>\n#include <stdint.h>\ntypedef struct S { int a; } S; enum E { UNO }; typedef enum { DOS } En;\n\
        typedef int16_t Id; typedef const int Fijo; typedef struct S *Dos; typedef int *Nums; typedef int (*Llama)(const char *, ...);\n\
        void cierra(struct S *);\nvoid mal1(int); void mal2(struct S *, int); int mal3(const char *, ...); void mal4(struct S **);\n");
    let mut bloque = String::from("module x level 1\nextern \"C\" lib \"x\" {\n    type R drop cierra;\n    type A drop mal1;\n    type B drop mal2;\n    type C drop mal3;\n\
        type D drop mal4;\n    type E drop no_esta;\n    fn mal3(a: ref Text) -> I32;\n    fn no_hay() -> ();\n    fn mal2(a: ref R) -> ();\n");
    for (i, c) in de_c.iter().enumerate() {
        let (tipo, cola) = match c.split_once('[') { Some((a, b)) => (a, format!("[{b}")), None => (*c, String::new()) };
        for (j, p) in de_pacto.iter().enumerate() {
            let da = !c.contains(['[', '(']) && !p.starts_with("ref ") && !p.starts_with("mut ");
            let vuelve = if da { *c } else { "void" };
            let param = if c.contains("(*)") { c.replace("(*)", "(*a)") } else { format!("{tipo} a{cola}") };
            h += &format!("{vuelve} f{i}_{j}({param}, int);\n");
            bloque += &format!("    fn f{i}_{j}(a: {p}, b: I32) -> {};\n", if da { p } else { "()" });
        }
    }
    std::fs::write(d.join("x.h"), h).unwrap();
    std::fs::write(d.join("x.pacto"), bloque + "}\nfn main() -> () {}\n").unwrap();
    std::fs::write(d.join("pacto.toml"), format!("[biblioteca.x]\n{bien}cabecera = 'x.h'\n")).unwrap();
    let x = las_dos("x.pacto");
    let mal = x.2.matches("error[E1304]").count();
    assert!(mal > 1000 && mal < 2 * de_c.len() * de_pacto.len(), "{mal}: {}", x.2.chars().take(600).collect::<String>());
    // `pacto enlazar`: cada tipo de C, nombres de argumento que no valen en Pacto, y lo que no se puede.
    let mut h = std::fs::read_to_string(d.join("x.h")).unwrap();
    h += "void raros(int match, int _fn, int __a, int _, int, int value, int U8, int region);\n";
    std::fs::write(d.join("x.h"), h).unwrap();
    std::fs::write(d.join("y.h"), "int en_y(int);\n").unwrap();
    std::fs::write(d.join("mala.h"), "esto no es C\n").unwrap();
    let todas: Vec<String> = (0..de_c.len()).map(|i| format!("f{i}_0")).collect();
    let mut casos: Vec<Vec<&str>> = vec![["x"].into_iter().chain(todas.iter().map(String::as_str)).collect()];
    casos.extend(["x raros mal1 mal2 mal3 mal4 cierra", "x no_esta raros", "x --cabecera y.h en_y f0_0", "x en_y --cabecera y.h --cabecera x.h cierra", "x --cabecera mala.h a",
        "x --cabecera no_esta.h a", "otra a", "otra --cabecera y.h en_y", "-x --cabecera y.h en_y", "x cierra --cabecera", "zlib --cabecera zlib.h deflate zlibVersion gzopen"]
        .map(|c| c.split(' ').collect()));
    let enlaza = |en: &Path, c: &[&str]| {
        let sale = |c: &mut Command, a: &[&str]| {
            let o = c.arg("enlazar").args(a).current_dir(en).output().unwrap();
            (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
        };
        let x = sale(Command::new(env!("CARGO_BIN_EXE_pacto")).env("PACTO_PROPIO", "1").env("PACTO_ORDEN", orden), c);
        // clang nombra el fichero desde la raíz de la máquina, que es donde lo lanza la orden en Pacto.
        let x = (x.0, x.1, x.2.replace(&format!("{}/", en.display()), "./"));
        assert_eq!(x, sale(&mut Command::new(env!("CARGO_BIN_EXE_pacto")), c), "{c:?}");
        x
    };
    for c in &casos { enlaza(&d, c); }
    assert_eq!(enlaza(&d, &casos[0]).1.matches("    fn ").count() + enlaza(&d, &casos[0]).1.matches("necesita un trozo").count(), de_c.len());
    std::fs::remove_file(d.join("pacto.toml")).unwrap();
    for c in &casos[1..4] { enlaza(&d, c); }
    assert!(enlaza(&repo(), &["sqlite3", "sqlite3_open", "sqlite3_exec", "sqlite3_mprintf", "sqlite3_column_double"]).1.contains("fn sqlite3_open("));
    std::fs::remove_dir_all(&d).unwrap();
}

/// Lo que dice la biblioteca de Rust de un TOML, un valor por línea y por orden; o "mal".
fn en_toml(fuente: &str) -> Vec<String> {
    fn en_una(t: &str) -> String { t.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r") }
    fn dice(v: &toml::Value, donde: String, da: &mut Vec<String>) {
        let que = match v {
            toml::Value::Table(t) => {
                t.iter().for_each(|(k, v)| dice(v, format!("{donde}.{}", en_una(k)), da));
                "tabla".into()
            }
            toml::Value::Array(l) => {
                l.iter().enumerate().for_each(|(k, v)| dice(v, format!("{donde}[{k}]"), da));
                "lista".into()
            }
            toml::Value::String(t) => format!("texto {}", en_una(t)),
            toml::Value::Integer(_) => "entero".into(),
            toml::Value::Float(_) => "decimal".into(),
            toml::Value::Boolean(_) => "logico".into(),
            toml::Value::Datetime(_) => "fecha".into(),
        };
        da.push(format!("{donde} {que}"));
    }
    let mut da = Vec::new();
    match fuente.parse::<toml::Table>() {
        Ok(t) => dice(&toml::Value::Table(t), String::new(), &mut da),
        Err(_) => da.push("mal".into()),
    }
    da.sort();
    da
}

#[test]
fn el_toml_se_lee_igual() {
    let hechos: Vec<String> = include_str!("arbol/toml.txt").lines().filter(|l| !l.is_empty())
        .map(|l| l.replace('⏎', "\n").replace('␍', "\r").replace('␀', "\u{1}")).collect();
    let mut todos = hechos.clone();
    for r in ["pacto.toml", "compilador/oro/externo/pacto.toml", "compilador/pacto/Cargo.toml", "compilador/Cargo.toml", "compilador/Cargo.lock"] {
        todos.push(std::fs::read_to_string(repo().join(r)).unwrap());
    }
    // Estropeados: letras quitadas, repetidas y cambiadas por otras que dicen algo en TOML, y trozos de otros.
    let mut azar = al_azar();
    let letras: Vec<char> = "\"'[]{}=.,#\n\r\t \\_-+:0123456789aeinftuxzTZñ\u{1}".chars().collect();
    for _ in 0..cuantos_estropeados() * 4 {
        let mut v: Vec<char> = hechos[azar(hechos.len())].chars().collect();
        for _ in 0..1 + azar(3) {
            let i = azar(v.len() + 1);
            match azar(5) {
                0 if i < v.len() => { v.remove(i); }
                1 if i < v.len() => v[i] = letras[azar(letras.len())],
                2 if i < v.len() => v.insert(i, v[i]),
                3 => v.extend(std::iter::once('\n').chain(hechos[azar(hechos.len())].chars())),
                _ => v.insert(i, letras[azar(letras.len())]),
            }
        }
        todos.push(v.into_iter().collect());
    }
    let (d, bin) = compila("tomles");
    let rutas: Vec<String> = todos.iter().enumerate().map(|(i, t)| {
        let p = d.join(format!("suelto{i}.toml"));
        std::fs::write(&p, t).unwrap();
        p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string()
    }).collect();
    let sale: String = rutas.chunks(1000).map(|v| {
        let o = Command::new(&bin).args(v).current_dir(repo()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }).collect();
    let suyas: Vec<&str> = sale.strip_prefix("= ").unwrap().split("\n= ").collect();
    assert_eq!(suyas.len(), todos.len());
    let mut buenos = 0;
    let mal: Vec<String> = todos.iter().zip(suyas).filter_map(|(t, suya)| {
        let mut v: Vec<String> = suya.trim_end_matches('\n').split('\n').skip(1).map(|l| if l.starts_with("mal ") { "mal".into() } else { l.to_string() }).collect();
        v.sort();
        let de_rust = en_toml(t);
        buenos += (de_rust != ["mal"]) as usize;
        (v != de_rust).then(|| format!("{t:?}:\n  pacto {:?}\n  rust  {:?}", v.iter().take(6).collect::<Vec<_>>(), de_rust.iter().take(6).collect::<Vec<_>>()))
    }).collect();
    assert!(mal.is_empty(), "{} distintos:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
    assert!(buenos * 20 > todos.len(), "solo {buenos} de {} están bien", todos.len());
}

/// Los enteros con los que cuenta el intérprete de Pacto (un signo y 64 bits) hacen lo mismo que los de 128 bits de Rust,
/// y escriben igual el número que no cabe.
#[test]
fn los_enteros_cuentan_igual() {
    const TIPOS: [(u32, bool); 9] = [(8, false), (16, false), (32, false), (64, false), (8, true), (16, true), (32, true), (64, true), (64, false)];
    let limites = |t: usize| -> (i128, i128) {
        let (bits, signo) = TIPOS[t];
        match t {
            8 => (i64::MIN as i128, u64::MAX as i128),
            _ if signo => (-(1 << (bits - 1)), (1 << (bits - 1)) - 1),
            _ => (0, (1 << bits) - 1),
        }
    };
    let vuelta = |v: i128, t: usize| {
        let (bits, signo) = TIPOS[t];
        let suyos = v & ((1i128 << bits) - 1);
        if signo && suyos >> (bits - 1) == 1 { suyos - (1i128 << bits) } else { suyos }
    };
    let mut azar = al_azar();
    // Números cerca de las potencias de dos, que es donde se pasan, y otros cualesquiera; siempre dentro de su tipo.
    let numero = |azar: &mut dyn FnMut(usize) -> usize, t: usize| -> i128 {
        let (lo, hi) = limites(t);
        loop {
            let n = if azar(4) == 0 { azar(usize::MAX) as i128 >> azar(64) } else { (1i128 << azar(65)) + azar(5) as i128 - 2 };
            let n = if azar(3) == 0 { -n } else { n };
            if lo <= n && n <= hi {
                return n;
            }
        }
    };
    let (mut lineas, mut esperado) = (Vec::new(), Vec::new());
    for t in 0..9 {
        lineas.push(format!("rango {t} 0"));
        esperado.push(format!("{}..{}", limites(t).0, limites(t).1));
    }
    for (l, e) in [("7", "7"), ("+7", "7"), ("-0", "0"), ("-000", "0"), ("1_000", "1000"), ("1__0", "no"), ("_1", "no"), ("1_", "no"), ("-", "no"), ("+-1", "no"),
                   ("-+1", "no"), ("0x1", "no"), ("", "no"), ("\u{a0}5\u{1c}", "5"), ("018446744073709551615", "18446744073709551615"),
                   ("0018446744073709551616", "fuera 18446744073709551616"), ("-9223372036854775809", "fuera -9223372036854775809"),
                   ("-9223372036854775808", "-9223372036854775808"), ("-0099999999999999999999999999999999999999999", "fuera -99999999999999999999999999999999999999999")] {
        lineas.push(format!("lee 8 {l}"));
        esperado.push(e.into());
    }
    for _ in 0..40_000 {
        let op = ["+", "-", "*", "/", "%", "+%", "-%", "*%", "&", "|", "^", "<<", ">>", "~", "<"][azar(15)];
        let t = azar(if matches!(op, "+" | "-" | "*" | "/" | "%" | "<") { 9 } else { 8 });
        let de = if matches!(op, "+" | "-" | "*" | "/" | "%" | "<") { 8 } else { t };
        let x = numero(&mut azar, de);
        let y = if matches!(op, "<<" | ">>") { azar(70) as i128 - 3 } else { numero(&mut azar, de) };
        let y = if matches!(op, "/" | "%") && y == 0 { 1 } else if op == "<" && azar(4) == 0 { x } else { y };
        let exacto = |menos: bool, m: u128| {
            let (lo, hi) = limites(t);
            let cabe = if menos { m <= lo.unsigned_abs() } else { m <= hi as u128 };
            format!("{}{}{m}", if cabe { "" } else { "fuera " }, if menos && m != 0 { "-" } else { "" })
        };
        let de_i = |v: i128| exacto(v < 0, v.unsigned_abs());
        lineas.push(format!("{op} {t} {x} {y}"));
        esperado.push(match op {
            "+" => de_i(x + y),
            "-" => de_i(x - y),
            "*" => exacto((x < 0) != (y < 0), x.unsigned_abs() * y.unsigned_abs()),
            "/" => de_i(x / y),
            "%" => de_i(x % y),
            "+%" => vuelta(x + y, t).to_string(),
            "-%" => vuelta(x - y, t).to_string(),
            "*%" => vuelta(x.wrapping_mul(y), t).to_string(),
            "&" => vuelta(x & y, t).to_string(),
            "|" => vuelta(x | y, t).to_string(),
            "^" => vuelta(x ^ y, t).to_string(),
            "~" => vuelta(!x, t).to_string(),
            "<" => format!("{} {}", x < y, x == y),
            _ if !(0..TIPOS[t].0 as i128).contains(&y) => "de más".into(),
            "<<" => vuelta(x << y, t).to_string(),
            _ => vuelta(x >> y, t).to_string(),
        });
    }
    let (d, bin) = compila("cuentas");
    let ruta = d.join("cuentas.txt");
    std::fs::write(&ruta, lineas.join("\n")).unwrap();
    let o = Command::new(&bin).arg(ruta.strip_prefix(repo()).unwrap()).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let sale = String::from_utf8(o.stdout).unwrap();
    let suyas: Vec<&str> = sale.lines().collect();
    assert_eq!(suyas.len(), lineas.len());
    let mal: Vec<String> = (0..lineas.len()).filter(|i| suyas[*i] != esperado[*i])
        .map(|i| format!("{}: pacto {:?}, rust {:?}", lineas[i], suyas[i], esperado[i])).collect();
    assert!(mal.is_empty(), "{} distintas:\n{}", mal.len(), mal.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

/// La traza de un programa que atiende a alguien de verdad por la red: los mismos eventos, sin los bytes, y las mismas puertas.
#[test]
fn la_traza_atiende_por_la_red() {
    use std::io::{Read, Write};
    let (d, bin) = compila("orden");
    let puerta = puerta::libre();
    let p = d.join("atiende.pacto");
    std::fs::write(&p, format!("module m
fn main(red: Key[Listen], c: Key[Console]) -> Result[(), NetError] effects {{ net.listen, console.print, alloc }} {{
    c.print(red.listen(9));
    red.listen({puerta})?;
    let mut hay: U64 = 0;
    while hay < 100000 {{
        for e in red.wait(5000) {{
            match e {{
                NetEvent.Open(con) => c.print(con),
                NetEvent.Data(con, bytes) => {{ hay += bytes.len(); let _r = red.send(con, bytes); }},
                NetEvent.Closed(con) => c.print(con),
            }}
        }}
    }}
    red.close(1);
    c.print(red.wait(1));
    Err(NetError.InUse)
}}
")).unwrap();
    let mut salen = Vec::new();
    for propio in [true, false] {
        let mut c = Command::new(env!("CARGO_BIN_EXE_pacto"));
        if propio { c.env("PACTO_PROPIO", "1").env("PACTO_ORDEN", &bin); }
        let mut h = c.args(["traza", p.to_str().unwrap(), "--allow", &format!("Listen={puerta}")]).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut s = loop {
            match std::net::TcpStream::connect(("127.0.0.1", puerta)) {
                Ok(s) => break s,
                Err(e) => assert!(std::time::Instant::now() < fin && h.try_wait().unwrap().is_none(), "no abre la puerta: {e}, acabó {:?}", h.try_wait()),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        s.write_all(b"hola").unwrap();
        s.read_exact(&mut [0; 4]).unwrap();
        s.write_all(&vec![7; 99996]).unwrap();
        let mut vuelve = Vec::new();
        s.read_to_end(&mut vuelve).unwrap();
        assert_eq!(vuelve, vec![7; 99996]);
        let v: serde_json::Value = serde_json::from_slice(&h.wait_with_output().unwrap().stdout).unwrap();
        assert_eq!(v["codigo"], 1, "{v}");
        // En cuántos trozos llega depende de la prisa que se den.
        let mut dice: Vec<String> = v["eventos"].as_array().unwrap().iter().filter(|e| e["efecto"] == "net.listen")
            .map(|e| format!("{} {} {}", e["metodo"], e["detalle"], e["resultado"])).collect();
        assert!(dice.iter().any(|t| t == r#""wait" ["5000"] "[Data(1, 4 bytes)]""#), "{dice:?}");
        dice.truncate(5);
        salen.push((dice, v["salida"].to_string()));
    }
    assert_eq!(salen[0], salen[1]);
}
