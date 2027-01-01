//! Las funciones de `pacto-rt` dan lo mismo que el intérprete.

use pacto_rt::*;
use std::path::PathBuf;

fn t(s: &str) -> Texto {
    let mut out = Texto::VACIO;
    unsafe { pacto_texto_lit(&mut out, s.as_ptr(), s.len() as u64) };
    out
}

fn s(x: &Texto) -> String {
    unsafe { x.como_str().to_string() }
}

fn textos(l: &Lista) -> Vec<String> {
    unsafe { std::slice::from_raw_parts(l.ptr as *const Texto, l.len as usize).iter().map(s).collect() }
}

#[test]
fn len_cuenta_puntos_de_codigo() {
    assert_eq!(unsafe { pacto_texto_len_chars(&t("ñandú🙂")) }, 6);
}

#[test]
fn lines_como_python() {
    let mut l = Lista::VACIA;
    unsafe { pacto_texto_lines(&mut l, &t("a\r\nb\n\nc")) };
    assert_eq!(textos(&l), ["a", "b", "", "c"]);
}

#[test]
fn parse_int_como_python() {
    assert_eq!(parse_int(" -12 "), Some(-12));
    assert_eq!(parse_int("1_0"), Some(10));
    assert_eq!(parse_int("x"), None);
    assert_eq!(parse_int("99999999999999999999999999999999999999999"), None);
    let mut v = 0i64;
    let mut lee = |s: &str, bits, signo| (unsafe { pacto_texto_entero(&t(s), &mut v, bits, signo) } == 1).then_some(v);
    assert_eq!(lee(" 7 ", 64, 1), Some(7));
    assert_eq!(lee("x", 64, 1), None);
    assert_eq!((lee("-9223372036854775808", 64, 1), lee("9223372036854775808", 64, 1)), (Some(i64::MIN), None));
    assert_eq!((lee("18446744073709551615", 64, 0), lee("18446744073709551616", 64, 0), lee("-1", 64, 0)), (Some(-1), None, None));
    assert_eq!((lee("255", 8, 0), lee("256", 8, 0), lee("-0", 8, 0)), (Some(255), None, Some(0)));
    assert_eq!((lee("-128", 8, 1), lee("-129", 8, 1), lee("127", 8, 1), lee("128", 8, 1)), (Some(-128), None, Some(127), None));
}

#[test]
fn los_decimales_las_bases_y_el_ancho() {
    let decimales = |x: f64, n: u64| { let mut o = Texto::VACIO; unsafe { pacto_texto_con_decimales(&mut o, x, n) }; s(&o) };
    assert_eq!([decimales(2.5, 0), decimales(-0.125, 2), decimales(1e22, 1)], ["2", "-0.12", "10000000000000000000000.0"]);
    assert_eq!([decimales(f64::NAN, 2), decimales(f64::NEG_INFINITY, 2)], ["NaN", "-inf"]);
    assert_eq!(decimales(0.5, 1500).len(), 1502);
    let base = |v: i64, sin_signo: i32, letra: u8| { let mut o = Texto::VACIO; unsafe { pacto_texto_en_base(&mut o, v, sin_signo, letra.into()) }; s(&o) };
    assert_eq!([base(-42, 0, b'x'), base(-1, 1, b'X'), base(0, 0, b'b')], ["-2a", "FFFFFFFFFFFFFFFF", "0"]);
    assert_eq!(base(i64::MIN, 0, b'b'), format!("-1{}", "0".repeat(63)));
    let ajusta = |x: &str, ancho: u64, lado: u8| { let mut o = t(x); unsafe { pacto_texto_ajusta(&mut o, ancho, lado.into()) }; s(&o) };
    assert_eq!([ajusta("ñu", 4, b'<'), ajusta("ñu", 4, b'>'), ajusta("-7", 4, b'0')], ["ñu  ", "  ñu", "-007"]);
    assert_eq!([ajusta("-inf", 6, b'0'), ajusta("c8", 4, b'0'), ajusta("largo", 2, b'<'), ajusta("", 2, b'>')], ["  -inf", "00c8", "largo", "  "]);
}

#[test]
fn trim_upper_split_como_el_interprete() {
    let mut o = Texto::VACIO;
    unsafe { pacto_texto_trim(&mut o, &t("\u{1c} hola\t\n")) };
    assert_eq!(s(&o), "hola");
    unsafe { pacto_texto_upper(&mut o, &t("straße ñ")) };
    assert_eq!(s(&o), "STRASSE Ñ");
    let mut l = Lista::VACIA;
    unsafe { pacto_texto_split(&mut l, &t("a,,b"), &t(","), 1, 1, std::ptr::null(), 0) };
    assert_eq!(textos(&l), ["a", "", "b"]);
}

/// La carpeta temporal de una prueba, que se borra al acabar.
struct Base(PathBuf);

impl Drop for Base {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Una carpeta temporal con `dentro.txt`, una subcarpeta, un enlace hacia fuera y `secreto.txt` al lado.
fn carpeta(nombre: &str) -> (Base, i32) {
    let base = std::env::temp_dir().join(format!("pacto-rt-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let raiz = base.join("raiz");
    std::fs::create_dir_all(raiz.join("sub")).unwrap();
    std::fs::write(raiz.join("dentro.txt"), "hola\r\nmundo").unwrap();
    std::fs::write(base.join("secreto.txt"), "no").unwrap();
    std::os::unix::fs::symlink(base.join("secreto.txt"), raiz.join("enlace")).unwrap();
    std::fs::write(raiz.join("b.txt"), "").unwrap();
    (Base(base), abrir_carpeta(raiz.to_str().unwrap()))
}

fn leer(fd: i32, ruta: &str) -> (i32, String, String) {
    let (mut o, mut e) = (Texto::VACIO, Texto::VACIO);
    let r = unsafe { pacto_read_text(fd, &t(ruta), &mut o, &mut e) };
    (r, if r == 0 { s(&o) } else { String::new() }, if r == 3 { s(&e) } else { String::new() })
}

#[test]
fn read_text_no_sale() {
    let (_base, fd) = carpeta("leer");
    assert_eq!(leer(fd, "dentro.txt"), (0, "hola\nmundo".into(), String::new()));
    assert_eq!(leer(fd, "enlace").0, 2);
    assert_eq!(leer(fd, "../secreto.txt").0, 2);
    assert_eq!(leer(fd, "/etc/passwd").0, 2);
    assert_eq!(leer(fd, "no_existe").0, 1);
    assert_eq!(leer(fd, "sub"), (3, String::new(), "Is a directory".into()));
}

#[test]
fn restrict_fuera_es_error() {
    let (_base, fd) = carpeta("restrict");
    assert_eq!(restringir(fd, ".."), Err("R0007"));
    assert_eq!(restringir(fd, "enlace"), Err("R0007"));
    let sub = restringir(fd, "sub").unwrap();
    assert_eq!(leer(sub, "../dentro.txt").0, 2);
}

#[test]
fn list_ordena() {
    let (_base, fd) = carpeta("list");
    let (mut l, mut e) = (Lista::VACIA, Texto::VACIO);
    assert_eq!(unsafe { pacto_list(fd, &t("."), &mut l, &mut e) }, 0);
    assert_eq!(textos(&l), ["b.txt", "dentro.txt", "enlace", "sub"]);
    assert_eq!(unsafe { pacto_list(fd, &t("dentro.txt"), &mut l, &mut e) }, 3);
    assert_eq!(s(&e), "Not a directory");
}

#[test]
fn write_text_no_sale() {
    let (base, fd) = carpeta("escribir");
    let mut e = Texto::VACIO;
    assert_eq!(unsafe { pacto_write_text(fd, &t("nuevo.txt"), &t("x"), &mut e) }, 0);
    assert_eq!(std::fs::read_to_string(base.0.join("raiz/nuevo.txt")).unwrap(), "x");
    assert_eq!(unsafe { pacto_write_text(fd, &t("../fuera.txt"), &t("x"), &mut e) }, 2);
    assert!(!base.0.join("fuera.txt").exists());
}

/// Un texto con `cap` 0 y bytes es un literal en memoria estática: crecer lo copia sin liberarlo y soltarlo no
/// libera nada.
#[test]
fn texto_estatico_no_se_libera() {
    static HOLA: [u8; 4] = *b"hola";
    let mut t = Texto { ptr: HOLA.as_ptr() as *mut u8, len: 4, cap: 0 };
    unsafe { pacto_texto_libera(&t) };
    unsafe { pacto_texto_empuja(&mut t, b"!".as_ptr(), 1) };
    assert_eq!(unsafe { t.como_str() }, "hola!");
    assert_eq!(&HOLA, b"hola");
    unsafe { pacto_texto_libera(&t) };
}
