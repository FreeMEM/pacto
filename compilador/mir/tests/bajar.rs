//! La MIR de programas pequeños, escrita con `mostrar`.

use pacto_mir::{bajar, mostrar};

fn mir(src: &str) -> String {
    let p = pacto_sintaxis::analizar(src).unwrap();
    let (errores, _) = pacto_comprobar::comprobar(&p, "");
    assert!(errores.is_empty(), "{:?}", errores.iter().map(|d| &d.mensaje).collect::<Vec<_>>());
    let t = pacto_comprobar::tipado::tipar(&p).unwrap();
    mostrar(&bajar(&t))
}

/// El texto de la función `nombre` dentro de la MIR entera.
fn funcion<'a>(m: &'a str, nombre: &str) -> &'a str {
    let ini = m.find(&format!("fn {nombre}(")).unwrap_or_else(|| panic!("sin fn {nombre} en:\n{m}"));
    let resto = &m[ini..];
    let fin = resto[1..].find("\nfn ").map(|i| i + 1).unwrap_or(resto.len());
    &resto[..fin]
}

#[test]
fn suma_u8_lleva_check_desborde() {
    let m = mir("module t\nfn add(a: U8, b: U8) -> U8 {\n    a + b\n}\nfn main() effects { alloc } {\n    let x = add(1, 2);\n}\n");
    assert!(funcion(&m, "add").contains("check desborde + U8 @3:7"), "{m}");
}

#[test]
fn indexar_lleva_check_indice() {
    let m = mir("module t\nfn f(xs: ref List[U8]) -> U8 {\n    xs[0]\n}\nfn main() effects { alloc } {\n    let v: List[U8] = [1, 2];\n    let y = f(ref v);\n}\n");
    assert!(funcion(&m, "f").contains("check indice xs"), "{m}");
}

#[test]
fn requires_y_ensures_son_checks() {
    let src = "module t\nfn f(n: U8) -> U8\n    requires n > 0\n    ensures result > 0\n{\n    n\n}\nfn main() effects { alloc } {\n    let y = f(1);\n}\n";
    let m = mir(src);
    let f = funcion(&m, "f");
    assert!(f.contains("check requires f"), "{m}");
    assert!(f.contains("check ensures f"), "{m}");
}

#[test]
fn nivel0_sin_contratos() {
    let src = "module t\nlevel 0\nfn f(n: U8) -> U8\n    requires n > 0\n{\n    n\n}\nfn main() effects { alloc } {\n    let y = f(1);\n}\n";
    let m = mir(src);
    assert!(!funcion(&m, "f").contains("check requires"), "{m}");
}

#[test]
fn mover_quita_la_bandera() {
    let src = "module t\nfn g(s: Text) -> U64 {\n    s.len()\n}\nfn main() effects { alloc } {\n    let t = \"a\";\n    let n = g(t);\n}\n";
    let m = mir(src);
    let main = funcion(&m, "main");
    let mueve = main.find("bandera t = falso").unwrap_or_else(|| panic!("{m}"));
    let llama = main.find("llama g(").unwrap_or_else(|| panic!("{m}"));
    assert!(mueve < llama, "{m}");
    assert!(main.contains("libera_si t"), "{m}");
}

/// F3.3: leer un campo que no se copia lo mueve; los demás campos que se liberan se liberan ahí, y el registro no.
#[test]
fn leer_campo_mueve() {
    let src = "module t\ntype R {\n    nombre: Text,\n    otro: Text,\n}\nfn main() effects { alloc } {\n    let r = R { nombre: \"a\", otro: \"b\" };\n    let x = r.nombre;\n}\n";
    let m = mir(src);
    let main = funcion(&m, "main");
    assert!(!main.contains("copia"), "{m}");
    assert!(main.contains("libera r.otro") && main.contains("bandera r = falso"), "{m}");
}

#[test]
fn vista_de_for_no_se_libera() {
    let src = "module t\nfn main(out: Key[Console]) effects { alloc, console.print } {\n    let xs = [\"a\", \"b\"];\n    for x in xs {\n        out.print(x);\n    }\n}\n";
    let m = mir(src);
    let main = funcion(&m, "main");
    assert!(main.contains("x = &xs["), "{m}");
    assert!(!main.contains("libera_si x\n"), "{m}");
    assert!(main.contains("libera_si xs"), "{m}");
}

/// Cada programa válido del repositorio baja sin fallar, y toda función acaba en bloques cerrados.
#[test]
fn baja_todos_los_validos() {
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut vistos = 0;
    for dir in ["ejemplos", "compilador/oro/extra", "fallos"] {
        for f in std::fs::read_dir(raiz.join(dir)).unwrap() {
            let f = f.unwrap().path();
            if f.extension().is_none_or(|x| x != "pacto") {
                continue;
            }
            let src = std::fs::read_to_string(&f).unwrap();
            let Ok(p) = pacto_sintaxis::analizar(&src) else { continue };
            if !pacto_comprobar::comprobar(&p, "").0.is_empty() {
                continue;
            }
            let t = pacto_comprobar::tipado::tipar(&p).unwrap_or_else(|e| panic!("{}: {e:?}", f.display()));
            let m = bajar(&t);
            assert!(m.funciones.iter().all(|f| !f.bloques.is_empty()), "{}", f.display());
            let _ = mostrar(&m);
            vistos += 1;
        }
    }
    assert!(vistos >= 20, "solo {vistos}");
}

#[test]
#[ignore]
fn ver_mir() {
    let src = std::fs::read_to_string(std::env::var("MIR_SRC").unwrap()).unwrap();
    println!("{}", mir(&src));
}

/// Un `for` sobre una lista (F3.4) lee su largo una vez, antes del bucle: el cuerpo no puede cambiarla (E0505).
#[test]
fn for_lee_el_largo_una_vez() {
    let src = "module t\nfn main(out: Key[Console]) effects { alloc, console.print } {\n    let xs = [1, 2, 3];\n    for x in xs {\n        out.print(x);\n    }\n}\n";
    let m = mir(src);
    let main = funcion(&m, "main");
    assert_eq!(main.matches("m.len").count(), 1, "{m}");
    let antes_del_primer_salto = &main[..main.find("salta").unwrap()];
    assert!(antes_del_primer_salto.contains("m.len(xs)"), "{m}");
}

/// En `a[i] += x`, el sitio se calcula una vez y antes que `x`. A un texto se le añade; un número se vuelve a guardar en el
/// mismo sitio, que se mira otra vez.
#[test]
fn el_sitio_se_calcula_una_vez() {
    let m = mir("module t\nfn i(n: mut U64) -> U64 { n += 1; n }\nfn g(n: U64) -> Text effects { alloc } { n.to_text() }\nfn f(t: mut List[Text], l: mut List[U64], n: mut U64) effects { alloc } {\n    t[i(mut n)] += g(n);\n    l[i(mut n)] += i(mut n);\n}\nfn main() {}\n");
    let f = funcion(&m, "f");
    assert_eq!(f.matches("= llama i(").count(), 3, "{m}");
    assert_eq!(f.matches("m.empuja").count(), 1, "{m}");
    assert_eq!((f.matches("check indice t _t4").count(), f.matches("check indice l _t8").count()), (1, 2), "{m}");
    assert!(f.find("check indice t").unwrap() < f.find("= llama g(").unwrap(), "{m}");
}

/// `a + b + c` hace un solo texto, con lo que se mira al final. Si una parte entrega otra, se hace de dos en dos. Y a un
/// texto se le añade parte a parte, salvo si alguna es una vista de él.
#[test]
fn una_suma_de_textos_hace_un_solo_texto() {
    let m = mir("module t\nfn da(t: Text) -> Text { t }\nfn a(t: ref Text, n: U64) -> Text effects { alloc } { \"<\" + t + f\"{n}\" }\nfn b(t: Text) -> Text effects { alloc } { \"<\" + t + da(t) }\nfn c(s: mut Text, t: ref Text, n: U64) effects { alloc } { s += f\"{t}{n}\"; }\nfn d(s: mut Text) effects { alloc } { s += s.trim() + \",\" + s; }\nfn main() {}\n");
    let hay = |f: &str| ["m.une", "concat", "mostrar", "m.empuja"].map(|x| funcion(&m, f).matches(x).count());
    assert_eq!([hay("a"), hay("b"), hay("c"), hay("d")], [[1, 0, 0, 0], [0, 2, 0, 0], [0, 0, 0, 2], [1, 0, 0, 1]], "{m}");
}
