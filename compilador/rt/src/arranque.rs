//! El arranque del ejecutable: `--root CARPETA` (por defecto `.`), `--deny LLAVE` y `--allow LLAVE`, como `pacto run`. Lo
//! primero que no sea una de esas (o lo que siga a `--`) ya es del programa.

use crate::{Lista, Texto, cad, trampa};
use std::sync::OnceLock;

static NEGADAS: OnceLock<Vec<String>> = OnceLock::new();
static OPCIONES: OnceLock<Vec<String>> = OnceLock::new();

/// Lee los argumentos, guarda el fuente (para los diagnósticos) y abre la carpeta de las llaves de disco: devuelve
/// su descriptor.
///
/// # Safety
/// `argv` tiene `argc` cadenas C válidas; `fuente` y `archivo` apuntan a sus bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_arranque(argc: i32, argv: *const *const libc::c_char, fuente: *const u8, fl: u64, archivo: *const u8, al: u64) -> i32 {
    let args: Vec<String> = (0..argc.max(0) as usize)
        .map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i)) }.to_string_lossy().into_owned())
        .collect();
    let (mut raiz, mut negar, mut conceder) = (".".to_string(), Vec::new(), Vec::new());
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--root" => {
                raiz = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "--deny" => {
                negar.extend(args.get(i + 1).cloned());
                i += 2;
            }
            "--allow" => {
                conceder.extend(args.get(i + 1).cloned());
                i += 2;
            }
            "--" => {
                i += 1;
                break;
            }
            _ => break,
        }
    }
    let _ = OPCIONES.set(args.get(i..).unwrap_or_default().to_vec());
    let lineas = pacto_sintaxis::py::splitlines(unsafe { cad(fuente, fl) });
    let _ = trampa::FUENTE.set((unsafe { cad(archivo, al) }.to_string(), lineas));
    // Lanzar programas se concede a propósito, y en WASM no se puede.
    if cfg!(target_family = "wasm") || !conceder.iter().any(|k| k == "Run") {
        negar.push("Run".to_string());
    }
    // Abrir puertas, también, y se dice cuáles.
    match pacto_sintaxis::red::permisos(&conceder) {
        Ok(v) => {
            if cfg!(target_family = "wasm") || v.is_empty() {
                negar.push("Listen".to_string());
            }
            crate::llaves::en_red(|r| r.permisos = v);
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
    let _ = NEGADAS.set(negar);
    let _ = crate::llaves::RAIZ.set(raiz.clone().into());
    crate::abrir_carpeta(&raiz)
}

/// Lo que se escribió detrás del programa, para el `args: List[Text]` de `main`.
///
/// # Safety
/// `out` es válido para escribir.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_opciones(out: *mut Lista) {
    let v = OPCIONES.get().map(Vec::as_slice).unwrap_or_default();
    unsafe { out.write(Lista::de_textos(v.iter().map(|s| Texto::de(s.as_bytes())).collect())) };
}

/// `main` no recibe opciones: si se escribió algo de más, se dice y no se arranca.
#[unsafe(no_mangle)]
pub extern "C" fn pacto_sin_opciones() {
    if let Some(o) = OPCIONES.get().and_then(|v| v.first()) {
        eprintln!("este programa no recibe opciones, y sobra '{o}'");
        std::process::exit(2);
    }
}

/// ¿Negó `--deny` esta llave?
///
/// # Safety
/// `k` apunta a `kl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_negada(k: *const u8, kl: u64) -> i32 {
    let k = unsafe { cad(k, kl) };
    NEGADAS.get().is_some_and(|v| v.iter().any(|x| x == k)) as i32
}
