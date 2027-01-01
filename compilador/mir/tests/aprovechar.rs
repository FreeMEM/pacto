//! Las copias que `aprovechar` quita y las que deja, sobre programas pequeños.

use pacto_mir::{aprovechar, bajar, mostrar};

/// Cómo saca los bytes, el texto o los trozos `fn f`, en orden: "vista", "suyos" o "copia".
fn de_f(cuerpo: &str) -> Vec<&'static str> {
    let src = format!("module t\ntype Caja {{ t: Text, n: U64 }}\ntype Dos {{ a: List[U8], b: List[U8] }}\nfn suma(l: ref List[U8]) -> U64 {{ let mut n: U64 = 0; for b in l {{ n += b; }} n }}\n{cuerpo}\n");
    let p = pacto_sintaxis::analizar(&src).unwrap();
    let (errores, _) = pacto_comprobar::comprobar(&p, "");
    assert!(errores.is_empty(), "{:?}\n{src}", errores.iter().map(|d| &d.mensaje).collect::<Vec<_>>());
    let mut m = bajar(&pacto_comprobar::tipado::tipar(&p).unwrap());
    aprovechar(&mut m);
    m.funciones.retain(|f| f.nombre == "f");
    mostrar(&m).lines().filter_map(|l| {
        let v = l.split_once(" = ")?.1;
        if v.starts_with("vista ") || v.starts_with("m.trozo_visto(") {
            Some("vista")
        } else if v.starts_with("m.bytes_suyos(") || v.starts_with("m.utf8_suyos(") {
            Some("suyos")
        } else {
            ["m.bytes(", "m.utf8(", "m.trozo("].iter().any(|x| v.starts_with(x)).then_some("copia")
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
fn un_trozo_que_solo_se_mira_no_se_copia() {
    assert_eq!(de_f("fn f(l: ref List[U8]) -> U64 effects { alloc } { let mut n: U64 = 0; for x in l[1..l.len()] { n += x; } n }"), ["vista"]);
    assert_eq!(de_f("fn f(l: ref List[U8], da: mut List[U8]) effects { alloc } { da += l[1..3]; }"), ["vista"]);
    assert_eq!(de_f("fn f(a: ref Array[U8, 9]) -> U64 effects { alloc } { let l = a[1..3]; suma(ref l) }"), ["vista"]);
    assert_eq!(de_f("fn f(t: ref Text) -> U64 effects { alloc } { let l = t.bytes(); let m = l[1..3]; suma(ref m) }"), ["vista", "vista"]);
    // Un trozo de lo prestado: el texto no puede cambiar mientras se mire.
    assert_eq!(de_f("fn f(t: mut Text) -> U64 effects { alloc } { let l = t.bytes(); let m = l[1..3]; t = \"x\"; suma(ref m) }"), ["copia", "vista"]);
    assert_eq!(de_f("fn f(l: mut List[U8]) -> U64 effects { alloc } { let a = l[1..3]; let b = a[0..1]; l = []; suma(ref b) }"), ["copia", "vista"]);
    assert_eq!(de_f("fn f(l: mut List[U8]) -> U64 effects { alloc } { let n = { let a = l[1..3]; let b = a[0..1]; suma(ref b) }; l = []; n }"), ["vista", "vista"]);
    // Son dos campos: cambiar uno no toca el otro.
    assert_eq!(de_f("fn f(d: mut Dos) effects { alloc } { d.a += d.b[1..3]; }"), ["vista"]);
    // Se queda con él, o la lista cambia mientras se mira.
    assert_eq!(de_f("fn f(l: ref List[U8]) -> List[U8] effects { alloc } { l[1..3] }"), ["copia"]);
    assert_eq!(de_f("fn f(l: List[U8]) -> U64 effects { alloc } { let mut m = l[1..3]; m.push(1); suma(ref m) }"), ["copia"]);
    assert_eq!(de_f("fn f(l: mut List[U8]) effects { alloc } { for x in l[1..3] { l.push(x); } }"), ["copia"]);
    assert_eq!(de_f("fn f(d: mut Dos) effects { alloc } { d.a += d.a[1..3]; }"), ["copia"]);
    assert_eq!(de_f("fn f(d: mut Dos) -> U64 effects { alloc } { let l = d.a[1..3]; d.b = []; d.a[1] = 7; suma(ref l) }"), ["copia"]);
    assert_eq!(de_f("fn f(l: mut List[Dos], i: U64) -> U64 effects { alloc } { let x = l[0].a[1..3]; l[i].b = []; suma(ref x) }"), ["copia"]);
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
