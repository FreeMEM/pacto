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
    let (m, inf) = tras("module t\nfn main() effects { alloc } {\n    let x: U8 = 100;\n    let y = x + 27;\n}\n");
    assert!(!funcion(&m, "main").contains("check desborde"), "{m}");
    assert_eq!(inf.quitadas, 1, "{m}");
}

#[test]
fn parametro_sin_cota_se_comprueba() {
    let (m, inf) = tras("module t\nfn f(a: U8) -> U8 {\n    a + 1\n}\nfn main() effects { alloc } {\n    let y = f(1);\n}\n");
    assert!(funcion(&m, "f").contains("check desborde + U8 @3:7"), "{m}");
    assert!(inf.quedan.iter().any(|q| q.funcion == "f" && q.tipo == "desbordamiento" && q.pos.linea == 3), "{m}");
}

#[test]
fn division_por_constante_no_cero() {
    let (m, _) = tras("module t\nfn f(a: U64) -> U64 {\n    a / 4\n}\nfn main() effects { alloc } {\n    let y = f(9);\n}\n");
    assert!(!funcion(&m, "f").contains("check divcero"), "{m}");
}

#[test]
fn bucle_que_crece_termina_y_comprueba() {
    let src = "module t\nfn main() effects { alloc } {\n    let mut x: U64 = 1;\n    let mut i: U64 = 0;\n    while i < 10 {\n        x = x * 2;\n        i += 1;\n    }\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "main").contains("check desborde * U64"), "{m}");
}

/// `min` no pasa de ninguno de los dos, y `max` no baja de ninguno.
#[test]
fn min_y_max_quitan_comprobaciones() {
    let (m, _) = tras("module t\nfn f(a: ref List[U8], b: ref List[U8]) -> U64 {\n    let mut n: U64 = 0;\n    for i in 0..a.len().min(b.len()) { if a[i] == b[i] { n = i; } }\n    n\n}\nfn g(a: ref Array[U8, 16], i: U64, x: I32) -> U8 { let y: I16 = x.max(-32768).min(32767); a[i.min(15)] }\nfn h(a: ref List[U8], b: ref List[U8]) -> U8 { let mut s: U8 = 0; for i in 0..a.len().max(b.len()) { s = a[i]; } s }\nfn main() {}\n");
    assert!(!funcion(&m, "f").contains("check"), "{m}");
    assert!(!funcion(&m, "g").contains("check"), "{m}");
    assert!(funcion(&m, "h").contains("check indice a"), "{m}");
}

/// Lo que recorre un `for mut` no cambia de largo dentro: el elemento está siempre.
#[test]
fn un_for_mut_no_comprueba_que_el_elemento_este() {
    let (m, _) = tras("module t\ntype P { n: U8, l: List[U8] }\nfn f(l: mut List[P]) {\n    for mut x in l {\n        x.n = 1;\n        for mut y in x.l { y = 2; }\n        x.n = 3;\n    }\n}\nfn main() {}\n");
    assert!(!funcion(&m, "f").contains("check"), "{m}");
}

/// El sitio de un `let v = mut lugar` se mira una vez, al darle nombre.
#[test]
fn un_sitio_con_nombre_se_comprueba_una_vez() {
    let (m, _) = tras("module t\ntype P { n: U8, l: List[U8] }\nfn g(p: mut P) { p.n = 2; }\nfn f(l: mut List[P], i: U64) {\n    let x = mut l[i];\n    x.n = 1;\n    g(mut x);\n    for j in 0..x.l.len() { x.l[j] = x.n; }\n    x.n = 3;\n}\nfn main() {}\n");
    assert_eq!(funcion(&m, "f").matches("check indice l ").count(), 1, "{m}");
}

/// El índice de `for i, x in l` cabe en `l`, y no en otra.
#[test]
fn el_indice_de_un_for_cabe_en_su_lista() {
    let (m, _) = tras("module t\nfn f(l: ref List[U8]) -> U64 {\n    let mut n: U64 = 0;\n    for i, x in l { if i > 0 and l[i - 1] == x { n = i; } }\n    n\n}\nfn g(l: ref List[U8], m: ref List[U8]) -> U64 {\n    let mut n: U64 = 0;\n    for i, x in l { if m[i] == x { n = i; } }\n    n\n}\nfn main() {}\n");
    assert!(!funcion(&m, "f").contains("check"), "{m}");
    assert!(funcion(&m, "g").contains("check indice m"), "{m}");
}

#[test]
fn for_con_len_no_comprueba_indice() {
    let src = "module t\nfn f(xs: ref List[U64]) -> U64 {\n    let mut s: U64 = 0;\n    let mut i: U64 = 0;\n    while i < xs.len() {\n        s = xs[i];\n        i += 1;\n    }\n    s\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let y = f(ref v);\n}\n";
    let (m, _) = tras(src);
    let f = funcion(&m, "f");
    assert!(!f.contains("check indice"), "{m}");
    assert!(!f.contains("check desborde + U64"), "{m}");
}

#[test]
fn indice_tras_pop_sigue_comprobado() {
    let src = "module t\nfn main() effects { alloc } {\n    let mut l: List[U64] = [1, 2];\n    let n = l.len();\n    if 1 < n {\n        let x = l.pop();\n        let y = l[1];\n    }\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "main").contains("check indice l"), "{m}");
}

#[test]
fn indice_tras_prestar_mut_sigue_comprobado() {
    let src = "module t\nfn vacia(l: mut List[U64]) {\n    l = [];\n}\nfn main() effects { alloc } {\n    let mut l: List[U64] = [1, 2];\n    let mut i: U64 = 0;\n    while i < l.len() {\n        vacia(mut l);\n        let y = l[i];\n        i += 1;\n    }\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "main").contains("check indice l"), "{m}");
}

#[test]
fn menor_o_igual_no_basta() {
    let src = "module t\nfn f(xs: ref List[U64], i: U64) -> U64 {\n    if i <= xs.len() { xs[i] } else { 0 }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let y = f(ref v, 1);\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "f").contains("check indice xs"), "{m}");
}

#[test]
fn hecho_muere_al_reasignar() {
    let src = "module t\nfn f(xs: ref List[U64]) -> U64 {\n    let mut i: U64 = 0;\n    if i < xs.len() {\n        i = i + 5;\n        xs[i]\n    } else { 0 }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let y = f(ref v);\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "f").contains("check indice xs"), "{m}");
}

#[test]
fn y_da_hechos_y_o_no() {
    let y = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() and b < xs.len() { xs[a] + xs[b] } else { 0 }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    let (m, _) = tras(y);
    assert!(!funcion(&m, "f").contains("check indice"), "{m}");
}

#[test]
fn or_no_da_hechos() {
    let o = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() or b < xs.len() { xs[a] } else { 0 }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    let (m, _) = tras(o);
    assert!(funcion(&m, "f").contains("check indice xs"), "{m}");
    let e = "module t\nfn f(xs: ref List[U64], a: U64, b: U64) -> U64 {\n    if a < xs.len() and b < xs.len() { 0 } else { xs[a] }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let r = f(ref v, 0, 0);\n}\n";
    let (m, _) = tras(e);
    assert!(funcion(&m, "f").contains("check indice xs"), "{m}");
}

#[test]
fn medio_acotado_por_if() {
    // El patrón de bancos/ordenar: medio = min(izq + ancho, n) e i < medio ⇒ de[i] seguro.
    let src = "module t\nfn f(de: ref List[U64], izq: U64, ancho: U64) -> U64 {\n    let n = de.len();\n    let medio = if izq + ancho < n { izq + ancho } else { n };\n    let mut s: U64 = 0;\n    let mut i = izq;\n    while i < medio {\n        s = de[i];\n        i += 1;\n    }\n    s\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let y = f(ref v, 0, 1);\n}\n";
    let (m, _) = tras(src);
    assert!(!funcion(&m, "f").contains("check indice"), "{m}");
}

/// Cada programa de ejemplo, del oro y de bancos se analiza en poco tiempo (el cierre de hechos no se dispara).
#[test]
fn programas_reales_en_poco_tiempo() {
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut fuentes = Vec::new();
    for d in ["ejemplos", "compilador/oro/nativo", "compilador/oro/extra", "bancos/csv", "bancos/ordenar", "bancos/palabras"] {
        for f in std::fs::read_dir(raiz.join(d)).unwrap() {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "pacto") {
                fuentes.push(p);
            }
        }
    }
    for p in fuentes {
        let src = std::fs::read_to_string(&p).unwrap();
        let Ok(ast) = pacto_sintaxis::analizar(&src) else { continue };
        if !pacto_comprobar::comprobar(&ast, "").0.is_empty() {
            continue;
        }
        let Ok(t) = pacto_comprobar::tipado::tipar(&ast) else { continue };
        let mut m = bajar(&t);
        let ini = std::time::Instant::now();
        demostrar(&mut m);
        assert!(ini.elapsed().as_secs_f64() < 2.0, "{} tarda {:?}", p.display(), ini.elapsed());
    }
}

#[test]
fn requires_de_largos_iguales_quita_indice() {
    let src = "module t\nfn f(de: ref List[U64], a: mut List[U64])\n    requires a.len() == de.len()\n{\n    let mut i: U64 = 0;\n    while i < de.len() {\n        a[i] = de[i];\n        i += 1;\n    }\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let mut w: List[U64] = [0];\n    f(ref v, mut w);\n}\n";
    let (m, _) = tras(src);
    let f = funcion(&m, "f");
    assert!(!f.contains("check indice"), "{m}");
    assert!(f.contains("check requires f"), "{m}");
}

#[test]
fn refinado_acota_el_parametro() {
    let src = "module t\ntype Pct = U8 where value <= 100\nfn f(p: Pct) -> U8 {\n    p + 100\n}\nfn main() effects { alloc } {\n    let y = f(Pct(5));\n}\n";
    let (m, _) = tras(src);
    assert!(!funcion(&m, "f").contains("check desborde"), "{m}");
}

#[test]
fn refinado_con_otra_forma_no_acota() {
    let src = "module t\ntype Par = U8 where value % 2 == 0\nfn f(p: Par) -> U8 {\n    p + 100\n}\nfn main() effects { alloc } {\n    let y = f(Par(4));\n}\n";
    let (m, _) = tras(src);
    assert!(funcion(&m, "f").contains("check desborde + U8"), "{m}");
}

#[test]
fn calculo_con_constante_repetido_vale_lo_mismo() {
    // der = min(izq + 2 * ancho, n): las dos `2 * ancho` son el mismo cálculo.
    let src = "module t\nfn f(de: ref List[U64], izq: U64, ancho: U64) -> U64 {\n    let n = de.len();\n    let der = if izq + 2 * ancho < n { izq + 2 * ancho } else { n };\n    let mut s: U64 = 0;\n    let mut j = izq;\n    while j < der {\n        s = de[j];\n        j += 1;\n    }\n    s\n}\nfn main() effects { alloc } {\n    let v: List[U64] = [1];\n    let y = f(ref v, 0, 1);\n}\n";
    let (m, _) = tras(src);
    assert!(!funcion(&m, "f").contains("check indice"), "{m}");
}

/// Pasar un decimal a entero nunca se da por demostrado: ni con una constante que cabe.
#[test]
fn a_entero_no_se_quita() {
    let (m, inf) = tras("module t\nfn f(x: F64) -> I64 {\n    x.to_i64()\n}\nfn main() effects { alloc } {\n    let y = f(2.5);\n    let z = 7.5.to_i64();\n}\n");
    assert!(funcion(&m, "f").contains("check aentero"), "{m}");
    assert!(funcion(&m, "main").contains("check aentero"), "{m}");
    assert!(inf.quedan.iter().any(|q| q.funcion == "f" && q.tipo == "desbordamiento"), "{m}");
}

/// Un Array (F3.4) tiene un largo constante: un índice que se sabe menor que N no se comprueba, en un `for` sobre
/// `0..a.len()`, con un parámetro prestado o con un resto (`x % 8`). Uno que puede salirse, sí.
#[test]
fn array_con_indice_acotado_no_se_comprueba() {
    let src = "module t\nfn suma(a: ref Array[U64, 4]) -> U64 {\n    let mut s: U64 = 0;\n    for i in 0..a.len() {\n        s += a[i] % 100;\n    }\n    s\n}\nfn caja(x: U64) -> U32 {\n    let mut h: Array[U32, 8] = Array.fill(0);\n    h[x % 8] = 1;\n    h[3]\n}\nfn fuera(i: U64) -> U64 {\n    let a: Array[U64, 3] = [1, 2, 3];\n    a[i]\n}\nfn main() {}\n";
    let (m, _) = tras(src);
    assert!(!funcion(&m, "suma").contains("check indice"), "{m}");
    assert!(!funcion(&m, "caja").contains("check indice"), "{m}");
    assert!(funcion(&m, "fuera").contains("check indice"), "{m}");
}
