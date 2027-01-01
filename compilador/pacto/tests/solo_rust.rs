//! Lo que solo entiende el compilador de Rust (decimales de F3.2, vistas y regiones de F3.3, arrays de F3.4): cada
//! programa de `compilador/oro/flotante/`, `compilador/oro/vistas/` y `compilador/oro/arrays/` da lo que dice su
//! `.esperado`, en el
//! intérprete y compilado.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Los programas de `oro/flotante`, `oro/vistas`, `oro/arrays` y `oro/modulos`, como rutas relativas al repositorio.
fn programas() -> Vec<String> {
    programas_de(&["flotante", "vistas", "arrays", "bits", "modulos", "par", "genericos", "abrir", "bucles", "saca", "textos", "salida", "grandes", "http", "listas", "casos-juntos", "condiciones", "constantes", "pila", "valores"])
}

/// Los programas (los `.pacto` de primer nivel; los de las subcarpetas son módulos que usan) de esas carpetas.
fn programas_de(carpetas: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = carpetas.iter()
        .flat_map(|d| std::fs::read_dir(repo().join("compilador/oro").join(d)).unwrap())
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "pacto"))
        .map(|p| p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string())
        .collect();
    v.sort();
    assert!(v.len() >= carpetas.len(), "faltan programas en {carpetas:?}");
    v
}

/// Separa un `.esperado` en (stdout, stderr, código).
fn esperado(ruta: &Path) -> (String, String, i32) {
    let s = std::fs::read_to_string(ruta).unwrap();
    let parte = |de: &str, a: &str| {
        let i = s.find(de).unwrap() + de.len() + 1;
        let f = s[i..].find(a).map(|f| i + f).unwrap_or(s.len());
        s[i..f].to_string()
    };
    (parte("--- stdout", "--- stderr"), parte("--- stderr", "--- código"), parte("--- código", "\u{0}").trim().parse().unwrap())
}

/// Compara una ejecución con el `.esperado` del programa; devuelve la diferencia, si la hay.
fn compara(programa: &str, o: &Output) -> Option<String> {
    let (out, err, codigo) = esperado(&repo().join(programa.replace(".pacto", ".esperado")));
    let (so, se) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (so != out || se != err || o.status.code() != Some(codigo))
        .then(|| format!("{programa}:\n--- stdout\n{so}--- stderr\n{se}--- código {:?}\n(esperaba:\n{out}--- stderr\n{err}--- código {codigo})", o.status.code()))
}

#[test]
fn interprete_da_lo_esperado() {
    // `oro/modulos-mal`: un programa por error de módulos (E1101–E1106), que no compila.
    let fallos: Vec<String> = programas_de(&["avisos", "flotante", "vistas", "vistas-mal", "arrays", "bits", "modulos", "modulos-mal", "par", "par-mal", "genericos", "genericos-mal", "abrir", "abrir-mal", "bucles", "bucles-mal", "saca", "saca-mal", "textos", "textos-mal", "salida", "salida-mal", "externo", "externo-mal", "bits-mal", "valores-mal", "listas", "listas-mal", "casos-juntos", "casos-juntos-mal", "condiciones", "condiciones-mal", "constantes", "constantes-mal", "pila"]).iter().filter_map(|p| {
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", p]).env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
        compara(p, &o)
    }).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n\n"));
}

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (como en `nativo.rs`).
fn biblioteca() -> &'static Path {
    static RT: OnceLock<PathBuf> = OnceLock::new();
    RT.get_or_init(|| {
        let compilador = repo().join("compilador");
        let destino = compilador.join("target/rt-pruebas");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
            .current_dir(&compilador).output().unwrap();
        assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
        destino.join("release/libpacto_rt.a")
    })
}

/// `pacto build` de un programa (con `extra` delante de `-o`), en la carpeta temporal de las pruebas.
fn construir(programa: &str, extra: &[&str], ext: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("flotante");
    std::fs::create_dir_all(&d).unwrap();
    let salida = d.join(programa.replace('/', "__").replace(".pacto", ext));
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(programa).args(extra).arg("-o").arg(&salida)
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "pacto build {programa} falló:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    salida
}

#[test]
fn compilado_da_lo_esperado() {
    let fallos: Vec<String> = programas().iter().filter_map(|p| {
        let bin = construir(p, &[], "");
        let o = Command::new(&bin).current_dir(repo()).output().unwrap();
        compara(p, &o)
    }).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n\n"));
}

/// IEEE 754 estricto: ninguna operación con decimales lleva banderas de `fast-math`.
#[test]
fn sin_fast_math() {
    let ll = std::fs::read_to_string(construir("compilador/oro/flotante/basico.pacto", &["--emit-llvm"], ".ll")).unwrap();
    assert!(ll.contains("fadd double") || ll.contains("fmul double"), "no hay operaciones con double");
    for l in ll.lines() {
        for b in [" fast ", "nnan", "ninf", "nsz", "arcp", "contract", "afn", "reassoc"] {
            assert!(!(l.contains(b) && (l.contains(" fadd") || l.contains(" fsub") || l.contains(" fmul") || l.contains(" fdiv") || l.contains("fcmp") || l.contains("call"))), "{b} en: {l}");
        }
    }
}

/// Un `Array` de números escritos que no cambia está una vez en el programa, y no se copia a la pila en cada llamada.
#[test]
fn una_tabla_fija_no_se_copia() {
    let ll = std::fs::read_to_string(construir("compilador/oro/arrays/tablas.pacto", &["--emit-llvm"], ".ll")).unwrap();
    for f in ["fija", "grande", "da", "banderas"] {
        let suya = ll.split("\ndefine ").find(|s| s.contains(&format!("@\"p.{f}\"(")) && s.starts_with("internal")).unwrap().split("\n}").next().unwrap();
        assert!(suya.contains("ptr @t."), "{f}:\n{suya}");
        assert!(!suya.contains("alloca [") && !suya.contains("memcpy"), "{f}:\n{suya}");
    }
    let igual = |t: &str| ll.lines().filter(|l| l.starts_with("@t.") && l.ends_with(t)).count();
    assert_eq!(igual("[4 x i64] [i64 1, i64 2, i64 3, i64 4]"), 1, "dos tablas iguales son la misma");
}

/// El hash de contenido de un módulo (en `pacto modelo`) no cambia al reformatearlo ni al cambiar sus comentarios, y
/// sí al cambiar su código.
#[test]
fn hash_de_modulo() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hash_de_modulo");
    std::fs::create_dir_all(d.join("util")).unwrap();
    let principal = "module principal\nuse util.uno\nfn main(out: Key[Console]) effects { alloc, console.print } { out.print(uno.f().to_text()); }\n";
    std::fs::write(d.join("principal.pacto"), principal).unwrap();
    let hash = |texto: &str| -> String {
        std::fs::write(d.join("util/uno.pacto"), texto).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["modelo", "principal.pacto"]).current_dir(&d).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        v["modulos"][1]["sha256"].as_str().unwrap().to_string()
    };
    let a = hash("module util.uno\npub fn f() -> U64 { 1 }\n");
    let b = hash("module util.uno\n\n/// Uno.\npub fn f()\n    -> U64\n{\n    1 // siempre\n}\n");
    let c = hash("module util.uno\npub fn f() -> U64 { 2 }\n");
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(a.len(), 64);
}

/// `par for` (F6) da lo mismo con cualquier número de hilos, también qué vuelta es la que falla.
#[test]
fn par_da_lo_mismo_con_cualquier_numero_de_hilos() {
    let mut fallos = Vec::new();
    for p in programas_de(&["par"]) {
        let bin = construir(&p, &["--target", if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" }], ".hilos");
        for hilos in ["1", "2", "7", "32"] {
            for _ in 0..5 {
                let o = Command::new(&bin).env("PACTO_HILOS", hilos).current_dir(repo()).output().unwrap();
                fallos.extend(compara(&p, &o).map(|d| format!("{hilos} hilos: {d}")));
            }
        }
    }
    assert!(fallos.is_empty(), "{}", fallos.join("\n\n"));
}

/// AddressSanitizer, también en lo que sale de Pacto (LLVM solo mira las funciones que llevan el atributo), no ve nada en los
/// programas con textos, listas y préstamos: ni memoria ya soltada, ni soltada dos veces, ni perdida.
#[test]
#[cfg(target_os = "linux")]
fn sin_fallos_de_memoria() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("asan");
    std::fs::create_dir_all(&d).unwrap();
    let mira = |p: &String| -> Option<String> {
        let bin = d.join(p.replace('/', "__"));
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", p, "-o"]).arg(&bin).env("PACTO_RT", biblioteca())
            .env("PACTO_CLANG", "-fsanitize=address -g -mllvm -force-attribute=sanitize_address").current_dir(repo()).output().unwrap();
        assert!(o.status.success(), "{p}: {}", String::from_utf8_lossy(&o.stderr));
        // Si se pide más memoria de la que hay, que lo diga el programa.
        let o = Command::new(&bin).env("ASAN_OPTIONS", "allocator_may_return_null=1").current_dir(repo()).output().unwrap();
        // Al parar con un fallo, lo que quedaba vivo no se suelta: eso también acaba en un "SUMMARY: AddressSanitizer".
        let e = String::from_utf8_lossy(&o.stderr);
        (e.contains("ERROR: AddressSanitizer") || (o.status.success() && e.contains("LeakSanitizer"))).then(|| format!("{p}:\n{e}"))
    };
    let todos = programas_de(&["textos", "listas", "vistas", "abrir", "bucles", "genericos", "saca", "casos-juntos", "condiciones", "constantes"]);
    let mal: Vec<String> = std::thread::scope(|s| {
        let hilos: Vec<_> = todos.chunks(todos.len().div_ceil(8)).map(|v| s.spawn(move || v.iter().filter_map(mira).collect::<Vec<_>>())).collect();
        hilos.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(mal.is_empty(), "{}", mal.join("\n\n"));
}

/// El IR de un programa listo para ThreadSanitizer: cada función, vigilada, y dicho dónde se esperan los hilos (los
/// cerrojos de la biblioteca de Rust no los ve). El principio del reparto y el final van aparte, para que dos trozos
/// no parezcan ordenados entre sí.
fn vigilado(ll: &str) -> String {
    let mut s = String::new();
    let mut trampolin = false;
    for l in ll.lines() {
        if l.starts_with("define ") {
            trampolin = l.contains("@\"par.");
            s += &format!("{} sanitize_thread {{\n", l.strip_suffix(" {").unwrap());
            if trampolin {
                s += "  call void @__tsan_acquire(ptr @ini)\n";
            }
            continue;
        }
        if trampolin && l.trim() == "ret void" {
            s += "  call void @__tsan_release(ptr @fin)\n";
        }
        let reparte = l.contains("call void @pacto_par(");
        if reparte {
            s += "  call void @__tsan_release(ptr @ini)\n";
        }
        s += l;
        s += "\n";
        if reparte {
            s += "  call void @__tsan_acquire(ptr @fin)\n";
        }
    }
    s + "@ini = global i64 0\n@fin = global i64 0\ndeclare void @__tsan_acquire(ptr)\ndeclare void @__tsan_release(ptr)\n"
}

/// ThreadSanitizer no ve carreras en los programas de `oro/par`, y sí la ve si se estropea uno a propósito (todas las
/// vueltas escriben en la posición 0).
#[test]
#[cfg(target_os = "linux")]
fn par_sin_carreras() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tsan");
    std::fs::create_dir_all(&d).unwrap();
    let avisos = |nombre: &str, ll: &str| -> usize {
        let (f, bin) = (d.join(format!("{nombre}.ll")), d.join(nombre));
        std::fs::write(&f, vigilado(ll)).unwrap();
        let o = Command::new("clang").args(["-O1", "-fsanitize=thread", "-Wno-override-module"]).arg(&f).arg(biblioteca())
            .arg("-o").arg(&bin).args(["-lm", "-ldl", "-lpthread"]).output().unwrap();
        assert!(o.status.success(), "clang: {}", String::from_utf8_lossy(&o.stderr));
        let o = Command::new(&bin).env("PACTO_HILOS", "8")
            .env("TSAN_OPTIONS", "atexit_sleep_ms=50").current_dir(repo()).output().unwrap();
        // El último hilo que suelta el trabajo lo libera, y ThreadSanitizer no ve los contadores de `Arc` (la
        // biblioteca no va vigilada): ese aviso, y solo ese, es falso. Sale una vez de cada diez.
        let falso = |a: &str| {
            let mut l = a.lines().skip_while(|l| !l.trim_start().starts_with("#0 "));
            l.next().is_some_and(|l| l.trim_start().starts_with("#0 free ")) && l.next().is_some_and(|l| l.contains("pacto_rt::par::hilos"))
        };
        String::from_utf8_lossy(&o.stderr).split("WARNING: ThreadSanitizer").skip(1).filter(|a| !falso(a)).count()
    };
    let ir = |p: &str| std::fs::read_to_string(construir(p, &["--emit-llvm"], ".ll")).unwrap();
    for p in programas_de(&["par"]) {
        assert_eq!(avisos(&p.replace('/', "__"), &ir(&p)), 0, "carrera en {p}");
    }
    let bien = ir("compilador/oro/par/basico.pacto");
    // En el cuerpo del `par for`, la dirección del elemento sin sumar la posición.
    let i = bien.find("@\"p.cuadrados#par0\"").unwrap();
    let j = i + bien[i..].find("\n}").unwrap();
    let cuerpo: String = bien[i..j].lines().map(|l| {
        if l.contains("getelementptr i64, ptr") { format!("{}, i64 0\n", l.rsplit_once(", ").unwrap().0) } else { format!("{l}\n") }
    }).collect();
    let mal = format!("{}{cuerpo}{}", &bien[..i], &bien[j..]);
    // Con la máquina cargada, a veces un solo hilo hace todo el trabajo y no hay carrera que ver: se repite.
    assert!((0..20).any(|_| avisos("estropeado", &mal) > 0), "la prueba no ve una carrera de verdad");
}

/// Una genérica (F8) no cuesta nada: su copia es la misma LLVM IR que la función escrita a mano con esos tipos.
#[test]
fn generico_sin_coste() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("genericos");
    std::fs::create_dir_all(&d).unwrap();
    let ir = |nombre: &str, tipos: &str| {
        let p = d.join(format!("{nombre}.pacto"));
        std::fs::write(&p, format!("module x level 1\n{tipos}\nfn main(out: Key[Console]) effects {{ console.print }} {{\n    let p = junta(7, \"a\");\n    out.print(p.primero);\n}}\n")).unwrap();
        let o = d.join(format!("{nombre}.ll"));
        let r = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(&p).arg("--emit-llvm").arg("-o").arg(&o).output().unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let s = std::fs::read_to_string(o).unwrap().replace("[I64, Text]", "").replace("[Text, I64]", "");
        let i = s.find("@\"p.junta\"(i64 %a0").unwrap();
        s[i..i + s[i..].find("\n}").unwrap()].to_string()
    };
    let generica = ir("generica", "type Par[A, B] { primero: A, segundo: B }\nfn junta[A, B](a: A, b: B) -> Par[B, A] { Par { primero: b, segundo: a } }");
    let a_mano = ir("a_mano", "type Par { primero: Text, segundo: I64 }\nfn junta(a: I64, b: Text) -> Par { Par { primero: b, segundo: a } }");
    assert_eq!(generica, a_mano);
}

/// E1403: lo que pediría copias sin fin no compila (ni se queda colgado).
#[test]
fn copias_sin_fin() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("genericos");
    std::fs::create_dir_all(&d).unwrap();
    for (nombre, cuerpo) in [
        ("fn", "type Caja[T] { dentro: T }\nfn f[T](n: U64, x: T) -> U64 { if n == 0 { 0 } else { f(n - 1, Caja { dentro: x }) } }\nfn main() { let a = f(3, 1); }"),
        ("tipo", "enum Caja[T] { Mas(x: List[Caja[Option[T]]]), Fin(x: T) }\nfn main() { let a = Caja.Fin(1); }"),
    ] {
        let p = d.join(format!("sin_fin_{nombre}.pacto"));
        std::fs::write(&p, format!("module x level 1\n{cuerpo}\n")).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(&p).arg("-o").arg(d.join("sin_fin")).output().unwrap();
        let e = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
        assert!(o.status.code() == Some(1) && e.contains("E1403"), "{nombre}: {e}");
    }
}

/// `write_bytes` y `read_bytes` ida y vuelta, interpretado y compilado, cada uno en su carpeta.
#[test]
fn bytes_ida_y_vuelta() {
    let programa = "compilador/oro/bits/disco/escribe.pacto";
    let base = std::env::temp_dir().join(format!("pacto-bytes-{}", std::process::id()));
    let (a, b) = (base.join("a"), base.join("b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    let bin = base.join("escribe");
    let c = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", programa, "-o"]).arg(&bin)
        .env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let i = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa, "--root"]).arg(&a).current_dir(repo()).output().unwrap();
    let n = Command::new(&bin).arg("--root").arg(&b).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&i.stdout), "escrito\ntrue\n257\n");
    assert_eq!(String::from_utf8_lossy(&n.stdout), "escrito\ntrue\n257\n", "{}", String::from_utf8_lossy(&n.stderr));
    let espera: Vec<u8> = (0..=255u8).chain([0]).collect();
    for d in [&a, &b] {
        assert_eq!(std::fs::read(d.join("salida.bin")).unwrap(), espera);
        assert_eq!(std::fs::read(d.join("vacio.bin")).unwrap(), Vec::<u8>::new());
    }
    std::fs::remove_dir_all(&base).ok();
}

/// Dos ramas con enteros sin un tipo para los dos (`I64` y `U64`): lo compilado para, no escribe otro número.
#[test]
fn ramas_sin_tipo_comun() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ramas");
    std::fs::create_dir_all(&d).unwrap();
    for (nombre, rama) in [("si", "if n > 1 { g } else { n }"), ("segun", "match n { 1 => n, _ => g }"), ("al_reves", "if n < 1 { n } else { g }")] {
        let (p, bin) = (d.join(format!("{nombre}.pacto")), d.join(nombre));
        std::fs::write(&p, format!("module x level 1\nfn main(out: Key[Console]) effects {{ console.print }} {{\n    let n = 2;\n    let g: U64 = 18000000000000000000;\n    out.print({rama});\n}}\n")).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(&p).arg("-o").arg(&bin).env("PACTO_RT", biblioteca()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let o = Command::new(&bin).output().unwrap();
        let (so, se) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(so == "18000000000000000000\n" || (so.is_empty() && se.contains("R0003")), "{nombre}: {so}{se}");
    }
}

/// Lo compilado escribe la memoria de la lista tal cual: una que no es de bytes no compila (E0901). Una sin tipo
/// escrito es de I64, y `[3, 7, 9]` acababa en el disco como 3, 0, 0.
#[test]
fn write_bytes_pide_bytes() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("write_bytes");
    std::fs::create_dir_all(&d).unwrap();
    for (nombre, tipo, bien) in [("sin_tipo", "", false), ("bytes", ": List[U8]", true), ("refinado", ": List[Byte]", true)] {
        let p = d.join(format!("{nombre}.pacto"));
        std::fs::write(&p, format!("module x level 1\ntype Byte = U8 where value < 100\nfn main(w: Key[FsWrite]) effects {{ fs.write, alloc }} {{\n    let l{tipo} = [3, 7, 9];\n    let r = w.write_bytes(\"s.bin\", l);\n}}\n")).unwrap();
        let bin = d.join(nombre);
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("build").arg(&p).arg("-o").arg(&bin).env("PACTO_RT", biblioteca()).output().unwrap();
        let e = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.success(), bien, "{nombre}: {e}");
        if bien {
            assert!(Command::new(&bin).arg("--root").arg(&d).status().unwrap().success());
            assert_eq!(std::fs::read(d.join("s.bin")).unwrap(), [3, 7, 9], "{nombre}");
        } else {
            assert!(e.contains("E0901"), "{nombre}: {e}");
        }
    }
}
