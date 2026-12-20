//! Las llaves sobre el sistema. Las de disco son el descriptor de su carpeta, y cada ruta se abre con
//! `openat2(carpeta, ruta, RESOLVE_BENEATH)`: el núcleo rechaza (`EXDEV`) lo que sale de la carpeta, también por un
//! enlace, sin la carrera entre resolver y abrir que tiene el intérprete. Una carpeta que no existe (un `restrict`
//! hacia algo que aún no está) es el descriptor `NO_EXISTE`: todo lo de dentro da `NotFound`.

use crate::{trampa, Lista, Texto};
use std::io::{BufRead, Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};

pub const NO_EXISTE: i32 = -2;

/// Resultado de una operación de disco: 0 Ok, 1 NotFound, 2 Denied, 3 Invalid (con su mensaje).
pub const OK: i32 = 0;
pub const NOT_FOUND: i32 = 1;
pub const DENIED: i32 = 2;
pub const INVALID: i32 = 3;

#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

const RESOLVE_BENEATH: u64 = 0x08;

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
    let how = OpenHow { flags: (flags | libc::O_CLOEXEC) as u64, mode: mode as u64, resolve: RESOLVE_BENEATH };
    let r = unsafe { libc::syscall(libc::SYS_openat2, fd, c.as_ptr(), &how as *const OpenHow, std::mem::size_of::<OpenHow>()) };
    if r < 0 {
        return Err(Fallo::Errno(std::io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO)));
    }
    Ok(unsafe { OwnedFd::from_raw_fd(r as i32) })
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
    let r = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if r < 0 { NO_EXISTE } else { r }
}

/// `restrict`: el descriptor de una carpeta de dentro, o `Err("R0007")` si sale.
pub fn restringir(fd: i32, ruta: &str) -> Result<i32, &'static str> {
    match abrir(fd, ruta, libc::O_PATH, 0) {
        Ok(f) => Ok(std::os::fd::IntoRawFd::into_raw_fd(f)),
        Err(Fallo::Errno(libc::EXDEV)) => Err("R0007"),
        Err(_) => Ok(NO_EXISTE),
    }
}

/// # Safety
/// `ruta` válido; `f` apunta a `fl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_restrict(fd: i32, ruta: *const Texto, linea: u32, col: u32, f: *const u8, fl: usize) -> i32 {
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

/// Lee el fichero entero directamente en la memoria del texto (sin copiarlo de un búfer intermedio), comprueba
/// que es UTF-8 y aplica los saltos de línea universales de Python (`\r\n` y `\r` pasan a `\n`).
fn leer_texto(mut f: std::fs::File) -> Result<Texto, Fallo> {
    // Un byte de más para que la lectura que ve el final no tenga que crecer.
    let tam = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
    let mut t = Texto { ptr: crate::pacto_reserva(tam + 1), len: 0, cap: tam + 1 };
    loop {
        if t.len == t.cap {
            let cap = t.cap * 2;
            let q = crate::pacto_reserva(cap);
            unsafe {
                std::ptr::copy_nonoverlapping(t.ptr, q, t.len);
                crate::pacto_libera(t.ptr);
            }
            t.ptr = q;
            t.cap = cap;
        }
        let libre = unsafe { std::slice::from_raw_parts_mut(t.ptr.add(t.len), t.cap - t.len) };
        match f.read(libre) {
            Ok(0) => break,
            Ok(n) => t.len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                unsafe { crate::pacto_texto_libera(&t) };
                return Err(io(e));
            }
        }
    }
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
    if t.len == 0 {
        unsafe { crate::pacto_texto_libera(&t) };
        return Ok(Texto::VACIO);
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
