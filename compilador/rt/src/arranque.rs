//! El arranque del ejecutable: `--root CARPETA` (por defecto `.`) y `--deny LLAVE`, como `pacto run`.

use crate::{cad, trampa};
use std::sync::OnceLock;

static NEGADAS: OnceLock<Vec<String>> = OnceLock::new();

/// Lee los argumentos, guarda el fuente (para los diagnósticos) y abre la carpeta de las llaves de disco: devuelve
/// su descriptor.
///
/// # Safety
/// `argv` tiene `argc` cadenas C válidas; `fuente` y `archivo` apuntan a sus bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_arranque(argc: i32, argv: *const *const libc::c_char, fuente: *const u8, fl: usize, archivo: *const u8, al: usize) -> i32 {
    let args: Vec<String> = (0..argc.max(0) as usize)
        .map(|i| unsafe { std::ffi::CStr::from_ptr(*argv.add(i)) }.to_string_lossy().into_owned())
        .collect();
    let (mut raiz, mut negar) = (".".to_string(), Vec::new());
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
            _ => i += 1,
        }
    }
    let lineas = pacto_sintaxis::py::splitlines(unsafe { cad(fuente, fl) });
    let _ = trampa::FUENTE.set((unsafe { cad(archivo, al) }.to_string(), lineas));
    let _ = NEGADAS.set(negar);
    crate::abrir_carpeta(&raiz)
}

/// ¿Negó `--deny` esta llave?
///
/// # Safety
/// `k` apunta a `kl` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_negada(k: *const u8, kl: usize) -> i32 {
    let k = unsafe { cad(k, kl) };
    NEGADAS.get().is_some_and(|v| v.iter().any(|x| x == k)) as i32
}
