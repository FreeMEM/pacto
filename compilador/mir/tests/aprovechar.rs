//! Las copias que `aprovechar` quita y las que deja, sobre programas pequeños.

use pacto_mir::{aprovechar, bajar, mostrar};

/// Cómo saca los bytes o el texto `fn f`, en orden: "vista", "suyos" o "copia".
fn de_f(cuerpo: &str) -> Vec<&'static str> {
    let src = format!("module t\ntype Caja {{ t: Text, n: U64 }}\nfn suma(l: ref List[U8]) -> U64 {{ let mut n: U64 = 0; for b in l {{ n += b; }} n }}\n{cuerpo}\n");
    let p = pacto_sintaxis::analizar(&src).unwrap();
    let (errores, _) = pacto_comprobar::comprobar(&p, "");
    assert!(errores.is_empty(), "{:?}\n{src}", errores.iter().map(|d| &d.mensaje).collect::<Vec<_>>());
    let mut m = bajar(&pacto_comprobar::tipado::tipar(&p).unwrap());
    aprovechar(&mut m);
    m.funciones.retain(|f| f.nombre == "f");
    mostrar(&m).lines().filter_map(|l| {
        let v = l.split_once(" = ")?.1;
        if v.starts_with("vista ") {
            Some("vista")
        } else if v.starts_with("m.bytes_suyos(") || v.starts_with("m.utf8_suyos(") {
            Some("suyos")
        } else {
            (v.starts_with("m.bytes(") || v.starts_with("m.utf8(")).then_some("copia")
        }
    }).collect()
}

#[test]
fn lo_que_solo_se_mira_no_se_copia() {
    assert_eq!(de_f("fn f(t: ref Text) -> U64 effects { alloc } { let mut n: U64 = 0; for b in t.bytes() { n += b; } n }"), ["vista"]);
    assert_eq!(de_f("fn f(t: ref Text) -> U64 effects { alloc } { let l = t.bytes(); suma(ref l) + l[0] + l.len() }"), ["vista"]);
    assert_eq!(de_f("fn f(c: ref Caja) -> U64 effects { alloc } { let l = c.t.bytes(); let m = l; let r = ref m; suma(ref r) }"), ["vista"]);
    // Cambiar el texto cuando ya nadie mira sus bytes no estorba.
    assert_eq!(de_f("fn f(t: mut Text) -> U64 effects { alloc } { let l = t.bytes(); let n = suma(ref l); t += \"x\"; n }"), ["vista"]);
    assert_eq!(de_f("fn f(t: ref Text) -> U64 effects { alloc } { let mut n: U64 = 0; for x in t.split(\",\") { let l = x.bytes(); n += l[0]; } n }"), ["vista"]);
}

#[test]
fn lo_que_ya_no_se_usa_cede_su_memoria() {
    assert_eq!(de_f("fn f(t: Text) -> List[U8] effects { alloc } { t.bytes() }"), ["suyos"]);
    assert_eq!(de_f("fn f(c: Caja) -> List[U8] effects { alloc } { let mut l = c.t.bytes(); l.push(1); l }"), ["suyos"]);
    assert_eq!(de_f("fn f(a: ref Text) -> List[U8] effects { alloc } { (a + \"b\").bytes() }"), ["suyos"]);
    assert_eq!(de_f("fn f(l: List[U8]) -> Text effects { alloc } { l.utf8().unwrap_or(\"\") }"), ["suyos"]);
    // En cada vuelta es una lista nueva.
    assert_eq!(de_f("fn f() -> Text effects { alloc } { let mut s = \"\"; for i in 0..3 { let l: List[U8] = [65 + i]; s += l.utf8().unwrap_or(\"\"); } s }"), ["suyos"]);
}

#[test]
fn ante_la_duda_se_copia() {
    // El texto no es suyo, y la lista cambia o se entrega.
    assert_eq!(de_f("fn f(t: ref Text) -> List[U8] effects { alloc } { t.bytes() }"), ["copia"]);
    assert_eq!(de_f("fn f(t: ref Text) -> U64 effects { alloc } { let mut l = t.bytes(); l.push(1); suma(ref l) }"), ["copia"]);
    // El texto cambia mientras se miran.
    assert_eq!(de_f("fn f(t: mut Text) -> U64 effects { alloc } { let l = t.bytes(); t += \"x\"; suma(ref l) }"), ["copia"]);
    assert_eq!(de_f("fn f(t: mut Text) effects { alloc } { for b in t.bytes() { if b > 65 { t += \"x\"; } } }"), ["copia"]);
    // Lo mira otra variable, que sigue viva.
    assert_eq!(de_f("fn f(t: mut Text) -> U64 effects { alloc } { let l = t.bytes(); let r = ref l; t += \"x\"; suma(ref r) }"), ["copia"]);
    // El trozo es de un texto que cambia.
    assert_eq!(de_f("fn f(t: mut Text) -> U64 effects { alloc } { let l = t.trim().bytes(); t += \"x\"; suma(ref l) }"), ["suyos"], "un trozo no es dueño: lo copia pacto-rt");
    // Se usa otra vez, aquí o en la vuelta siguiente.
    assert_eq!(de_f("fn f(l: List[U8]) -> Text effects { alloc } { let a = l.utf8().unwrap_or(\"\"); a + l.utf8().unwrap_or(\"\") }"), ["copia", "suyos"]);
    assert_eq!(de_f("fn f(l: List[U8]) -> Text effects { alloc } { let mut s = \"\"; for _i in 0..3 { s += l.utf8().unwrap_or(\"\"); } s }"), ["copia"]);
    // Alguien mira el texto de la que se saca.
    assert_eq!(de_f("fn f(t: Text) -> U64 effects { alloc } { let v = t.trim(); let mut l = t.bytes(); l.push(1); suma(ref l) + v.len() }"), ["copia"]);
}
