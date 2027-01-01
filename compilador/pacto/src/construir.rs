//! `pacto build`: comprueba, tipa, baja a la MIR, escribe LLVM IR y lo compila con `clang -O2` enlazando
//! `libpacto_rt.a`. El ejecutable acepta `--root`, `--deny` y `--allow` como `pacto run`.

use crate::{biblioteca as bib, frente, salida, Frente, Lanzamiento};
use pacto_llvm::Destino;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Dónde está `libpacto_rt.a` para este destino: `PACTO_RT`, o el primero de `candidatos` que exista, o None.
pub fn biblioteca(destino: Destino) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PACTO_RT") {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    candidatos(exe.parent()?, destino).into_iter().find(|p| p.is_file())
}

/// Dónde buscar `libpacto_rt.a` desde la carpeta `dir` del binario `pacto`, en orden. Para el nativo, junto al binario
/// y en la carpeta `release` hermana (lo que deja `cargo build --release -p pacto-rt`, también para el `pacto` de
/// depuración); para cualquier destino, en `target/<triple>/release`.
fn candidatos(dir: &Path, destino: Destino) -> Vec<PathBuf> {
    let triple = destino.de_cargo();
    let mut cand = Vec::new();
    if destino == Destino::nativo() {
        cand.push(dir.join("libpacto_rt.a"));
        cand.push(dir.join("../release/libpacto_rt.a"));
    }
    cand.push(dir.join("..").join(triple).join("release/libpacto_rt.a"));
    cand.push(dir.join("../../target").join(triple).join("release/libpacto_rt.a"));
    cand
}

/// El nombre de la carpeta de la libc cruzada en Debian y Ubuntu (`/usr/<esto>`).
pub fn sysroot_gnu(destino: Destino) -> &'static str {
    match destino {
        Destino::Aarch64 => "aarch64-linux-gnu",
        Destino::X86_64 => "x86_64-linux-gnu",
        Destino::Wasm32 => "wasm32-wasip1",
        Destino::AmigaOs4 | Destino::MorphOs | Destino::PpcLinux => "powerpc-linux-gnu",
    }
}

/// El apoyo en C de los PowerPC, que Rust no conoce.
pub const APOYO_PPC: &str = include_str!("../../rt/ppc/apoyo.c");

/// El gcc de cada PowerPC, que enlaza y pone su libc: `PACTO_GCC_PPC` (puede llevar palabras delante, como `podman run …`)
/// o el de siempre, y sus opciones.
fn gcc_ppc(destino: Destino) -> (String, &'static [&'static str]) {
    let (nombre, opciones): (_, &[&str]) = match destino {
        Destino::AmigaOs4 => ("ppc-amigaos-gcc", &["-mcrt=newlib"]),
        // Su enlazador pide la marca de su SDK en cada objeto, y el de LLVM no la lleva. No usa nada de sus cabeceras.
        Destino::MorphOs => ("ppc-morphos-gcc", &["-noixemul", "-Wl,--allow-mixed-sdkid"]),
        _ => ("powerpc-linux-gnu-gcc", &["-static"]),
    };
    (std::env::var("PACTO_GCC_PPC").unwrap_or_else(|_| nombre.to_string()), opciones)
}

/// AmigaOS 4, MorphOS y Linux en PowerPC: `clang` da el objeto y el gcc de ese sistema compila el apoyo y enlaza. Lo de en
/// medio se queda en una carpeta al lado de la salida (así la ve un gcc que esté en un contenedor), que se borra al acabar.
fn enlaza_ppc(path: &str, ll: String, salida_a: &Path, destino: Destino, enlace: &bib::Enlace) -> Result<(), u8> {
    struct Carpeta(PathBuf);
    impl Drop for Carpeta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let mut nombre = salida_a.file_name().unwrap_or_default().to_os_string();
    nombre.push(format!(".pacto-{}", std::process::id()));
    let dir = Carpeta(salida_a.with_file_name(nombre));
    let (objeto, apoyo) = (dir.0.join("programa.o"), dir.0.join("apoyo.c"));
    if let Err(e) = std::fs::create_dir(&dir.0).and_then(|()| std::fs::write(&apoyo, APOYO_PPC)) {
        eprintln!("no puedo escribir en {}: {e}", dir.0.display());
        return Err(1);
    }
    let hazlo = |quien: &str, r: std::io::Result<std::process::Output>| match r {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            eprintln!("{quien} no pudo compilar {path}:\n{}", String::from_utf8_lossy(&o.stderr));
            Err(1)
        }
        Err(e) => {
            eprintln!("no puedo lanzar {quien}: {e}");
            Err(2)
        }
    };
    // -fno-pic: MorphOS carga cada sección por su lado, y el código que las busca por su distancia lee donde no es.
    let mut cmd = Command::new("clang");
    cmd.arg("-O2").arg(format!("--target={}", destino.triple())).args(["-mcpu=ppc", "-fno-pic", "-fno-pie", "-Wno-override-module", "-c", "-x", "ir", "-", "-o"]).arg(&objeto);
    if let Ok(extra) = std::env::var("PACTO_CLANG") {
        cmd.args(extra.split_whitespace());
    }
    hazlo("clang", con_entrada(cmd, ll))?;
    let (gcc, opciones) = gcc_ppc(destino);
    let mut palabras = gcc.split_whitespace();
    let mut cmd = Command::new(palabras.next().unwrap_or_default());
    // -ffp-contract=off: sin él, gcc suma y multiplica de una vez, sin redondear en medio, y no da lo mismo.
    cmd.args(palabras).args(opciones).args(["-std=gnu17", "-O2", "-ffp-contract=off"]).arg(&objeto).arg(&apoyo);
    cmd.args(&enlace.cflags).args(&enlace.trozos).arg("-o").arg(salida_a).args(&enlace.libs).arg("-lm");
    hazlo(&gcc, cmd.output())
}

/// La libc de WASI: `PACTO_WASI_SYSROOT` (un sysroot de wasi-sdk o de wasi-libc), la del sistema si está, o la
/// que trae el destino `wasm32-wasip1` de Rust (`rustup target add wasm32-wasip1`). Devuelve la carpeta donde están
/// `crt1-command.o` y `libc.a`.
fn libc_wasi() -> Option<PathBuf> {
    let en = |raiz: PathBuf| [raiz.join("lib/wasm32-wasip1"), raiz.join("lib/wasm32-wasi"), raiz.clone()]
        .into_iter().find(|d| d.join("crt1-command.o").is_file() && d.join("libc.a").is_file());
    if let Some(p) = std::env::var_os("PACTO_WASI_SYSROOT") {
        return en(PathBuf::from(p));
    }
    if let Some(d) = en(PathBuf::from("/usr/share/wasi-sysroot")) {
        return Some(d);
    }
    let o = Command::new("rustc").args(["--print", "target-libdir", "--target", "wasm32-wasip1"]).output().ok()?;
    en(PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()).join("self-contained"))
}

pub fn build(argv: &[String]) -> ExitCode {
    let Some(path) = argv.get(1) else {
        eprintln!("{}", crate::USO);
        return ExitCode::from(2);
    };
    let (mut salida_a, mut destino, mut que, mut deprisa) = (None, Destino::nativo(), Que::Programa, false);
    let mut i = 2;
    while i < argv.len() {
        match argv[i].as_str() {
            "-o" => {
                salida_a = argv.get(i + 1).cloned();
                i += 2;
            }
            "--target" => {
                let n = argv.get(i + 1).cloned().unwrap_or_default();
                let Some(d) = Destino::de_nombre(&n) else {
                    eprintln!("destino desconocido '{n}': usa x86_64, aarch64, wasm32-wasip1, amigaos4, morphos o powerpc");
                    return ExitCode::from(2);
                };
                destino = d;
                i += 2;
            }
            "--emit-llvm" => {
                que = Que::Llvm;
                i += 1;
            }
            "--deprisa" => {
                deprisa = true;
                i += 1;
            }
            otro => {
                eprintln!("opción desconocida '{otro}'\n{}", crate::USO);
                return ExitCode::from(2);
            }
        }
    }
    let fuente = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("no puedo leer {path}: {e}");
            return ExitCode::from(1);
        }
    };
    let f = frente(path, fuente);
    if !f.errores.is_empty() {
        salida::informe(&f.ficheros, &f.errores, &f.avisos, false, None);
        return ExitCode::from(1);
    }
    // Los avisos, como los escribe `pacto run` antes de ejecutar: aquí, al compilar.
    if !f.avisos.is_empty() {
        salida::informe(&f.ficheros, &[], &f.avisos, false, None);
    }
    if deprisa && que == Que::Programa {
        que = Que::Deprisa;
    }
    let base = Path::new(path).with_extension("");
    let salida_a = salida_a.map(PathBuf::from).unwrap_or_else(|| if que == Que::Llvm { base.with_extension("ll") } else { base });
    match compilar(&f, path, &salida_a, destino, que) {
        Ok(()) => ExitCode::SUCCESS,
        Err(c) => ExitCode::from(c),
    }
}

/// ¿Llama el programa a código de fuera (F7)? Entonces no se interpreta.
pub fn con_extern(p: &pacto_sintaxis::ast::Programa) -> bool {
    use pacto_sintaxis::ast::Item;
    p.items.iter().any(|i| matches!(i, Item::Externa(_) | Item::Recurso(_)))
}

/// En WASM no hay procesos: no se puede compilar ni lanzar nada.
#[cfg(target_family = "wasm")]
pub fn compilar_y_ejecutar(_: impl FnOnce(&Path) -> Result<(), u8>, _: &Lanzamiento) -> u8 {
    eprintln!("este programa usa código de fuera y aquí no se puede compilar");
    2
}

/// `pacto run` de un programa con código de fuera: lo compila a un temporal y lo ejecuta. Con `limite`, lo para a
/// esos segundos con R0010, como el intérprete (sin la línea, que aquí no se sabe).
#[cfg(not(target_family = "wasm"))]
pub fn compilar_y_ejecutar(compila: impl FnOnce(&Path) -> Result<(), u8>, como: &Lanzamiento) -> u8 {
    let dir = std::env::temp_dir().join(format!("pacto-run-{}", std::process::id()));
    // La carpeta es nueva y solo de este usuario: nadie puede cambiar el programa entre compilarlo y lanzarlo.
    use std::os::unix::fs::DirBuilderExt;
    if let Err(e) = std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        eprintln!("no puedo crear {}: {e}", dir.display());
        return 2;
    }
    let bin = dir.join("programa");
    let r = compila(&bin).map_or_else(|c| c, |()| lanzar(&bin, como));
    let _ = std::fs::remove_file(&bin);
    let _ = std::fs::remove_dir(&dir);
    r
}

#[cfg(not(target_family = "wasm"))]
fn lanzar(bin: &Path, como: &Lanzamiento) -> u8 {
    let Lanzamiento { raiz, negar, conceder, limite, opciones, .. } = como;
    let mut c = Command::new(bin);
    c.args(["--root", raiz]);
    for n in negar {
        c.args(["--deny", n]);
    }
    for k in conceder {
        c.args(["--allow", k]);
    }
    c.arg("--").args(opciones);
    let mut h = match c.spawn() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("no puedo ejecutar el programa compilado: {e}");
            return 2;
        }
    };
    let fin = limite.map(|l| std::time::Instant::now() + std::time::Duration::from_secs_f64(l.clamp(0.0, 1e6)));
    loop {
        let r = if fin.is_some() { h.try_wait() } else { h.wait().map(Some) };
        match r {
            Ok(Some(s)) => {
                use std::os::unix::process::ExitStatusExt;
                if let Some(n) = s.signal() {
                    eprintln!("el programa murió con la señal {n}: un fallo así solo puede venir del código de fuera");
                    return 3;
                }
                return s.code().unwrap_or(3) as u8;
            }
            Ok(None) if fin.is_some_and(|f| std::time::Instant::now() >= f) => {
                let _ = h.kill();
                let _ = h.wait();
                eprintln!("ejecucion[R0010]: el programa pasó de {} segundos sin terminar", limite.unwrap_or(0.0));
                return 3;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
            Err(e) => {
                eprintln!("no puedo esperar al programa: {e}");
                return 2;
            }
        }
    }
}

/// Lanza `cmd` con `texto` por su entrada y espera su salida. Lo escribe otro hilo: con los dos llenos, clang esperando
/// a que se lean sus errores y nosotros a que lea el texto, no acabaría.
fn con_entrada(mut cmd: Command, texto: String) -> std::io::Result<std::process::Output> {
    use std::io::Write;
    use std::process::Stdio;
    let mut h = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut entrada = h.stdin.take().expect("la entrada es una tubería");
    // Si clang acaba antes de leerlo todo, la escritura falla, y su código de salida ya lo dice.
    let hilo = std::thread::spawn(move || drop(entrada.write_all(texto.as_bytes())));
    let r = h.wait_with_output();
    let _ = hilo.join();
    r
}

/// Qué se saca de un programa.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Que {
    /// Un ejecutable, optimizado entero.
    Programa,
    /// Un ejecutable compilado a trozos, varios a la vez: tarda mucho menos y va algo más lento.
    Deprisa,
    /// Lo que se le daría a LLVM.
    Llvm,
}

/// En cuántos trozos se compila deprisa un programa de `tam` bytes de LLVM IR: uno por núcleo, si cada uno lleva al menos
/// 1 MB (por debajo cuesta más repartir que compilar). `PACTO_TROZOS` dice otra cosa.
fn trozos(tam: usize) -> usize {
    match std::env::var("PACTO_TROZOS").ok().and_then(|n| n.parse().ok()) {
        Some(n) => n,
        None => std::thread::available_parallelism().map_or(1, |n| n.get()).min(tam >> 20),
    }
}

/// Una carpeta que se borra al acabar.
struct Carpeta(PathBuf);

impl Carpeta {
    /// Nueva y solo para este usuario: si ya hay algo con ese nombre, prueba con otro.
    fn nueva() -> std::io::Result<Carpeta> {
        let mut k = 0;
        loop {
            let c = std::env::temp_dir().join(format!("pacto-{}-{k}", std::process::id()));
            #[allow(unused_mut)]
            let mut hace = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut hace, 0o700);
            match hace.create(&c) {
                Ok(()) => return Ok(Carpeta(c)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && k < 1000 => k += 1,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// clang, con lo que hace falta para compilar LLVM IR para `destino`.
fn clang(destino: Destino) -> Command {
    let mut cmd = Command::new("clang");
    cmd.arg("-O2").arg(format!("--target={}", destino.triple())).arg("-Wno-override-module");
    cmd
}

/// Compila los trozos de `ll` a la vez. Lo compilado se queda en la memoria hasta que está todo: solo pisa el disco lo que
/// se tarda en enlazar.
fn a_trozos(ll: &str, cuantos: usize, destino: Destino) -> std::io::Result<Result<Carpeta, std::process::Output>> {
    let extra = std::env::var("PACTO_CLANG").unwrap_or_default();
    let hechos: Vec<_> = std::thread::scope(|s| {
        let hilos: Vec<_> = pacto_llvm::trozos::repartir(ll, cuantos)
            .into_iter()
            .map(|t| {
                let mut cmd = clang(destino);
                cmd.args(extra.split_whitespace()).args(["-c", "-x", "ir", "-", "-o", "-"]);
                s.spawn(move || con_entrada(cmd, t))
            })
            .collect();
        hilos.into_iter().map(|h| h.join().expect("lanzar clang no falla a medias")).collect()
    });
    let en = Carpeta::nueva()?;
    for (k, o) in hechos.into_iter().enumerate() {
        let o = o?;
        if !o.status.success() {
            return Ok(Err(o));
        }
        std::fs::write(en.0.join(format!("{k:03}.o")), o.stdout)?;
    }
    Ok(Ok(en))
}

/// Compila un programa ya comprobado (o escribe su LLVM IR). Err: el código de salida, con el fallo ya escrito.
pub fn compilar(f: &Frente, path: &str, salida_a: &Path, destino: Destino, que: Que) -> Result<(), u8> {
    let prog = f.prog.as_ref().expect("sin errores hay programa");
    let informe = |e: &[pacto_sintaxis::Diag]| salida::informe(&f.ficheros, e, &[], false, None);
    let tipado = f.tipado.as_ref().expect("sin errores hay tipos");
    if destino == Destino::Wasm32
        && let Some((lib, pos)) = bib::usadas(tipado).first()
    {
        informe(&[pacto_sintaxis::Diag::nuevo("E1306", "biblioteca_no_disponible",
            format!("'{}' es una biblioteca de C y no hay cómo enlazarla para {}", lib, destino.de_cargo()), *pos)]);
        return Err(1);
    }
    // Emitir el LLVM IR no enlaza nada: no hace falta tener las bibliotecas.
    let enlace = if que == Que::Llvm {
        bib::Enlace::default()
    } else {
        bib::preparar(tipado, &pacto_sintaxis::modulos::raiz_de(path, &prog.nombre), destino.es_ppc().then(|| destino.nombre())).map_err(|e| {
            informe(&e);
            1
        })?
    };
    let mut mir = pacto_mir::bajar(tipado);
    // Las comprobaciones que nunca fallan, fuera (el intérprete las sigue haciendo todas).
    pacto_mir::demostrar(&mut mir);
    pacto_mir::aprovechar(&mut mir);
    let otros: Vec<(String, String)> = f.ficheros[1..].iter().map(|x| (x.ruta.clone(), x.fuente.clone())).collect();
    let ll = pacto_llvm::generar(&mir, &f.fuente, path, &otros, destino);
    if que == Que::Llvm {
        return std::fs::write(salida_a, ll).map_err(|e| {
            eprintln!("no puedo escribir {}: {e}", salida_a.display());
            1
        });
    }
    if Command::new("clang").arg("--version").output().is_err() {
        eprintln!("pacto build necesita clang (con soporte para {}): instálalo y vuelve a probar", destino.triple());
        return Err(2);
    }
    if destino.es_ppc() {
        return enlaza_ppc(path, ll, salida_a, destino, &enlace);
    }
    let Some(rt) = biblioteca(destino) else {
        let t = if destino == Destino::nativo() { String::new() } else { format!(" --target {}", destino.de_cargo()) };
        eprintln!("no encuentro libpacto_rt.a para {}: constrúyela con 'cargo build --release -p pacto-rt{t}' (o indica su ruta en PACTO_RT)", destino.triple());
        return Err(2);
    };
    let falla = |e: std::io::Error| {
        eprintln!("no puedo lanzar clang: {e}");
        2
    };
    let no_pudo = |o: std::process::Output| {
        eprintln!("clang no pudo compilar {path}:\n{}", String::from_utf8_lossy(&o.stderr));
        1
    };
    let cuantos = if que == Que::Deprisa { trozos(ll.len()) } else { 1 };
    let mut cmd = clang(destino);
    // El LLVM IR va por la entrada de clang, sin fichero: son decenas de MB que se quedaban en /tmp si algo cortaba la
    // compilación.
    let (hechos, ll) = if cuantos < 2 {
        cmd.args(["-x", "ir", "-", "-x", "none"]);
        (None, ll)
    } else {
        (Some(a_trozos(&ll, cuantos, destino).map_err(falla)?.map_err(no_pudo)?), String::new())
    };
    if let Some(en) = &hechos {
        let mut suyos: Vec<_> = std::fs::read_dir(&en.0).map_err(falla)?.flatten().map(|x| x.path()).collect();
        suyos.sort();
        cmd.args(suyos);
    }
    cmd.arg(&rt).arg("-o").arg(salida_a);
    if destino == Destino::Wasm32 {
        // WASI: la libc va a mano (clang no sabe dónde está la de Rust) y sin las bibliotecas de clang: las
        // funciones de ayuda que pida LLVM (aritmética de 128 bits) las trae libpacto_rt.a. La pila, 8 MB,
        // debajo de todo lo demás: salirse de ella para el programa, y no escribe en sus datos. Sin la
        // información de depuración de la biblioteca estándar de Rust: 77 KB en vez de 2 MB.
        let Some(libc) = libc_wasi() else {
            eprintln!("para compilar para wasm32-wasip1 falta la libc de WASI: 'rustup target add wasm32-wasip1', el paquete wasi-libc o PACTO_WASI_SYSROOT");
            return Err(2);
        };
        cmd.args(["-nostdlib", "-Wl,-z,stack-size=8388608", "-Wl,--stack-first", "-Wl,--strip-debug"]).arg(libc.join("crt1-command.o")).arg(libc.join("libc.a"));
    } else if destino != Destino::nativo() {
        // Compilación cruzada: la libc del destino y lld, que enlaza para cualquier arquitectura. Con los paquetes
        // de Debian/Ubuntu, clang encuentra solo la libc (/usr/<triple>) y el GCC cruzado (/usr/lib/gcc-cross);
        // con --sysroot dejaría de ver el segundo (crtbeginS.o, libgcc). PACTO_SYSROOT es para otra libc.
        let propio = std::env::var("PACTO_SYSROOT").ok();
        let sysroot = propio.clone().unwrap_or_else(|| format!("/usr/{}", sysroot_gnu(destino)));
        if !Path::new(&sysroot).is_dir() {
            let paquete = match destino {
                Destino::Aarch64 => "gcc-aarch64-linux-gnu libc6-dev-arm64-cross",
                Destino::X86_64 => "gcc-x86-64-linux-gnu libc6-dev-amd64-cross",
                _ => unreachable!(),
            };
            eprintln!("para compilar para {} falta su libc en {sysroot}: instala {paquete} (o indica otra en PACTO_SYSROOT)", destino.triple());
            return Err(2);
        }
        if propio.is_some() {
            cmd.arg(format!("--sysroot={sysroot}"));
        }
        cmd.arg("-fuse-ld=lld");
    }
    if let Ok(extra) = std::env::var("PACTO_CLANG") {
        cmd.args(extra.split_whitespace());
    }
    // Lo de fuera: los trozos en C se compilan con el programa y las bibliotecas van al final.
    cmd.args(&enlace.cflags).args(&enlace.trozos).args(&enlace.libs);
    if destino != Destino::Wasm32 {
        cmd.args(["-lm", "-ldl", "-lpthread"]);
    }
    match con_entrada(cmd, ll) {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(no_pudo(o)),
        Err(e) => Err(falla(e)),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn otro(d: Destino) -> Destino {
        if d == Destino::Aarch64 { Destino::X86_64 } else { Destino::Aarch64 }
    }

    #[test]
    fn desde_debug_busca_en_release_para_el_nativo() {
        // `cargo build --release -p pacto-rt` deja la biblioteca en target/release/: el pacto de depuración
        // (target/debug/pacto) tiene que mirar ahí, justo después de junto a sí mismo.
        let dir = Path::new("/x/target/debug");
        let nativo = candidatos(dir, Destino::nativo());
        let release = dir.join("../release/libpacto_rt.a");
        assert_eq!(nativo[0], dir.join("libpacto_rt.a"));
        assert_eq!(nativo[1], release, "{nativo:?}");
        // Para otra arquitectura no vale la del nativo.
        let cruzado = candidatos(dir, otro(Destino::nativo()));
        assert!(!cruzado.contains(&release), "{cruzado:?}");
        assert!(!cruzado.contains(&dir.join("libpacto_rt.a")), "{cruzado:?}");
    }
}
