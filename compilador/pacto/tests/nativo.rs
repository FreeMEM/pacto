//! `pacto build`: los programas compilados dan lo mismo que el intérprete y no pierden memoria.
//!
//! Necesitan `clang`: si no está, fallan diciéndolo (no se saltan en silencio). `libpacto_rt.a` se construye una vez
//! en su propia carpeta de destino, para no esperar al cerrojo del `cargo test` que las lanza.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// Los ejecutables de las pruebas (unos 7 MB cada uno), en la carpeta temporal que cargo da dentro de `target/`:
/// cada ejecución sobrescribe la anterior en lugar de llenar `/tmp`.
fn scratch() -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nativo");
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// La biblioteca de ejecución, construida en `target/rt-pruebas` (una vez por proceso de pruebas).
fn biblioteca() -> &'static Path {
    static RT: OnceLock<PathBuf> = OnceLock::new();
    RT.get_or_init(|| {
        assert!(Command::new("clang").arg("--version").output().is_ok(), "las pruebas de pacto build necesitan clang y no está");
        let compilador = repo().join("compilador");
        let destino = compilador.join("target/rt-pruebas");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt"]).env("CARGO_TARGET_DIR", &destino)
            .current_dir(&compilador).output().unwrap();
        assert!(o.status.success(), "no se pudo construir pacto-rt: {}", String::from_utf8_lossy(&o.stderr));
        destino.join("release/libpacto_rt.a")
    })
}

/// Compila `programa` (ruta relativa al repositorio) y devuelve el ejecutable.
pub fn compilar(programa: &str) -> PathBuf {
    compilar_con_avisos(programa).0
}

/// Compila `programa` y devuelve el ejecutable y lo que `pacto build` dijo en la salida de errores (los avisos).
pub fn compilar_con_avisos(programa: &str) -> (PathBuf, String) {
    compilar_en(programa, 1)
}

/// Compila `programa` en `trozos` a la vez (con uno, entero).
fn compilar_en(programa: &str, trozos: usize) -> (PathBuf, String) {
    let nombre = programa.replace('/', "__");
    let mut salida = scratch().join(nombre.trim_end_matches(".pacto"));
    let mut c = Command::new(env!("CARGO_BIN_EXE_pacto"));
    if trozos > 1 {
        salida.as_mut_os_string().push(format!("-en{trozos}"));
        c.env("PACTO_TROZOS", trozos.to_string());
    }
    c.args(["build", programa, "-o"]).arg(&salida).args((trozos > 1).then_some("--deprisa"));
    let o = c.env("PACTO_RT", biblioteca()).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "pacto build {programa} falló:\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (salida, String::from_utf8_lossy(&o.stderr).into_owned())
}

/// Ejecuta un binario desde la raíz del repositorio con estos argumentos, entrada y variables.
pub fn ejecutar(bin: &Path, args: &[&str], entrada: &[u8], vars: &[(&str, &str)]) -> Output {
    use std::io::Write;
    let mut c = Command::new(bin);
    c.args(args).current_dir(repo()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in vars {
        c.env(k, v);
    }
    // Un proceso que nace en otro hilo puede tener aún abierto lo que se acaba de escribir: se vuelve a intentar.
    let mut h = loop {
        match c.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(std::time::Duration::from_millis(5)),
            r => break r.unwrap(),
        }
    };
    h.stdin.take().unwrap().write_all(entrada).unwrap();
    h.wait_with_output().unwrap()
}

#[test]
fn hola_compilado() {
    let bin = compilar("ejemplos/hola.pacto");
    let o = ejecutar(&bin, &[], b"", &[]);
    let oro = repo().join("compilador/oro/casos/ejemplos__hola.pacto/run");
    assert_eq!(String::from_utf8_lossy(&o.stdout), std::fs::read_to_string(oro.join("stdout")).unwrap());
    assert_eq!(o.status.code(), Some(0));
}

#[test]
fn propiedad_sin_fugas() {
    let programa = "compilador/oro/nativo/propiedad.pacto";
    let bin = compilar(programa);
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa]).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&interprete.stdout), "la salida compilada no es la del intérprete");
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("reservas vivas: 0\n"), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(0));
    if Command::new("valgrind").arg("--version").output().is_ok() {
        let v = Command::new("valgrind").args(["--error-exitcode=9", "--leak-check=full", "-q"]).arg(&bin).current_dir(repo()).output().unwrap();
        assert_eq!(v.status.code(), Some(0), "valgrind: {}", String::from_utf8_lossy(&v.stderr));
    }
}

/// `unwrap_or` se queda con uno de los dos valores y libera el otro, venga de donde venga.
#[test]
fn unwrap_or_sin_fugas() {
    let programa = "compilador/oro/nativo/reserva.pacto";
    let bin = compilar(programa);
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa]).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&interprete.stdout), "la salida compilada no es la del intérprete");
    assert!(String::from_utf8_lossy(&o.stderr).starts_with("reservas vivas: 0\n"), "{}", String::from_utf8_lossy(&o.stderr));
}

/// Una lista prestada con `ref` no cambia mientras dura la llamada (F3.4): su cabecera (puntero y largo) se lee una
/// vez al entrar. En el LLVM optimizado de `mezcla`, el bucle interior ya no relee la de `regs` ni la de `de`.
#[test]
fn ref_lee_su_cabecera_al_entrar() {
    let ll = scratch().join("ordenar.ll");
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", "bancos/ordenar/ordenar.pacto", "--emit-llvm", "-o"]).arg(&ll)
        .current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let opt = scratch().join("ordenar.opt.ll");
    let o = Command::new("clang").args(["-O2", "-S", "-emit-llvm", "-Wno-override-module"]).arg(&ll).arg("-o").arg(&opt).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ir = std::fs::read_to_string(&opt).unwrap();
    let ini = ir.find("@p.mezcla(").expect("sin mezcla");
    let f = &ir[ini..ini + ir[ini..].find("\n}\n").unwrap()];
    for a in ["%a0", "%a1"] {
        let cargas = f.lines().filter(|l| l.contains("= load ptr, ptr ") && l.trim_end().ends_with(&format!("ptr {a}, align 8"))).count();
        assert_eq!(cargas, 1, "{a} se lee {cargas} veces:\n{f}");
    }
}

/// `if c { -v } else { v }` no salta según `c`: el único salto que queda es el de si el cambio de signo cabe.
#[test]
fn un_cambio_de_signo_no_salta() {
    let ll = scratch().join("cambio_de_signo.ll");
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", "compilador/oro/nativo/cambio_de_signo.pacto", "--emit-llvm", "-o"]).arg(&ll)
        .current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ir = std::fs::read_to_string(&ll).unwrap();
    for (funcion, saltos) in [("signo", 1), ("al_reves", 1), ("de_dos", 3)] {
        let ini = ir.find(&format!("@\"p.{funcion}\"(")).expect("sin la función");
        let f = &ir[ini..ini + ir[ini..].find("\n}\n").unwrap()];
        assert_eq!(f.matches("br i1").count(), saltos, "{f}");
    }
}

/// Un programa sin `alloc` (F3.4) no reserva memoria al correr: ni para escribir números.
#[test]
fn sin_alloc_no_reserva() {
    let programa = "compilador/oro/nativo/sin_alloc.pacto";
    let bin = compilar(programa);
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa]).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&interprete.stdout));
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 0\n");
}

/// Una lista escrita que solo se mira es una tabla del programa: no reserva memoria, por muchas veces que se haga. La única
/// reserva es la del texto que se escribe al final.
#[test]
fn una_lista_que_no_cambia_no_reserva() {
    let bin = compilar("compilador/oro/nativo/listas_escritas.pacto");
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "4000 3501 2000 3000\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 1\n");
}

/// Una lista escrita con variables a la que nadie mete ni quita nada ni la entrega está en la pila.
#[test]
fn una_lista_escrita_puede_estar_en_la_pila() {
    let bin = compilar("compilador/oro/nativo/listas_en_la_pila.pacto");
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "850168 30 [0, 0, 0, 0, 0, 1, 1, 2]\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 22\n");
}

/// `l += [a, b]` y `l += [v for x in y]` meten cada valor en `l` sin hacer antes otra lista: en 1.000 vueltas solo se reservan las dos
/// del registro y el texto que se escribe.
#[test]
fn lo_que_se_anade_escrito_no_pasa_por_otra_lista() {
    let bin = compilar("compilador/oro/nativo/anade_sin_otra.pacto");
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "4000 15000\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 3\n");
}

/// Un `f"{a}{b}"` reserva una vez, con el sitio justo para todo, también con solo dos textos, o si una parte cambia o entrega algo.
#[test]
fn unos_textos_se_juntan_de_una_vez() {
    let bin = compilar("compilador/oro/nativo/textos_juntos.pacto");
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "1490 yayava a<b>ca a78a8\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 206\n");
}

/// Un patrón copia lo que liga cuando ya ha encajado todo, y una condición que no se cumple suelta lo copiado.
#[test]
fn un_patron_que_encaja_a_medias_no_pierde_memoria() {
    let bin = compilar("compilador/oro/nativo/patron_a_medias.pacto");
    let o = ejecutar(&bin, &[], b"", &[("PACTO_RT_CONTAR", "1")]);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "nada\nlarga!\nuno 1\nnada\n");
    assert_eq!(String::from_utf8_lossy(&o.stderr), "reservas vivas: 0\nreservas hechas: 9\n");
}

/// Como 0.1 prohíbe prestar lo mismo con `mut` y en otro argumento (E0505), todos los punteros que recibe una
/// función llevan `noalias`; y lo compilado da lo mismo que el intérprete.
#[test]
fn noalias_en_todas() {
    let programa = "compilador/oro/nativo/alias.pacto";
    let ll = scratch().join("alias.ll");
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", programa, "--emit-llvm", "-o"]).arg(&ll).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let ir = std::fs::read_to_string(&ll).unwrap();
    let cabeza = |f: &str| ir.lines().find(|l| l.starts_with("define") && l.contains(&format!("@\"p.{f}\""))).unwrap_or_else(|| panic!("no está {f}")).to_string();
    // Lo prestado con `ref` además no se escribe: `readonly`.
    for (f, a0, a1) in [("copia_en", true, false), ("suma", true, true), ("cuenta", false, true), ("anade", false, true)] {
        let attr = |ro: bool| if ro { "ptr noalias readonly" } else { "ptr noalias" };
        let esperado = format!("{} %a0, {} %a1", attr(a0), attr(a1));
        assert!(cabeza(f).contains(&esperado), "{f}: {}", cabeza(f));
    }
    let bin = compilar(programa);
    let o = ejecutar(&bin, &[], b"", &[]);
    let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["run", programa]).current_dir(repo()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&interprete.stdout));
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

#[test]
fn enteros_en_cada_anchura() {
    let bin = compilar("compilador/oro/nativo/enteros.pacto");
    let o = ejecutar(&bin, &[], b"", &[]);
    let (out, err, codigo) = esperado(&repo().join("compilador/oro/nativo/enteros.esperado"));
    assert_eq!(String::from_utf8_lossy(&o.stdout), out);
    assert_eq!(String::from_utf8_lossy(&o.stderr), err);
    assert_eq!(o.status.code(), Some(codigo));
}

/// Compara un programa compilado con el oro `run` del intérprete (stdout, stderr y código).
fn como_el_oro(programa: &str) -> Option<String> {
    let caso = repo().join("compilador/oro/casos").join(programa.replace('/', "__")).join("run");
    let (bin, avisos) = compilar_con_avisos(programa);
    como_el_caso(&caso, &bin, &avisos, None)
}

/// Compara un ejecutable con un caso de oro (`run`, `run_stdin`, `run_deny`): mismos `--root` y `--deny`, misma
/// entrada. Los avisos que `pacto run` escribe antes de ejecutar los escribe `pacto build` (`avisos`): el oro
/// de la salida de errores es los avisos seguidos de lo que dice el ejecutable. `raiz_f14` sustituye a
/// `@RAIZ_F14` en los argumentos.
fn como_el_caso(caso: &Path, bin: &Path, avisos: &str, raiz_f14: Option<&Path>) -> Option<String> {
    let programa = caso.parent().unwrap().file_name().unwrap().to_string_lossy().replace("__", "/");
    let args: Vec<String> = std::fs::read_to_string(caso.join("args")).unwrap().lines()
        .map(|a| match raiz_f14 {
            Some(r) => a.replace("@RAIZ_F14", r.to_str().unwrap()),
            None => a.to_string(),
        }).collect();
    // Los argumentos del oro son los de `pacto run`: el ejecutable toma solo --root y --deny.
    let mut nativos = Vec::new();
    let mut i = 2;
    while i < args.len() {
        if args[i] == "--root" || args[i] == "--deny" {
            nativos.push(args[i].as_str());
            nativos.push(args[i + 1].as_str());
        }
        i += if args[i].starts_with("--") { 2 } else { 1 };
    }
    let entrada = std::fs::read(caso.join("entrada")).unwrap_or_default();
    let o = ejecutar(bin, &nativos, &entrada, &[]);
    let mut dif = Vec::new();
    for (que, real, oro) in [
        ("stdout", String::from_utf8_lossy(&o.stdout).into_owned(), std::fs::read_to_string(caso.join("stdout")).unwrap()),
        ("stderr", format!("{avisos}{}", String::from_utf8_lossy(&o.stderr)), std::fs::read_to_string(caso.join("stderr")).unwrap()),
        ("código", o.status.code().unwrap_or(-1).to_string(), std::fs::read_to_string(caso.join("codigo")).unwrap().trim().to_string()),
    ] {
        if real != oro {
            dif.push(format!("  {que}: se esperaba {oro:?}\n  {}llega {real:?}", " ".repeat(que.len())));
        }
    }
    let que = caso.file_name().unwrap().to_string_lossy();
    (!dif.is_empty()).then(|| format!("{programa} ({que})\n{}", dif.join("\n")))
}

/// La carpeta con enlaces que necesita f14, como la monta `paridad.rs`.
fn raiz_f14(de: &str) -> PathBuf {
    let r = scratch().join(format!("raiz_f14{de}"));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join("datos/sub")).unwrap();
    std::fs::create_dir_all(r.join("fuera")).unwrap();
    std::fs::write(r.join("fuera/secreto.txt"), "contenido secreto").unwrap();
    std::fs::write(r.join("datos/sub/nota.txt"), "hola").unwrap();
    std::os::unix::fs::symlink("../fuera", r.join("datos/puerta")).unwrap();
    std::os::unix::fs::symlink("sub", r.join("datos/dentro")).unwrap();
    r
}

/// Los casos que difieren a propósito, con su motivo.
const DISTINTOS_A_PROPOSITO: &[(&str, &str)] = &[
    ("fallos/f16_bucle_sin_fin.pacto (run)", "R0010: el ejecutable nativo no tiene plazo (como `pacto run` sin --limite)"),
];

#[test]
fn ejemplos_dan_lo_mismo_que_el_interprete() {
    ejemplos_en(1);
}

/// Con `--deprisa`, cada programa compilado en trozos da lo mismo. Aunque sean cortos: así casi todo se llama de uno a otro.
#[test]
fn a_trozos_dan_lo_mismo() {
    ejemplos_en(4);
}

fn ejemplos_en(trozos: usize) {
    let casos_dir = repo().join("compilador/oro/casos");
    let f14 = raiz_f14(&trozos.to_string());
    let mut casos: Vec<PathBuf> = Vec::new();
    for prog in std::fs::read_dir(&casos_dir).unwrap() {
        let prog = prog.unwrap().path();
        let check = std::fs::read_to_string(prog.join("check/codigo")).unwrap_or_default();
        if check.trim() != "0" {
            continue;
        }
        for o in ["run", "run_stdin", "run_deny"] {
            let d = prog.join(o);
            let codigo = std::fs::read_to_string(d.join("codigo")).unwrap_or_default();
            if d.is_dir() && ["0", "1", "3"].contains(&codigo.trim()) {
                casos.push(d);
            }
        }
    }
    casos.sort();
    assert!(casos.len() >= 20, "solo {} casos run", casos.len());
    let mut binarios = std::collections::HashMap::new();
    let mut distintos = Vec::new();
    for caso in &casos {
        let programa = caso.parent().unwrap().file_name().unwrap().to_string_lossy().replace("__", "/");
        let cabeza = format!("{programa} ({})", caso.file_name().unwrap().to_string_lossy());
        // No se lanzan: f16 no acabaría nunca.
        if DISTINTOS_A_PROPOSITO.iter().any(|(c, _)| *c == cabeza) {
            continue;
        }
        let (bin, avisos) = binarios.entry(programa.clone()).or_insert_with(|| compilar_en(&programa, trozos)).clone();
        if let Some(d) = como_el_caso(caso, &bin, &avisos, Some(&f14)) {
            distintos.push(d);
        }
    }
    assert!(distintos.is_empty(), "{} de {} casos distintos:\n{}", distintos.len(), casos.len(), distintos.join("\n"));
}

#[test]
fn fallos_en_ejecucion_como_el_interprete() {
    let fallos: Vec<String> = ["f09_requires_en_ejecucion", "f10_refinado_en_ejecucion", "f11_ensures_en_ejecucion", "f13_desbordamiento", "f15_recursion_sin_fin"]
        .iter().filter_map(|f| como_el_oro(&format!("fallos/{f}.pacto"))).collect();
    assert!(fallos.is_empty(), "{}", fallos.join("\n"));
}

/// Los programas de `arbol/para.txt` paran, o no, en el mismo sitio y por lo mismo interpretados que compilados: un número que no
/// cabe en su tipo, o que no cumple su condición, en cada sitio donde puede llegar.
#[test]
fn para_donde_para_lo_compilado() {
    let programas: Vec<&str> = include_str!("arbol/para.txt").lines().collect();
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    let mal = std::sync::Mutex::new(Vec::new());
    let paran = std::sync::atomic::AtomicUsize::new(0);
    let dir = scratch().join("para");
    std::fs::create_dir_all(&dir).unwrap();
    let hace = || loop {
        let k = siguiente.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(l) = programas.get(k) else { return };
        let (f, bin) = (dir.join(format!("p{k}.pacto")), dir.join(format!("p{k}")));
        std::fs::write(&f, format!("module p{k}\n{}\n", l.replace('⏎', "\n"))).unwrap();
        let pacto = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_pacto")).args(args).env("PACTO_RT", biblioteca()).output().unwrap();
        let ruta = f.to_str().unwrap();
        let c = pacto(&["build", ruta, "-o", bin.to_str().unwrap()]);
        // Lo que dice `build` y, si compila, lo que hace el programa: es lo que dice `run`.
        let (mut err, mut out, mut codigo) = (c.stderr, c.stdout, c.status.code());
        if codigo == Some(0) {
            let o = ejecutar(&bin, &[], b"", &[]);
            err.extend(o.stderr);
            out = o.stdout;
            codigo = o.status.code();
        }
        if codigo == Some(3) {
            paran.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let i = pacto(&["run", ruta]);
        if (&i.stdout, &i.stderr, i.status.code()) != (&out, &err, codigo) {
            let texto = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            mal.lock().unwrap().push(format!("{l}\n--- interpretado, código {:?}\n{}{}--- compilado, código {codigo:?}\n{}{}",
                i.status.code(), texto(&i.stdout), texto(&i.stderr), texto(&out), texto(&err)));
        }
    };
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) {
            s.spawn(hace);
        }
    });
    let mal = mal.into_inner().unwrap();
    assert!(mal.is_empty(), "{} de {}:\n{}", mal.len(), programas.len(), mal.join("\n\n"));
    assert!(paran.into_inner() > 50, "casi ninguno para: la prueba no mira nada");
}

/// Si la pila se llena antes de llegar al máximo de llamadas, R0009: ni se cae ni escribe en la pila de otro hilo. El
/// `Array` que no se usa es el caso difícil: nadie toca las páginas que reserva, y la guarda podía quedar en medio.
#[test]
fn la_pila_llena_para() {
    let usa = "let mut a: Array[U64, 32768] = Array.fill(n);\n    a[n] = 1;\n    if n == 0 { a[5] } else { f(n - 1) + a[7] }";
    // Once Array que esa vez no se usan, 5,5 MB: de llamada en llamada se pasa por encima de la guarda, que es de 1 MB, sin
    // caer en ella, la ponga glibc dentro o fuera de los 256 MB de la pila.
    let pone: String = (0..11).map(|k| format!("        let mut a{k}: Array[U64, 65536] = Array.fill(n + {k});\n")).collect();
    let mezcla: String = (0..11).map(|k| format!("            a{k}[i] = a{}[i * 7 % 65536] + n;\n", (k + 1) % 11)).collect();
    let suma: String = (0..11).map(|k| format!("        for x in a{k} {{ s += x; }}\n")).collect();
    let no_usa = &format!("let mut s = n;\n    if n > 1000000 {{\n{pone}        for i in 0..65536 {{\n{mezcla}        }}\n{suma}    }}\n    \
                           if n == 0 {{ s }} else {{ f(n - 1) + s }}");
    let uno = "consola.print(f(1900));";
    let hilos = "let mut l: List[U64] = [0, 0, 0, 0, 0, 0, 0, 0];\n    par for i in 0..8 with mut l { l[i] = f(1900); }\n    consola.print(l);";
    // Con la pila de otro hilo justo debajo, que es donde se escribía sin que se notase.
    let encima = "let mut l: List[U64] = [0, 0, 0, 0, 0, 0, 0, 0];\n    par for i in 0..8 with mut l { l[i] = i; }\n    consola.print(f(100));";
    let quiero = "fallo en ejecución[R0009] la pila está llena: ";
    let mut mal = Vec::new();
    for (k, (cuerpo, main)) in [(usa, uno), (no_usa, uno), (usa, hilos), (no_usa, hilos), (no_usa, encima)].iter().enumerate() {
        let f = scratch().join(format!("pila{k}.pacto"));
        std::fs::write(&f, format!("module t\nfn f(n: U64) -> U64 {{\n    {cuerpo}\n}}\n\
                                    fn main(consola: Key[Console]) effects {{ console.print, alloc, par }} {{\n    \
                                    consola.print(\"antes\");\n    {main}\n}}\n")).unwrap();
        let o = ejecutar(&compilar(f.to_str().unwrap()), &[], b"", &[("PACTO_HILOS", "4")]);
        let (sale, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if sale != "antes\n" || !err.starts_with(quiero) || o.status.code() != Some(3) {
            mal.push(format!("pila{k}: {sale:?} {err:?} {:?}", o.status));
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// Una trampa de enteros por programa: compilado e interpretado, cada operación se comprueba en su tipo.
#[test]
fn trampas_de_enteros() {
    let casos = [
        ("let x: I8 = -128;\n    let _y = x - 1;", "desbordamiento: -129 se sale del rango de I8 (-128..127)"),
        ("let x: U8 = 255;\n    let _y = x + 1;", "desbordamiento: 256 se sale del rango de U8 (0..255)"),
        ("let x: I64 = -9223372036854775808;\n    let _y = x / -1;", "desbordamiento: 9223372036854775808 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: I64 = 7;\n    let z: I64 = 0;\n    let _y = x / z;", "división por cero"),
        ("let x: U16 = 7;\n    let z: U16 = 0;\n    let _y = x % z;", "división por cero"),
        // Un producto de dos U64 no cabe en 128 bits con signo; lo que baja de cero sí, y se sigue escribiendo con su signo.
        ("let x: U64 = 18446744073709551615;\n    let _y = x * x;", "desbordamiento: 340282366920938463426481119284349108225 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: U64 = 18446744073709551615;\n    let z: U64 = 9223372036854775808;\n    let _y = x * z;", "desbordamiento: 170141183460469231722463931679029329920 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: U64 = 18446744073709551615;\n    let z: U64 = 0;\n    let _y = z - x;", "desbordamiento: -18446744073709551615 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: I64 = -9223372036854775808;\n    let _y: U64 = x;", "desbordamiento: -9223372036854775808 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: I64 = -9223372036854775808;\n    let _y = x * x;", "desbordamiento: 85070591730234615865843651857942052864 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: I64 = -9223372036854775808;\n    let z: I64 = 9223372036854775807;\n    let _y = x * z;", "desbordamiento: -85070591730234615856620279821087277056 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        // Entre un U64 y uno con signo sale exacto, también con los 128 bits llenos.
        ("let x: U64 = 18446744073709551615;\n    let z: I64 = -9223372036854775808;\n    let _y = x * z;", "desbordamiento: -170141183460469231722463931679029329920 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: U64 = 3;\n    let z: I8 = -4;\n    let _y: U64 = x + z;", "desbordamiento: -1 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: U64 = 18446744073709551615;\n    let z: I8 = -1;\n    let _y = x / z;", "desbordamiento: -18446744073709551615 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: U64 = 18446744073709551615;\n    let z: I8 = -1;\n    let _y = z ^ x;", "desbordamiento: -18446744073709551616 se sale del rango de I64 (-9223372036854775808..9223372036854775807)"),
        ("let x: U64 = 3;\n    let z: I64 = -4;\n    let _y: U64 = z % x;", "desbordamiento: -1 se sale del rango de U64 (0..18446744073709551615)"),
        ("let x: I32 = -2147483648;\n    let _y = -x;", "desbordamiento: 2147483648 se sale del rango de I32 (-2147483648..2147483647)"),
    ];
    let dir = scratch();
    let mut mal = Vec::new();
    for (k, (cuerpo, msg)) in casos.iter().enumerate() {
        let f = dir.join(format!("trampa{k}.pacto"));
        std::fs::write(&f, format!("module t\nfn main() {{\n    {cuerpo}\n}}\n")).unwrap();
        let bin = compilar(f.to_str().unwrap());
        let o = ejecutar(&bin, &[], b"", &[]);
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        let primera = err.lines().next().unwrap_or("").to_string();
        let codigo = if msg.starts_with("división") { "R0005" } else { "R0003" };
        let quiero = format!("fallo en ejecución[{codigo}] {msg}");
        if primera != quiero || o.status.code() != Some(3) {
            mal.push(format!("{cuerpo}\n  se esperaba {quiero:?}\n  llega {primera:?} (código {:?})", o.status.code()));
        }
        let interprete = Command::new(env!("CARGO_BIN_EXE_pacto")).arg("run").arg(&f).output().unwrap();
        let ip = String::from_utf8_lossy(&interprete.stderr).lines().next().unwrap_or("").to_string();
        if ip != quiero {
            mal.push(format!("{cuerpo}\n  el intérprete dice {ip:?}"));
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// La biblioteca de ejecución para otro destino de cargo, en `target/rt-pruebas/<destino>` (una vez por destino).
fn biblioteca_destino(destino: &'static str) -> &'static Path {
    static RT: std::sync::Mutex<Vec<(&'static str, &'static Path)>> = std::sync::Mutex::new(Vec::new());
    let mut hechas = RT.lock().unwrap();
    if let Some((_, p)) = hechas.iter().find(|(d, _)| *d == destino) {
        return p;
    }
    let compilador = repo().join("compilador");
    let carpeta = compilador.join("target/rt-pruebas");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let o = Command::new(cargo).args(["build", "--release", "-q", "-p", "pacto-rt", "--target", destino])
        .env("CARGO_TARGET_DIR", &carpeta).current_dir(&compilador).output().unwrap();
    assert!(o.status.success(), "no se pudo construir pacto-rt para {destino} (¿rustup target add {destino}?): {}",
            String::from_utf8_lossy(&o.stderr));
    let p: &'static Path = Box::leak(carpeta.join(destino).join("release/libpacto_rt.a").into_boxed_path());
    hechas.push((destino, p));
    p
}

/// Los programas de los casos run (con check correcto).
fn programas_run() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(repo().join("compilador/oro/casos")).unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| std::fs::read_to_string(p.join("check/codigo")).unwrap_or_default().trim() == "0" && p.join("run").is_dir())
        .map(|p| p.file_name().unwrap().to_string_lossy().replace("__", "/"))
        .collect();
    v.sort();
    v
}

/// El IR de cada programa es válido para aarch64: clang lo compila a un objeto ARM64 (no necesita la libc ni qemu).
#[test]
fn aarch64_compila_a_objeto() {
    let dir = scratch();
    let mut mal = Vec::new();
    for programa in programas_run() {
        let ll = dir.join(format!("{}.aarch64.ll", programa.replace('/', "__")));
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", &programa, "--target", "aarch64", "--emit-llvm", "-o"]).arg(&ll)
            .current_dir(repo()).output().unwrap();
        if !o.status.success() {
            mal.push(format!("{programa}: {}", String::from_utf8_lossy(&o.stderr)));
            continue;
        }
        let obj = ll.with_extension("o");
        let c = Command::new("clang").args(["-O2", "-c", "--target=aarch64-unknown-linux-gnu", "-Wno-override-module"]).arg(&ll).arg("-o").arg(&obj)
            .output().expect("las pruebas de pacto build necesitan clang y no está");
        if !c.status.success() {
            mal.push(format!("{programa}: {}", String::from_utf8_lossy(&c.stderr)));
        }
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
}

/// La prueba de la Tarea 6 con `--target aarch64`, ejecutada con qemu. Necesita la libc de aarch64 y qemu-user:
/// si faltan, falla diciendo qué instalar (`cargo tareas probar` la salta).
#[test]
fn aarch64_da_lo_mismo() {
    let sysroot = Path::new("/usr/aarch64-linux-gnu");
    let qemu = Command::new("qemu-aarch64").arg("--version").output().is_ok();
    let mut falta = Vec::new();
    if !sysroot.join("lib").is_dir() {
        falta.push("la libc de aarch64 en /usr/aarch64-linux-gnu (sudo apt install gcc-aarch64-linux-gnu libc6-dev-arm64-cross)");
    }
    if !qemu {
        falta.push("qemu-aarch64 (sudo apt install qemu-user)");
    }
    assert!(falta.is_empty(), "para probar ARM64 falta: {}", falta.join("; "));
    // Un envoltorio que lanza el binario bajo qemu con la libc de aarch64.
    otro_destino_da_lo_mismo("aarch64", biblioteca_destino("aarch64-unknown-linux-gnu"), |bin| {
        format!("exec qemu-aarch64 -L {} {} \"$@\"", sysroot.display(), bin.display())
    });
}

/// Lo mismo con `--target wasm32-wasip1`, ejecutado en el WASI de node (`tests/wasi.mjs`). Necesita node 20 o más
/// (`PACTO_NODE`, el de `PATH` o el más nuevo de nvm) y el destino de Rust (`rustup target add wasm32-wasip1`), que
/// trae la libc de WASI.
#[test]
fn wasm_da_lo_mismo() {
    let node = node().expect("para probar WASM falta node 20 o más (en PATH, en nvm o en PACTO_NODE)");
    let mjs = repo().join("compilador/pacto/tests/wasi.mjs");
    otro_destino_da_lo_mismo("wasm32-wasip1", biblioteca_destino("wasm32-wasip1"), |bin| {
        format!("exec {} --no-warnings {} {} \"$@\"", node.display(), mjs.display(), bin.display())
    });
}

/// Los PowerPC: big-endian y sin variables por hilo, que van por r2, y en AmigaOS 4 y MorphOS ese registro es del sistema.
/// En el de Linux funcionarían, así que probar con `qemu-ppc` no lo ve.
#[test]
fn powerpc_sin_variables_por_hilo() {
    for destino in ["amigaos4", "morphos", "powerpc"] {
        let ll = std::env::temp_dir().join(format!("pacto-ppc-{}-{destino}.ll", std::process::id()));
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).current_dir(repo())
            .args(["build", "compilador/oro/par/basico.pacto", "--emit-llvm", "--target", destino, "-o"]).arg(&ll).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let s = std::fs::read_to_string(&ll).unwrap();
        let _ = std::fs::remove_file(&ll);
        assert!(s.contains("#par0") && !s.contains("thread_local"), "{destino}");
        assert!(s.contains("target datalayout = \"E-") && s.contains("target triple = \"powerpc-"), "{destino}");
    }
}

/// Lo mismo en el PowerPC de Linux, con `rt/ppc/apoyo.c`: el orden de los bytes y la biblioteca de C que usan AmigaOS 4 y MorphOS.
/// Solo si `PACTO_GCC_PPC` dice un gcc de PowerPC para Linux; necesita `qemu-ppc`.
#[test]
fn powerpc_da_lo_mismo() {
    if std::env::var_os("PACTO_GCC_PPC").is_none() {
        eprintln!("sin PACTO_GCC_PPC: no se prueba el PowerPC");
        return;
    }
    otro_destino_da_lo_mismo("powerpc", Path::new(""), |bin| format!("exec qemu-ppc -cpu 440epb {} \"$@\"", bin.display()));
}

/// node: `PACTO_NODE`, el de `PATH` o el más nuevo de `~/.nvm`.
fn node() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PACTO_NODE") {
        return Some(PathBuf::from(p));
    }
    if Command::new("node").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return Some(PathBuf::from("node"));
    }
    let nvm = Path::new(&std::env::var("HOME").ok()?).join(".nvm/versions/node");
    let mut vs: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(nvm).ok()?.flatten()
        .map(|e| (e.file_name().to_string_lossy().trim_start_matches('v').split('.').filter_map(|n| n.parse().ok()).collect(), e.path().join("bin/node")))
        .filter(|(_, p)| p.is_file()).collect();
    vs.sort();
    vs.pop().map(|(_, p)| p)
}

/// Compila cada programa de los oros (y los de `flotante`, `vistas` y `arrays`) para `destino` y comprueba que da
/// lo mismo que el intérprete. `lanzar(bin)` es la línea de shell que ejecuta el binario con sus argumentos.
fn otro_destino_da_lo_mismo(destino: &str, rt: &Path, lanzar: impl Fn(&Path) -> String) {
    let f14 = raiz_f14(destino);
    let dir = scratch();
    let compilar = |programa: &str| {
        let bin = dir.join(format!("{}.{destino}", programa.replace('/', "__")));
        let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["build", programa, "--target", destino, "-o"]).arg(&bin)
            .env("PACTO_RT", rt).current_dir(repo()).output().unwrap();
        assert!(o.status.success(), "pacto build --target {destino} {programa}: {}", String::from_utf8_lossy(&o.stderr));
        let envoltorio = bin.with_extension("sh");
        std::fs::write(&envoltorio, format!("#!/bin/sh\n{}\n", lanzar(&bin))).unwrap();
        std::fs::set_permissions(&envoltorio, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        (envoltorio, String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let mut distintos = Vec::new();
    for programa in programas_run() {
        let (envoltorio, avisos) = compilar(&programa);
        for o in ["run", "run_stdin", "run_deny"] {
            let caso = repo().join("compilador/oro/casos").join(programa.replace('/', "__")).join(o);
            let cabeza = format!("{programa} ({o})");
            // En WASM y en PowerPC caben menos llamadas anidadas: lo mira más abajo `oro/par/honda.pacto`.
            if programa == "fallos/f15_recursion_sin_fin.pacto" && (destino.starts_with("wasm") || destino == "powerpc") {
                continue;
            }
            // `apoyo.c` no puede ver que un enlace lleva fuera: está dicho en `docs/destino-powerpc.md`.
            if programa == "fallos/f14_enlace_hacia_fuera.pacto" && destino == "powerpc" {
                continue;
            }
            if !caso.is_dir() || DISTINTOS_A_PROPOSITO.iter().any(|(c, _)| *c == cabeza) {
                continue;
            }
            if let Some(d) = como_el_caso(&caso, &envoltorio, &avisos, Some(&f14)) {
                distintos.push(d);
            }
        }
    }
    // Los decimales (F3.2), las vistas (F3.3), los arrays (F3.4), los módulos (F5) y los genéricos (F8), contra su `.esperado`: IEEE 754 sin `fast-math` da lo mismo en todos.
    let mut flot: Vec<String> = ["flotante", "vistas", "arrays", "bits", "modulos", "par", "genericos", "abrir", "bucles", "saca", "textos", "salida", "grandes", "http", "listas", "casos-juntos", "condiciones", "constantes", "valores"].iter()
        .flat_map(|d| std::fs::read_dir(repo().join("compilador/oro").join(d)).unwrap())
        .map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "pacto"))
        .map(|p| p.strip_prefix(repo()).unwrap().to_str().unwrap().to_string()).collect();
    flot.sort();
    for programa in flot {
        let (envoltorio, _) = compilar(&programa);
        let o = ejecutar(&envoltorio, &[], b"", &[]);
        let (out, mut err, codigo) = esperado(&repo().join(programa.replace(".pacto", ".esperado")));
        if destino.starts_with("wasm") || destino == "powerpc" {
            err = err.replace("10000 llamadas", "2000 llamadas");
        }
        // Las letras griegas no cambian a minúsculas con `apoyo.c`: solo las de ASCII y las latinas.
        let out = if destino == "powerpc" { out.replace("οδος áéí i\u{307}", "ΟΔΟΣ áéí İ") } else { out };
        if String::from_utf8_lossy(&o.stdout) != out || String::from_utf8_lossy(&o.stderr) != err || o.status.code() != Some(codigo) {
            distintos.push(format!("{programa}: {}{}{:?}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr), o.status.code()));
        }
    }
    assert!(distintos.is_empty(), "{} casos distintos en {destino}:\n{}", distintos.len(), distintos.join("\n"));
}

/// Lo compilado con las comprobaciones demostradas quitadas da lo mismo que el intérprete, también la trampa del
/// índice que no se puede demostrar.
#[test]
fn demostrado_da_lo_mismo() {
    let bin = compilar("compilador/oro/nativo/demostrar.pacto");
    let o = ejecutar(&bin, &[], b"", &[]);
    let (out, err, codigo) = esperado(&repo().join("compilador/oro/nativo/demostrar.esperado"));
    assert_eq!(String::from_utf8_lossy(&o.stdout), out);
    assert_eq!(String::from_utf8_lossy(&o.stderr), err);
    assert_eq!(o.status.code(), Some(codigo));
}

/// `modelo --comprobaciones` cuenta las quitadas y dice dónde quedan; sin la opción, el modelo no cambia.
#[test]
fn modelo_cuenta_comprobaciones() {
    let programa = "compilador/oro/nativo/demostrar.pacto";
    let o = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["modelo", programa, "--comprobaciones"]).current_dir(repo()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let c = &v["comprobaciones"];
    assert!(c["quitadas"].as_u64().unwrap() >= 1, "{c}");
    let quedan = c["quedan"].as_array().unwrap();
    assert!(
        quedan.iter().any(|q| q["tipo"] == "indice" && q["funcion"] == "uno_de_mas" && q["linea"] == 19 && q["columna"] == 15),
        "{c}"
    );
    assert!(!quedan.iter().any(|q| q["tipo"] == "indice" && q["funcion"] == "suma"), "{c}");
    let sin = Command::new(env!("CARGO_BIN_EXE_pacto")).args(["modelo", programa]).current_dir(repo()).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&sin.stdout).unwrap();
    assert!(v.get("comprobaciones").is_none());
}
