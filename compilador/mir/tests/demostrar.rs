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

/// Entre un `U64` y uno con signo, `x < y` no dice que `x + 1` quepa en un `U64`, ni `y <= x` que quepa `x - y`.
#[test]
fn con_signos_distintos_no_basta_comparar() {
    let (m, _) = tras("module t\nfn f(x: I64, y: U64) -> U64 { if x < y { let z: U64 = x + (y & 1); z } else { 0 } }\nfn g(x: U64, y: I64) -> U64 { if y <= x { let z: U64 = x - y; z } else { 0 } }\nfn h(x: U64, y: I64) -> U64 { if y >= 0 and y <= x { let z: U64 = x - y; z } else { 0 } }\nfn main() {}\n");
    assert!(funcion(&m, "f").contains("check desborde + U64"), "{m}");
    assert!(funcion(&m, "g").contains("check desborde - U64"), "{m}");
    assert!(!funcion(&m, "h").contains("check"), "{m}");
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

/// Lo que está a tantos del final está si la lista mide tanto. Lo escrito ahí no se mira otra vez.
#[test]
fn lo_ultimo_de_una_lista_que_mide_tanto_no_se_comprueba() {
    let src = "module t\nfn f(l: mut List[U8]) { while l.len() > 0 and l[-1] == 0 { let _x = l.pop(); } }\nfn g(l: mut List[U8], x: U8) { if l.len() < 2 { return; } l[-2] = l[-1] & x; let y = mut l[-1]; y = x; }\nfn h(l: ref List[U8]) -> U8 { if l.len() > 1 { l[-3] } else { l[-1] } }\nfn a(l: ref Array[U8, 4]) -> U8 { l[-4] & l[-1] }\nfn main() {}\n";
    let (m, _) = tras(src);
    for f in ["f", "g", "a"] { assert!(!funcion(&m, f).contains("check"), "{m}"); }
    assert_eq!(funcion(&m, "h").matches("check indice del_final l ").count(), 2, "{m}");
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

/// Recortar un entero no dice nada de él, salvo que ya cupiese.
#[test]
fn recortar_no_comprueba_ni_engana() {
    let (m, inf) = tras("module t\nfn f(x: U32) -> I32 { let y: I32 = x.wrap_i16(); y * 1000 }\nfn g(l: ref List[U8], x: U32) -> U8 { let k = x.wrap_u8(); if k < l.len() { l[x] } else { 0 } }\nfn h(l: ref List[U8], x: U32) -> U8 { let k = x.wrap_u8(); if x < 256 and k < l.len() { l[k] } else { 0 } }\nfn i(l: ref List[U8], x: U32) -> U8 { if x < 256 { let k = x.wrap_u8(); if k < l.len() { return l[x]; } } 0 }\nfn main() {}\n");
    for f in ["f", "h", "i"] {
        assert!(!funcion(&m, f).contains("check"), "{m}");
    }
    assert!(funcion(&m, "g").contains("check indice"), "{m}");
    assert_eq!(inf.quedan.iter().filter(|q| q.tipo != "recursion").count(), 1, "{m}");
}

/// Los índices que se comprueban en el cuerpo de `f(l, otra, i)`, también al meter, en orden: la lista y el índice.
fn se_comprueban(cuerpo: &str) -> Vec<String> {
    let src = format!("module t\nfn mengua(l: mut List[U64]) {{ l.pop(); }}\nfn f(l: mut List[U64], otra: ref List[U64], i: U64) -> U64 effects {{ alloc }} {{ {cuerpo} }}\nfn main() {{}}\n");
    let (m, _) = tras(&src);
    let f = funcion(&m, "f");
    let suya = |l: &str| ["check indice ", "check trozo mete "].iter().find_map(|p| l.trim().strip_prefix(p).map(String::from));
    f.lines().filter_map(suya).map(|l| l.split(" @").next().unwrap().to_string()).collect()
}

/// De una lista se sigue lo menos que mide: lo dicen una comparación con `len()`, `is_empty`, otro índice, y cómo se escribió.
#[test]
fn lo_que_mide_una_lista_quita_indices() {
    for cuerpo in [
        "if l.len() < 8 { return 0; } l[0] + l[7]",
        "let hay = l.len(); if hay < 8 { return 0; } l[0] + l[7]",
        "if i > 3 or l.len() != 4 { return 0; } l[3] + l[i]",
        "if i == 0 and 3 < l.len() { l[3] } else { 1 }",
        "if l.is_empty() { return 0; } l[0]",
        "while not l.is_empty() { l[0] = 3; l.pop(); } 0",
        "l = [1, 2, 3]; l[2]",
        "l = [7; 5]; l[4]",
        "l = [7; i]; if i > 2 { l[2] } else { 0 }",
        "l = [1, 2] + [3; 2]; l += [4, 5]; l[5]",
        "l.push(1); l.push(2); l[1]",
        "let n = l.len(); l.push(1); l[n]",
        "if l.len() < 4 { return 0; } l.pop(); l.pop(); l[1]",
        "if l.len() < 4 { return 0; } let t = l[1..4]; t[2] + t.len()",
        "if l.len() < 4 { return 0; } l[1..4].len()",
        "if l.len() < 4 { l = [1, 2, 3, 4]; } l[3]",
        "if l.len() < 4 { return 0; } let v = ref l; v[3] + l[3]",
        "if l.len() < 4 { return 0; } let t = l.copy(); l = []; t[3]",
        "\"a b\".split(\" \")[0].byte_len()",
        "l.insert(0, 1); l.insert(l.len(), 2); l[1]",
        "if i > l.len() { return 0; } l.insert(i, 1); l[i]",
        "if l.len() < 4 { return 0; } l.remove(3); l.remove(0) + l[1]",
        "if i < l.len() { l.remove(i) } else { 0 }",
        "if l.len() < 4 { return 0; } l.truncate(3); l[2]",
    ] {
        assert_eq!(se_comprueban(cuerpo), Vec::<String>::new(), "{cuerpo}");
    }
    assert_eq!(se_comprueban("l[3] + l[2] + l[0]"), ["l 3_U64"]);
}

/// Y lo que deja de saberse, se comprueba.
#[test]
fn lo_que_puede_no_medir_se_comprueba() {
    for cuerpo in [
        "if l.len() < 4 { return 0; } l.pop(); l[3]",
        "if l.len() < 4 { return 0; } mengua(mut l); l[2]",
        "if l.len() < 4 { return 0; } match mut l { x => x.pop() } l[3]",
        "if l.len() < 4 { return 0; } let v = mut l; v.pop(); l[3]",
        "if l.len() < 4 { return 0; } for _ in 0..i { l.pop(); } l[0]",
        "if l.len() < 4 { return 0; } if i > 2 { l = []; } l[0]",
        "if l.len() < 4 { return 0; } l = otra.copy(); l[0]",
        "if l.len() < 4 { return 0; } l = l[i..4]; l[1]",
        "if l.len() > 3 or i == 0 { l[3] } else { 0 }",
        "let n = l.len(); l.push(1); l.pop(); l[n]",
        "let n = l.len(); l.pop(); if i < n { l[i] } else { 0 }",
        "l = [7; i]; l[0]",
        "l.insert(i, 1); 0",
        "if i < l.len() { l.insert(i, 1); l.remove(0); l.remove(0); } if i < 9 { l[i] } else { 0 }",
        "if l.len() < 4 { return 0; } l.remove(1); l[3]",
        "if i < l.len() { l.remove(0); l[i] } else { 0 }",
        "if l.len() < 4 { return 0; } l.truncate(3); l[3]",
        "if l.len() < 4 { return 0; } l.truncate(i); l[0]",
        "let n = l.len(); l.truncate(2); if i < n { l[i] } else { 0 }",
    ] {
        assert_eq!(se_comprueban(cuerpo).len(), 1, "{cuerpo}");
    }
}

/// Lo que se comprueba en el cuerpo de `f`, menos las llamadas anidadas, con un registro que lleva listas, enteros y otro.
fn se_comprueban_dentro(cuerpo: &str) -> Vec<String> {
    let src = format!(
        "module t\ntype V {{ l: List[U64], k: U64 }}\ntype M {{ l: List[U64], k: U64, v: V, todas: List[V], o: Option[V], b: U8 }}\n\
         fn mengua(l: mut List[U64]) {{ l.pop(); }}\nfn crece(k: mut U64) {{ k = 9; }}\nfn cambia(v: mut V) {{ v.l.pop(); v.k = 7; }}\nfn todo(m: mut M) {{ m.v.l.pop(); }}\n\
         fn mira(m: ref M) -> U64 {{ m.k }}\nfn otra() -> V effects {{ alloc }} {{ V {{ l: [], k: 9 }} }}\n\
         fn f(m: mut M, otro: ref M, i: U64) -> U64 effects {{ alloc }} {{ {cuerpo} }}\nfn main() {{}}\n"
    );
    let (_, inf) = tras(&src);
    inf.quedan.into_iter().filter(|q| q.funcion == "f" && q.tipo != "recursion").map(|q| format!("{}:{}", q.tipo, q.pos.columna)).collect()
}

/// Un campo que es un entero o una lista se sigue como una variable, por hondo que esté.
#[test]
fn los_campos_de_un_registro_se_siguen() {
    for cuerpo in [
        "if i < m.l.len() { m.l[i] } else { 0 }",
        "if m.k < m.v.l.len() { m.v.l[m.k] } else { 0 }",
        "if m.v.l.len() < 4 { return 0; } m.v.l[3] = 1; m.v.l[2]",
        "if i < m.todas.len() { m.todas[i].k = 1; m.todas[i].l.push(3); m.todas[i].k } else { 0 }",
        "let mut s: U64 = 0; for q in 0..otro.v.l.len() { s ^= otro.v.l[q]; } s",
        "let mut s: U64 = 0; while m.k < m.l.len() { s ^= m.l[m.k]; m.k += 1; } s",
        "if m.b > 99 { return 0; } m.b += 100; 0",
        "m.l = [1, 2, 3]; m.k = 2; m.l[m.k]",
        "m.v.l.push(1); m.v.l[0]",
        // Lo que se cambia es otra cosa.
        "if m.k < m.l.len() { m.v.k = 90; m.v.l = []; cambia(mut m.v); m.l[m.k] } else { 0 }",
        "if m.v.k < m.v.l.len() { m.k = 90; m.l = []; m.v.l[m.v.k] } else { 0 }",
        "if m.k < m.l.len() { let s = mira(ref m); m.l[m.k] ^ s } else { 0 }",
        "if m.l.len() < 4 { return 0; } let p = ref m.l; p[3] ^ m.l[2]",
        "if m.l.len() < 4 { return 0; } let w = mut m.v; w.l = []; m.l[3]",
        "if let Some(v) = mut m.o { if v.k < v.l.len() { v.l[0] = 1; } } 0",
        "for v in otro.todas { if v.k < v.l.len() { return v.l[v.k]; } } 0",
    ] {
        let quedan = if cuerpo.starts_with("if let") { 1 } else { 0 };
        assert_eq!(se_comprueban_dentro(cuerpo).len(), quedan, "{cuerpo}: {:?}", se_comprueban_dentro(cuerpo));
    }
}

/// Y se olvida en cuanto puede haber cambiado, aunque quien lo cambie nombre el registro entero.
#[test]
fn los_campos_que_pueden_cambiar_se_comprueban() {
    for cuerpo in [
        "if m.k < m.v.l.len() { todo(mut m); m.v.l[m.k] } else { 0 }",
        "if m.v.l.len() > 3 { todo(mut m); m.v.l[3] } else { 0 }",
        "if m.v.k < m.v.l.len() { cambia(mut m.v); m.v.l[m.v.k] } else { 0 }",
        "if m.v.k < m.l.len() { cambia(mut m.v); m.l[m.v.k] } else { 0 }",
        "if m.k < m.l.len() { crece(mut m.k); m.l[m.k] } else { 0 }",
        "if m.k < m.l.len() { mengua(mut m.l); m.l[m.k] } else { 0 }",
        "if i < m.v.l.len() { m.v = otra(); m.v.l[i] } else { 0 }",
        "if m.v.k < 3 and m.l.len() > 3 { m.v = otra(); m.l[m.v.k] } else { 0 }",
        "if i < m.v.l.len() { let w = mut m.v; w.l = []; m.v.l[i] } else { 0 }",
        "if m.v.l.len() > 2 { match mut m.v { w => w.l = [] } m.v.l[2] } else { 0 }",
        "let cabe = m.k < m.v.l.len(); cambia(mut m.v); if cabe { m.v.l[m.k] } else { 0 }",
        "let hay = not m.v.l.is_empty(); cambia(mut m.v); if hay { m.v.l[0] } else { 0 }",
        "if m.l.len() < 2 { return 0; } let mut s: U64 = 0; while s < 9 { s += 1; m.l[0] = s; todo(mut m); mengua(mut m.l); } s",
        "for v in otro.todas { if v.l.len() > 3 { continue; } if i == 9 { return v.l[3]; } } 0",
        // Dos elementos distintos no son el mismo registro.
        "let mut s: U64 = 0; for v in otro.todas { if v.l.len() > 3 { s = v.k & 1; } if s == 1 { return v.l[3]; } } 0",
        "if 0 < otro.todas.len() and otro.todas[0].l.len() > 3 { otro.todas[0].l[3] } else { 0 }",
    ] {
        assert_eq!(se_comprueban_dentro(cuerpo).len(), 1, "{cuerpo}: {:?}", se_comprueban_dentro(cuerpo));
    }
}

/// Lo que se sabe tras un bucle, aunque el bucle haya tardado en asentarse.
#[test]
fn tras_un_bucle_se_sigue_sabiendo() {
    assert!(se_comprueban("for x in otra { l.push(x); } if i == 0 and l.len() > 64 { return l[28]; } if l.len() > 9 { l[9] } else { 0 }").is_empty());
    let (m, _) = tras("module t\nfn f(l: ref List[U8], n: U64) -> U64 {\n    let mut hay: U64 = 0;\n    for i in 0..n { for x in l { if x == 3 { hay = i; } } }\n    let a = if n > 5 { hay % 7 } else { hay % 9 };\n    a + 1\n}\nfn main() {}\n");
    assert!(!funcion(&m, "f").contains("check desborde"), "{m}");
}

/// Lo que se comprueba en `f`, con `l` de 8 elementos y `k` desde 0.
fn en_ocho(cuerpo: &str) -> Vec<String> {
    let (_, inf) = tras(&format!(
        "module t\nfn g(x: U64) -> Bool {{ x % 2 == 0 }}\nfn f(l: ref Array[U64, 8], x: U64, n: U64) -> U64 {{\n    let mut k: U64 = 0;\n    {cuerpo}\n}}\nfn main() {{}}\n"
    ));
    inf.quedan.into_iter().filter(|q| q.funcion == "f" && q.tipo != "recursion").map(|q| format!("{}:{}", q.tipo, q.pos.columna)).collect()
}

/// Se sabe hasta dónde llega lo que cambia un `while`, dentro y al salir, aunque se salga de él por otro sitio.
#[test]
fn un_while_no_pasa_de_su_tope() {
    for cuerpo in [
        "while k < 7 and l[k] < x { k += 1; } l[k]",
        "while k < 7 { if l[k] > x { return k; } k += 1; } l[k]",
        "while k < 7 { if l[k] > x { break; } k += 1; } l[k]",
        "while k < 7 { if x > 3 { k += 1; continue; } k += 1; } l[k]",
        "while k + 1 < 8 { k += 1; } l[k]",
        "k = 7; while k > 0 and l[k] > x { k -= 1; } l[k]",
        // Un bucle dentro de otro no cambia lo del de fuera.
        "while k < 8 { let mut j = k; while j < 8 { if l[j] > x { break; } j += 1; } k += 1; } k",
        "for _i in 0..n { let mut j: U64 = 0; while j < 8 and l[j] != x { j += 1; } if j < 8 { k = l[j]; } } k",
        // Lo que solo toma valores de otra variable no pasa de lo que vale ella.
        "for i in 0..8 { if l[i] < x { k = i; } } l[k]",
        "for i in 0..n { k = (k + 1) % 8; if l[k] == i { return k; } } l[k]",
        "for i in 0..n { k += 1; if k >= 8 { k = 0; } if l[k] == i { return k; } } l[k]",
    ] {
        assert_eq!(en_ocho(cuerpo), Vec::<String>::new(), "{cuerpo}");
    }
    // Uno más, y ya puede fallar.
    for (cuerpo, donde) in [
        ("while k < 8 { k += 1; } l[k]", "indice:30"),
        ("while k < 7 { if l[k] > x { break; } k += 1; } l[k + 1]", "indice:53"),
        ("while k <= 7 { if x > 3 { break; } k += 1; } l[k]", "indice:51"),
        ("while k < 8 { k += 1; if x > 3 { break; } } l[k]", "indice:50"),
        ("while k < 7 { k += 2; } l[k]", "indice:30"),
        ("for i in 0..9 { if g(i) { k = i; } } l[k]", "indice:43"),
        ("for _i in 0..n { k += 1; if k > 8 { k = 0; } } l[k]", "indice:53"),
        ("while k < n { k += 3; } k", "desbordamiento:21"),
        ("while true { if x == k { return k; } k += 1; } k", "desbordamiento:44"),
    ] {
        assert_eq!(en_ocho(cuerpo), [donde], "{cuerpo}");
    }
}

/// Si no es el número que está en un extremo, ese extremo se corre uno.
#[test]
fn distinto_de_un_extremo_lo_corre_uno() {
    for cuerpo in ["k = x % 9; if k != 8 { l[k] } else { 0 }", "k = x % 9; if k == 8 { return 0; } l[k]", "k = x % 8; if 0 != k { l[k - 1] } else { 0 }"] {
        assert_eq!(en_ocho(cuerpo), Vec::<String>::new(), "{cuerpo}");
    }
    for (cuerpo, donde) in [
        ("k = x % 9; if k != 7 { l[k] } else { 0 }", "indice:29"),
        ("k = x % 10; if k != 9 { l[k] } else { 0 }", "indice:30"),
        ("k = x % 9; if k != 0 { l[k - 2] } else { 0 }", "desbordamiento:32"),
        ("k = x % 9; if k == 8 { l[k] } else { 0 }", "indice:29"),
        ("k = x % 9; if k != n { l[k] } else { 0 }", "indice:29"),
    ] {
        assert_eq!(en_ocho(cuerpo), [donde], "{cuerpo}");
    }
}

/// De una cuenta repetida se guarda un solo nombre, y las que se apoyan en ella se siguen reconociendo.
#[test]
fn una_cuenta_repetida_se_reconoce() {
    let f = |cuerpo: &str| {
        let (m, _) = tras(&format!("module t\nfn f(d: ref List[U64], p: U64, n: U64) -> U64 {{\n    let mut s: U64 = 0;\n    if p > 1000 or n > 1000 {{ return 0; }}\n    {cuerpo}\n    s\n}}\nfn main() {{}}\n"));
        funcion(&m, "f").matches("check").count()
    };
    let hasta = "let h = if p + 16 + n < d.len() { p + 16 + n } else { d.len() }; for i in p + 16..h { s = d[i]; }";
    assert_eq!(f(hasta), 0);
    assert_eq!(f(&format!("if p + 16 >= d.len() {{ return 1; }} if d[p + 16] == 3 {{ s = 2; }} {hasta}")), 0);
    assert_eq!(f(&format!("let mut k: U64 = 0; while p + 16 < d.len() and k < 9 {{ k += 1; if d[p + 16] == k {{ continue; }} {hasta} }}")), 0);
    // Dos cuentas parecidas no se confunden, aunque de una quede el nombre y de la otra no.
    assert_eq!(f("if (p & 7) + 2 < 5 { s = 1; } if (p & 7) + 1 + n < d.len() { s = d[(p & 7) + 2 + n]; }"), 1);
    // Si una de las dos partes ha cambiado, ya no es la misma cuenta.
    assert_eq!(f("let mut q = p; if q + 16 + n < d.len() { q += 1; s = d[q + 16 + n]; }"), 1);
}

/// Lo que se sabe del número que nombra un `match`, o de una copia, vale para lo que se copió.
#[test]
fn lo_que_se_sabe_de_una_copia_vale_para_lo_copiado() {
    let f = |cuerpo: &str| {
        let (m, _) = tras(&format!("module t\nfn f(l: ref List[U64], x: U32, n: U64, t: ref Array[U64, 36]) -> U64 {{ {cuerpo} }}\nfn main() {{}}\n"));
        funcion(&m, "f").matches("check").count()
    };
    for cuerpo in [
        "if x | 32 in 97..123 { return (x | 32) - 87; } 0",
        "if x | 32 in [97, 98] { return (x | 32) - 87; } 0",
        "if match x | 32 { k => k >= 97 } { return (x | 32) - 87; } 0",
        // El largo, con un `or`: la cota de arriba la da la segunda condición.
        "let k = l.len(); if k < 24 or k > 90 { return 0; } let corto: U8 = l.len(); corto",
        "if l.len() not in 24..=90 { return 0; } let corto: U8 = l.len(); corto",
        "let va = { let k = l.len(); k > 3 and k < 90 }; if va { let corto: U8 = l.len(); return corto + l[3] % 9; } 0",
    ] {
        assert_eq!(f(cuerpo), 0, "{cuerpo}");
    }
    // Lo que ya se ha mirado una vez no se mira dos.
    assert_eq!(f("let a: I64 = n; let b: I64 = n; if a == b { 1 } else { 0 }"), 1);
    // Si `x` cambia, lo que se sabía de la copia ya no vale para ella.
    assert_eq!(f("let mut y = x; let k = y; if k not in 97..123 { return 0; } y = x / 2; y - 87"), 1);
    assert_eq!(f("let k = x & 7; if k not in 3..6 { return 0; } (x & 15) - 3"), 1);
}

/// Con muchas funciones se reparten entre los núcleos: sale lo mismo, y en el mismo orden, que mirándolas de una en una.
#[test]
fn muchas_funciones_dan_lo_mismo_que_una_a_una() {
    let una = |k: usize| {
        let cuerpo = match k % 4 {
            0 => format!("let mut s: U64 = 0; let mut k: U64 = 0; while k < {k} {{ s = s +% l[k]; k += 1; }} s"),
            1 => format!("if n < l.len() {{ l[n] }} else {{ l[{k}] }}"),
            2 => "let mut s: U64 = 0; for i in 0..l.len() { s += l[i] / n; } s".to_string(),
            _ => format!("(n & 7) + {k}"),
        };
        format!("fn f{k}(l: ref List[U64], n: U64) -> U64 {{ {cuerpo} }}\n")
    };
    let sitios = |inf: &Informe| inf.quedan.iter().map(|q| (q.funcion.clone(), q.tipo, q.pos.columna)).collect::<Vec<_>>();
    let programa = |f: &str| format!("module t\n{f}fn main() {{}}\n");
    let (_, juntas) = tras(&programa(&(0..300).map(una).collect::<String>()));
    let sueltas: Vec<Informe> = (0..300).map(|k| tras(&programa(&una(k))).1).collect();
    assert_eq!(sitios(&juntas), sueltas.iter().flat_map(sitios).collect::<Vec<_>>());
    assert_eq!(juntas.quitadas, sueltas.iter().map(|i| i.quitadas).sum::<usize>());
    assert!(juntas.quitadas > 100 && juntas.quedan.len() > 100, "{} y {}", juntas.quitadas, juntas.quedan.len());
}

/// En un `for … step` el índice está dentro de la lista, el paso escrito o con condición no se mira, y el `if` que dice si cabe otra
/// vuelta se quita si siempre cabe.
#[test]
fn un_for_con_paso_no_sale_de_la_lista() {
    let f = |firma: &str, c: &str| {
        let (m, _) = tras(&format!("module t\ntype P = U32 where value > 0\nfn f({firma}) -> U64 {{ let mut s: U64 = 0; {c} s }}\nfn main() {{}}\n"));
        let f = funcion(&m, "f");
        (f.matches("check ").count(), f.matches(" si ").count())
    };
    assert_eq!(f("l: ref List[U64]", "for i in 0..l.len() step 4 { s ^= l[i]; }"), (0, 1));
    assert_eq!(f("l: ref List[U64]", "for i in 0..l.len() step 4 reversed { s ^= l[i]; }"), (0, 2));
    assert_eq!(f("l: ref List[U64], p: P", "for i in 0..l.len() step p { s ^= l[i]; }"), (0, 1));
    assert_eq!(f("l: ref List[U64], n: U64", "for i in 0..l.len() step n { s ^= l[i]; }"), (1, 2));
    // Cerca del mayor de su tipo, sí hay que mirarlo.
    assert_eq!(f("n: U64", "for i in 0..n step 4 { s ^= i; }"), (0, 2));
    assert_eq!(f("n: U8", "for i in 0..200 step 50 { s ^= i; }"), (0, 1));
}

/// Un `if` del que siempre se sale por el mismo lado se quita, sin perder el otro si hay quien llegue a él.
#[test]
fn un_if_que_no_elige_se_quita() {
    let f = |c: &str| {
        let (m, _) = tras(&format!("module t\nfn f(x: U64) -> U64 {{ {c} }}\nfn main() {{}}\n"));
        funcion(&m, "f").matches(" si ").count()
    };
    assert_eq!(f("let y = x & 7; if y < 8 { 1 } else { 2 }"), 0);
    assert_eq!(f("let y = x & 7; if y > 8 { 1 } else { 2 }"), 0);
    assert_eq!(f("let y = x & 7; if y < 7 { 1 } else { 2 }"), 1);
    assert_eq!(f("let y = x & 7; if y < 8 and x > 20 { 1 } else { 2 }"), 1);
    assert_eq!(f("let mut i: U64 = 0; while i < 9 { if i > 9 { return 1; } i += 1; } i"), 1);
}
