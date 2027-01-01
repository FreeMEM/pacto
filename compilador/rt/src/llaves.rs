//! Las llaves sobre el sistema. Las de disco son el descriptor de su carpeta, y cada ruta se abre con
//! `openat2(carpeta, ruta, RESOLVE_BENEATH)`: el núcleo rechaza (`EXDEV`) lo que sale de la carpeta, también por un
//! enlace, sin la carrera entre resolver y abrir que tiene el intérprete (en WASI, recorriendo la ruta a mano). Una carpeta que no existe (un `restrict`
//! hacia algo que aún no está) es el descriptor `NO_EXISTE`: todo lo de dentro da `NotFound`.

use crate::{trampa, Lista, Texto};
use pacto_sintaxis::proceso::{self, Fin};
use pacto_sintaxis::red::{self, EnMarcha, Suceso};
use std::io::{BufRead, Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const NO_EXISTE: i32 = -2;

/// Resultado de una operación de disco: 0 Ok, 1 NotFound, 2 Denied, 3 Invalid (con su mensaje).
pub const OK: i32 = 0;
pub const NOT_FOUND: i32 = 1;
pub const DENIED: i32 = 2;
pub const INVALID: i32 = 3;
/// Solo al lanzar un programa: acabó con un código que no es 0.
pub const FAILED: i32 = 4;
/// En la red, 1 es que la puerta está en uso, y 4, que la conexión se cerró.
pub const IN_USE: i32 = 1;
pub const CLOSED: i32 = 4;

/// Con qué se abre una carpeta sin leerla (para `restrict` y la raíz). WASI no tiene `O_PATH`.
#[cfg(not(target_os = "wasi"))]
const O_CARPETA: i32 = libc::O_PATH | libc::O_CLOEXEC;
#[cfg(target_os = "wasi")]
const O_CARPETA: i32 = libc::O_RDONLY;

/// Abre `ruta` dentro de la carpeta `fd`: el descriptor o el errno (`EXDEV` si sale). En Linux, `openat2` con
/// `RESOLVE_BENEATH`.
#[cfg(not(target_os = "wasi"))]
fn abrir_dentro(fd: i32, c: &std::ffi::CStr, flags: i32, mode: u32) -> Result<i32, i32> {
    #[repr(C)]
    struct OpenHow {
        flags: u64,
        mode: u64,
        resolve: u64,
    }
    const RESOLVE_BENEATH: u64 = 0x08;
    let how = OpenHow { flags: (flags | libc::O_CLOEXEC) as u64, mode: mode as u64, resolve: RESOLVE_BENEATH };
    let r = unsafe { libc::syscall(libc::SYS_openat2, fd, c.as_ptr(), &how as *const OpenHow, std::mem::size_of::<OpenHow>()) };
    if r < 0 { Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)) } else { Ok(r as i32) }
}

/// En WASI no basta con el propio WASI: el de node, por ejemplo, sigue un enlace que lleva fuera de la carpeta, aun
/// con `O_NOFOLLOW`. Así que la ruta se recorre aquí, nombre a nombre desde la carpeta anterior: `..` vuelve a la de
/// antes y nunca por encima de `fd`; un enlace se lee y se sigue a mano; lo demás se abre y se comprueba que lo
/// abierto es lo que había con ese nombre (mismo inodo y no un enlace), por si cambió entre mirarlo y abrirlo. Una
/// ruta absoluta, o un enlace a una, sale.
#[cfg(target_os = "wasi")]
fn abrir_dentro(fd: i32, c: &std::ffi::CStr, flags: i32, mode: u32) -> Result<i32, i32> {
    use std::collections::VecDeque;
    let ruta = c.to_str().map_err(|_| libc::EINVAL)?;
    if ruta.starts_with('/') {
        return Err(libc::EXDEV);
    }
    let trozos = |r: &str| r.split('/').filter(|p| !p.is_empty() && *p != ".").map(String::from).collect::<Vec<_>>();
    let mut pend: VecDeque<String> = trozos(ruta).into();
    // pila[0] es la carpeta de la llave (no se cierra); las demás, las carpetas abiertas por el camino.
    let mut pila: Vec<i32> = vec![fd];
    let mut saltos = 0;
    let r = loop {
        let cur = *pila.last().unwrap();
        let Some(nombre) = pend.pop_front() else {
            break abrir_uno(cur, ".", flags, mode);
        };
        if nombre == ".." {
            if pila.len() == 1 {
                break Err(libc::EXDEV);
            }
            unsafe { libc::close(pila.pop().unwrap()) };
            continue;
        }
        if let Some(destino) = leer_enlace(cur, &nombre) {
            saltos += 1;
            if saltos > 40 {
                break Err(libc::ELOOP);
            }
            if destino.starts_with('/') {
                break Err(libc::EXDEV);
            }
            for t in trozos(&destino).into_iter().rev() {
                pend.push_front(t);
            }
            continue;
        }
        let ultimo = pend.is_empty();
        let fl = if ultimo { flags | libc::O_NOFOLLOW } else { libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW };
        match abrir_uno(cur, &nombre, fl, mode) {
            Ok(n) if !es_lo_mismo(n, cur, &nombre) => {
                unsafe { libc::close(n) };
                break Err(libc::EXDEV);
            }
            Ok(n) if ultimo => break Ok(n),
            Ok(n) => pila.push(n),
            Err(e) => break Err(e),
        }
    };
    for &d in &pila[1..] {
        unsafe { libc::close(d) };
    }
    r
}

/// `openat` de un solo nombre (o "."), con los errores de salir de la carpeta como `EXDEV`.
#[cfg(target_os = "wasi")]
fn abrir_uno(fd: i32, nombre: &str, flags: i32, mode: u32) -> Result<i32, i32> {
    let c = std::ffi::CString::new(nombre).map_err(|_| libc::EINVAL)?;
    let r = unsafe { libc::openat(fd, c.as_ptr(), flags, mode) };
    if r >= 0 {
        return Ok(r);
    }
    let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO);
    Err(if e == libc::ENOTCAPABLE || e == libc::EPERM { libc::EXDEV } else { e })
}

/// ¿Es `abierto` lo que hay ahora con `nombre` en `fd`, y no un enlace?
#[cfg(target_os = "wasi")]
fn es_lo_mismo(abierto: i32, fd: i32, nombre: &str) -> bool {
    let Ok(c) = std::ffi::CString::new(nombre) else { return false };
    let (mut a, mut b) = unsafe { (std::mem::zeroed::<libc::stat>(), std::mem::zeroed::<libc::stat>()) };
    let visto = unsafe { libc::fstat(abierto, &mut a) == 0 && libc::fstatat(fd, c.as_ptr(), &mut b, libc::AT_SYMLINK_NOFOLLOW) == 0 };
    visto
        && (b.st_mode & libc::S_IFMT) != libc::S_IFLNK
        && a.st_dev == b.st_dev
        && a.st_ino == b.st_ino
}

/// El destino de `nombre` dentro de `fd` si es un enlace.
#[cfg(target_os = "wasi")]
fn leer_enlace(fd: i32, nombre: &str) -> Option<String> {
    let c = std::ffi::CString::new(nombre).ok()?;
    let mut b = vec![0u8; 4096];
    let n = unsafe { libc::readlinkat(fd, c.as_ptr(), b.as_mut_ptr() as *mut libc::c_char, b.len()) };
    if n < 0 {
        return None;
    }
    b.truncate(n as usize);
    String::from_utf8(b).ok()
}

enum Fallo {
    Errno(i32),
    Otro(String),
}

/// `strerror` sin el "(os error N)" que añade Rust, como el intérprete.
fn strerror(n: i32) -> String {
    let s = std::io::Error::from_raw_os_error(n).to_string();
    match s.rfind(" (os error") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

fn abrir(fd: i32, ruta: &str, flags: i32, mode: u32) -> Result<OwnedFd, Fallo> {
    if ruta.contains('\0') {
        return Err(Fallo::Otro("file name contained an unexpected NUL byte".into()));
    }
    if fd == NO_EXISTE {
        let sale = ruta.starts_with('/') || ruta.split('/').any(|c| c == "..");
        return Err(Fallo::Errno(if sale { libc::EXDEV } else { libc::ENOENT }));
    }
    let ruta = if ruta.is_empty() { "." } else { ruta };
    let c = std::ffi::CString::new(ruta).expect("sin NUL");
    let r = abrir_dentro(fd, &c, flags, mode).map_err(Fallo::Errno)?;
    Ok(unsafe { OwnedFd::from_raw_fd(r) })
}

/// La clase de un fallo y su mensaje (para `Invalid`).
fn clase(f: Fallo) -> (i32, String) {
    match f {
        Fallo::Errno(libc::EXDEV) => (DENIED, String::new()),
        Fallo::Errno(libc::ENOENT) => (NOT_FOUND, String::new()),
        Fallo::Errno(n) => (INVALID, strerror(n)),
        Fallo::Otro(m) => (INVALID, m),
    }
}

fn fallo(f: Fallo, err: *mut Texto) -> i32 {
    let (c, m) = clase(f);
    if c == INVALID {
        unsafe { err.write(Texto::de(m.as_bytes())) };
    }
    c
}

fn io(e: std::io::Error) -> Fallo {
    match e.raw_os_error() {
        Some(n) => Fallo::Errno(n),
        None => Fallo::Otro(e.to_string()),
    }
}

/// Abre la carpeta raíz de las llaves de disco (o `NO_EXISTE`).
pub fn abrir_carpeta(ruta: &str) -> i32 {
    let Ok(c) = std::ffi::CString::new(ruta) else { return NO_EXISTE };
    let r = unsafe { libc::open(c.as_ptr(), O_CARPETA) };
    if r < 0 { NO_EXISTE } else { r }
}

/// `restrict`: el descriptor de una carpeta de dentro, o `Err("R0007")` si sale.
pub fn restringir(fd: i32, ruta: &str) -> Result<i32, &'static str> {
    match abrir(fd, ruta, O_CARPETA, 0) {
        Ok(f) => Ok(std::os::fd::IntoRawFd::into_raw_fd(f)),
        Err(Fallo::Errno(libc::EXDEV)) => Err("R0007"),
        Err(_) => Ok(NO_EXISTE),
    }
}

/// # Safety
/// `ruta` válido; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_restrict(fd: i32, ruta: *const Texto, linea: u32, col: u32, f: *const u8, fl: u64) -> i32 {
    match restringir(fd, unsafe { (*ruta).como_str() }) {
        Ok(n) => n,
        Err(c) => trampa::trampa(c, "restrict no puede salir de la carpeta de la llave", linea, col, unsafe { crate::cad(f, fl) }),
    }
}

/// `read_text`: el texto (con los saltos de línea universales de Python) en `out`, o el fallo.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_read_text(fd: i32, ruta: *const Texto, out: *mut Texto, err: *mut Texto) -> i32 {
    match abrir(fd, unsafe { (*ruta).como_str() }, libc::O_RDONLY, 0).and_then(|f| leer_texto(std::fs::File::from(f))) {
        Ok(t) => {
            unsafe { out.write(t) };
            OK
        }
        Err(e) => fallo(e, err),
    }
}

/// `read_bytes`: los bytes del fichero, tal cual, en una `List[U8]`.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_read_bytes(fd: i32, ruta: *const Texto, out: *mut Lista, err: *mut Texto) -> i32 {
    match abrir(fd, unsafe { (*ruta).como_str() }, libc::O_RDONLY, 0).and_then(|f| leer_todo(std::fs::File::from(f))) {
        Ok(t) => {
            unsafe { out.write(Lista { ptr: t.ptr, len: t.len, cap: t.cap }) };
            OK
        }
        Err(e) => fallo(e, err),
    }
}

/// Lee el fichero entero directamente en la memoria del texto (sin copiarlo de un búfer intermedio).
fn leer_todo(mut f: std::fs::File) -> Result<Texto, Fallo> {
    // Un byte de más para que la lectura que ve el final no tenga que crecer.
    // Una carpeta es "Is a directory" (Linux lo dice al leer; WASI diría "Bad file descriptor").
    if f.metadata().is_ok_and(|m| m.is_dir()) {
        return Err(Fallo::Errno(libc::EISDIR));
    }
    let tam = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
    let mut t = Texto { ptr: crate::pacto_reserva(tam as u64 + 1), len: 0, cap: tam as u64 + 1 };
    loop {
        if t.len == t.cap {
            let cap = t.cap * 2;
            let q = crate::pacto_reserva(cap);
            unsafe {
                std::ptr::copy_nonoverlapping(t.ptr, q, t.len as usize);
                crate::pacto_libera(t.ptr);
            }
            t.ptr = q;
            t.cap = cap;
        }
        let libre = unsafe { std::slice::from_raw_parts_mut(t.ptr.add(t.len as usize), (t.cap - t.len) as usize) };
        match f.read(libre) {
            Ok(0) => break,
            Ok(n) => t.len += n as u64,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                unsafe { crate::pacto_texto_libera(&t) };
                return Err(io(e));
            }
        }
    }
    if t.len == 0 {
        unsafe { crate::pacto_texto_libera(&t) };
        return Ok(Texto::VACIO);
    }
    Ok(t)
}

/// Lee el fichero, comprueba que es UTF-8 y aplica los saltos de línea universales de Python (`\r\n` y `\r` pasan
/// a `\n`).
fn leer_texto(f: std::fs::File) -> Result<Texto, Fallo> {
    let t = leer_todo(f)?;
    if let Err(e) = std::str::from_utf8(unsafe { t.bytes() }) {
        unsafe { crate::pacto_texto_libera(&t) };
        return Err(Fallo::Otro(e.to_string()));
    }
    // Casi ningún fichero trae '\r': entonces no hay nada que cambiar.
    if unsafe { t.bytes() }.contains(&b'\r') {
        let s = unsafe { t.como_str() }.replace("\r\n", "\n").replace('\r', "\n");
        unsafe { crate::pacto_texto_libera(&t) };
        return Ok(Texto::de(s.as_bytes()));
    }
    Ok(t)
}

/// `write_text`.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_write_text(fd: i32, ruta: *const Texto, contenido: *const Texto, err: *mut Texto) -> i32 {
    let r = abrir(fd, unsafe { (*ruta).como_str() }, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o666)
        .and_then(|f| std::fs::File::from(f).write_all(unsafe { (*contenido).bytes() }).map_err(io));
    match r {
        Ok(()) => OK,
        Err(e) => fallo(e, err),
    }
}

/// `list`: los nombres de la carpeta, ordenados.
///
/// # Safety
/// Punteros válidos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_list(fd: i32, ruta: *const Texto, out: *mut Lista, err: *mut Texto) -> i32 {
    let f = match abrir(fd, unsafe { (*ruta).como_str() }, libc::O_RDONLY | libc::O_DIRECTORY, 0) {
        Ok(f) => f,
        Err(e) => return fallo(e, err),
    };
    let d = unsafe { libc::fdopendir(std::os::fd::IntoRawFd::into_raw_fd(f)) };
    if d.is_null() {
        return fallo(Fallo::Errno(std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)), err);
    }
    let mut v = Vec::new();
    loop {
        let e = unsafe { libc::readdir(d) };
        if e.is_null() {
            break;
        }
        let n = unsafe { std::ffi::CStr::from_ptr((*e).d_name.as_ptr()) }.to_string_lossy().into_owned();
        if n != "." && n != ".." {
            v.push(n);
        }
    }
    unsafe { libc::closedir(d) };
    v.sort();
    unsafe { out.write(Lista::de_textos(v.iter().map(|s| Texto::de(s.as_bytes())).collect())) };
    OK
}

/// `print`: el texto y un salto de línea.
///
/// # Safety
/// `t` válido.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_print(t: *const Texto) {
    trampa::escribe(unsafe { (*t).bytes() });
    trampa::escribe(b"\n");
}

/// `print` de un entero, sin reservar memoria: lo escribe desde la pila.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_print_entero(v: i64, sin_signo: i32) {
    let mut b = [0u8; 24];
    let mut c = std::io::Cursor::new(&mut b[..]);
    let _ = if sin_signo != 0 { writeln!(c, "{}", v as u64) } else { writeln!(c, "{v}") };
    let n = c.position() as usize;
    trampa::escribe(&b[..n]);
}

/// `print` de un decimal, como `pacto_texto_empuja_flotante`, sin reservar memoria.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_print_flotante(x: f64, bits: i32) {
    let mut b = [0u8; 64];
    let mut c = std::io::Cursor::new(&mut b[..]);
    let _ = if bits == 32 { writeln!(c, "{:?}", x as f32) } else { writeln!(c, "{x:?}") };
    let n = c.position() as usize;
    trampa::escribe(&b[..n]);
}

/// `print` de un `Bool`.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_print_bool(v: i32) {
    trampa::escribe(if v != 0 { b"true\n" } else { b"false\n" });
}

/// `read_line`: 1 y la línea (sin el salto) en `out`; 0 si la entrada se acabó o no es UTF-8.
///
/// # Safety
/// `out` escribible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_read_line(out: *mut Texto) -> i32 {
    trampa::vacia();
    let mut b = Vec::new();
    match std::io::stdin().lock().read_until(b'\n', &mut b) {
        Ok(0) | Err(_) => 0,
        Ok(_) => match String::from_utf8(b) {
            Err(_) => 0,
            Ok(s) => {
                let s = s.replace("\r\n", "\n").replace('\r', "\n");
                unsafe { out.write(Texto::de(s.trim_end_matches('\n').as_bytes())) };
                1
            }
        },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn pacto_now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// `ruta_c` (F7): la ruta real de un fichero de la carpeta de la llave, para dársela a una biblioteca de C. La
/// carpeta donde está se resuelve con las mismas reglas que lo demás (nada de fuera, tampoco por un enlace) y se
/// pregunta al núcleo dónde quedó; el nombre del final se añade tal cual y no puede ser un enlace. Entre esta
/// comprobación y lo que abra C cabe una carrera: por eso la biblioteca tiene que abrir sin seguir enlaces
/// (`O_NOFOLLOW` o lo que tenga). El fichero puede no existir todavía.
///
/// # Safety
/// Punteros válidos.
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_ruta_c(fd: i32, ruta: *const Texto, out: *mut Texto, err: *mut Texto) -> i32 {
    match ruta_real(fd, unsafe { (*ruta).como_str() }) {
        Ok(r) => {
            unsafe { out.write(Texto::de(r.as_bytes())) };
            OK
        }
        Err(e) => fallo(e, err),
    }
}

#[cfg(target_os = "linux")]
fn ruta_real(fd: i32, ruta: &str) -> Result<String, Fallo> {
    use std::os::fd::AsRawFd;
    let (carpeta, nombre) = match ruta.rsplit_once('/') {
        Some(("", n)) => ("/", n),
        Some((c, n)) => (c, n),
        None => (".", ruta),
    };
    if matches!(nombre, "" | "." | "..") {
        return Err(Fallo::Otro("la ruta no acaba en el nombre de un fichero".into()));
    }
    let c = abrir(fd, carpeta, O_CARPETA | libc::O_DIRECTORY, 0)?;
    let real = std::fs::read_link(format!("/proc/self/fd/{}", c.as_raw_fd())).map_err(io)?;
    let real = real.to_str().ok_or_else(|| Fallo::Otro("la ruta de la carpeta no es UTF-8".into()))?.to_string();
    match abrir(c.as_raw_fd(), nombre, libc::O_PATH | libc::O_NOFOLLOW, 0) {
        Ok(f) => {
            let m = std::fs::File::from(f).metadata().map_err(io)?;
            if m.file_type().is_symlink() {
                return Err(Fallo::Errno(libc::EXDEV));
            }
            if m.is_dir() {
                return Err(Fallo::Errno(libc::EISDIR));
            }
        }
        Err(Fallo::Errno(libc::ENOENT)) => {}
        Err(e) => return Err(e),
    }
    Ok(format!("{}/{nombre}", real.trim_end_matches('/')))
}

/// La carpeta de `--root`: donde trabajan los programas que se lanzan.
pub(crate) static RAIZ: OnceLock<PathBuf> = OnceLock::new();

/// Los programas a los que se han limitado llaves `Run`. Una llave es 0, y vale para todos, o el número de uno de estos, desde 1.
static PROGRAMAS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn vale_para(k: i32, cual: &str) -> bool {
    k == 0 || PROGRAMAS.lock().unwrap_or_else(|e| e.into_inner()).get(k as usize - 1).is_some_and(|p| p == cual)
}

/// `restrict` de una llave `Run`: la que solo lanza ese programa.
///
/// # Safety
/// `cual` válido; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_restrict_run(k: i32, cual: *const Texto, linea: u32, col: u32, f: *const u8, fl: u64) -> i32 {
    let cual = unsafe { (*cual).como_str() };
    if !vale_para(k, cual) {
        trampa::trampa("R0007", "restrict no puede dar otro programa que el de la llave", linea, col, unsafe { crate::cad(f, fl) });
    }
    let mut v = PROGRAMAS.lock().unwrap_or_else(|e| e.into_inner());
    let i = v.iter().position(|p| p == cual).unwrap_or_else(|| {
        v.push(cual.to_string());
        v.len() - 1
    });
    i as i32 + 1
}

/// `run`: lanza un programa y espera a que acabe. Lo que escribe queda en `out`; si acaba mal, da 4 (`Failed`), con su código en
/// `codigo` y lo que dice en `err`.
///
/// # Safety
/// Punteros válidos; `args` es una `List[Text]`. `entrada` es nulo si el programa no recibe nada.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_run(k: i32, cual: *const Texto, args: *const Lista, entrada: *const Texto, out: *mut Texto, err: *mut Texto, codigo: *mut u8) -> i32 {
    let cual = unsafe { (*cual).como_str() };
    if !vale_para(k, cual) {
        return DENIED;
    }
    let l = unsafe { &*args };
    let args: Vec<String> = (0..l.len as usize).map(|i| unsafe { (*(l.ptr as *const Texto).add(i)).como_str() }.to_string()).collect();
    // Puede tardar: lo escrito hasta aquí sale antes.
    trampa::vacia();
    let entrada = unsafe { entrada.as_ref() }.map(|t| unsafe { t.como_str() });
    let raiz = RAIZ.get().cloned().unwrap_or_else(|| ".".into());
    let raiz = std::fs::canonicalize(&raiz).unwrap_or(raiz);
    match proceso::lanza(cual, &args, entrada, &raiz) {
        Fin::Bien(s) => {
            unsafe { out.write(Texto::de(s.as_bytes())) };
            OK
        }
        Fin::NoEsta => NOT_FOUND,
        Fin::NoVale(m) => {
            unsafe { err.write(Texto::de(m.as_bytes())) };
            INVALID
        }
        Fin::Mal(n, o, e) => {
            unsafe {
                out.write(Texto::de(o.as_bytes()));
                err.write(Texto::de(e.as_bytes()));
                codigo.write(n);
            }
            FAILED
        }
    }
}

/// La red del programa. La llave `Listen` es el límite que da `red::limita`: 0 si abre cualquier puerta.
static RED: Mutex<EnMarcha> = Mutex::new(EnMarcha::nueva());

pub(crate) fn en_red<T>(f: impl FnOnce(&mut EnMarcha) -> T) -> T {
    f(&mut RED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Un `NetEvent` como lo deja LLVM: qué es y sus campos, desde el byte 8.
#[repr(C)]
struct Evento {
    cual: i32,
    con: u64,
    bytes: Lista,
}

fn dice_red(r: Result<(), red::Fallo>, err: *mut Texto) -> i32 {
    match r {
        Ok(()) => OK,
        Err(red::Fallo::EnUso) => IN_USE,
        Err(red::Fallo::Negada) => DENIED,
        Err(red::Fallo::Cerrada) => CLOSED,
        Err(red::Fallo::NoVale(m)) => {
            unsafe { err.write(Texto::de(m.as_bytes())) };
            INVALID
        }
    }
}

/// `restrict` de una llave `Listen`: la que solo abre esa puerta.
///
/// # Safety
/// `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_restrict_listen(k: i32, puerta: u64, linea: u32, col: u32, f: *const u8, fl: u64) -> i32 {
    match red::limita(k, puerta) {
        Some(n) => n,
        None => trampa::trampa("R0007", "restrict no puede dar otra puerta que la de la llave", linea, col, unsafe { crate::cad(f, fl) }),
    }
}

/// # Safety
/// `err` es válido para escribir.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_listen(k: i32, puerta: u64, err: *mut Texto) -> i32 {
    dice_red(en_red(|r| r.escucha(k, puerta)), err)
}

/// # Safety
/// `bytes` es una `List[U8]`; `err` es válido para escribir.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_send(con: u64, bytes: *const Texto, err: *mut Texto) -> i32 {
    dice_red(en_red(|r| r.manda(con, unsafe { (*bytes).bytes() })), err)
}

#[unsafe(no_mangle)]
pub extern "C" fn pacto_close(con: u64) {
    en_red(|r| r.cierra(con));
}

/// Todo lo que ha pasado, en una `List[NetEvent]`.
///
/// # Safety
/// `out` es válido para escribir.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_wait(ms: u64, out: *mut Lista) {
    // Un servidor no acaba nunca: lo que ha escrito tiene que salir ya.
    trampa::vacia();
    let v = en_red(|r| r.espera(ms));
    if v.is_empty() {
        return unsafe { out.write(Lista::VACIA) };
    }
    let n = v.len() as u64;
    let p = crate::pacto_reserva(n * std::mem::size_of::<Evento>() as u64) as *mut Evento;
    for (i, s) in v.into_iter().enumerate() {
        let (cual, con, b) = match s {
            Suceso::Abre(c) => (0, c, vec![]),
            Suceso::Llega(c, b) => (1, c, b),
            Suceso::Cierra(c) => (2, c, vec![]),
        };
        let t = Texto::de(&b);
        unsafe { p.add(i).write(Evento { cual, con, bytes: Lista { ptr: t.ptr, len: t.len, cap: t.cap } }) };
    }
    unsafe { out.write(Lista { ptr: p as *mut u8, len: n, cap: n }) };
}
