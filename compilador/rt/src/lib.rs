//! `pacto-rt`: la biblioteca de ejecución que se enlaza con cada programa de Pacto compilado.
//!
//! Todo lo que el IR llama es `extern "C"` con el prefijo `pacto_`. Los textos y las listas van siempre por puntero
//! (`*const Texto`, `*mut Lista`), nunca por valor: pasar estructuras por valor depende de la ABI de cada
//! arquitectura, y así el IR es el mismo en x86-64 y en ARM64. Las cadenas fijas que pone el compilador (nombres de
//! función, códigos) llegan como puntero y longitud.
//!
//! Las reglas de texto y de llaves son las del intérprete (`pacto-ejecutar`): mismas salidas, mismos mensajes.

mod arranque;
mod llaves;
mod memoria;
mod par;
mod pila;
mod texto;
mod trampa;

pub use arranque::*;
pub use llaves::*;
pub use memoria::*;
pub use par::*;
pub use pila::*;
pub use texto::*;
pub use trampa::*;

/// Un texto en UTF-8: `{ptr, len, cap}`. Vacío: puntero nulo y capacidad 0.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
/// `cap` 0 con `len` mayor que 0 es un literal en memoria estática: se lee como cualquier texto, pero no se
/// libera, y crecer lo copia antes a memoria propia.
pub struct Texto {
    pub ptr: *mut u8,
    pub len: u64,
    pub cap: u64,
}

/// Una lista: `{ptr, len, cap}` de elementos en línea; el tamaño de cada uno lo sabe el IR.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Lista {
    pub ptr: *mut u8,
    pub len: u64,
    pub cap: u64,
}

impl Texto {
    pub const VACIO: Texto = Texto { ptr: std::ptr::null_mut(), len: 0, cap: 0 };

    /// Un texto nuevo con una copia de estos bytes.
    /// Una vista de bytes de otro texto (o estáticos): `cap` 0, así que nadie la libera.
    pub fn vista(b: &[u8]) -> Texto {
        Texto { ptr: b.as_ptr() as *mut u8, len: b.len() as u64, cap: 0 }
    }

    pub fn de(b: &[u8]) -> Texto {
        if b.is_empty() {
            return Texto::VACIO;
        }
        let p = pacto_reserva(b.len() as u64);
        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()) };
        Texto { ptr: p, len: b.len() as u64, cap: b.len() as u64 }
    }

    /// # Safety
    /// `ptr` y `len` describen bytes válidos (o `len` es 0).
    pub unsafe fn bytes(&self) -> &[u8] {
        if self.len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(self.ptr, self.len as usize) } }
    }

    /// # Safety
    /// Además de lo de `bytes`, son UTF-8 (todo texto de Pacto lo es).
    pub unsafe fn como_str(&self) -> &str {
        unsafe { std::str::from_utf8_unchecked(self.bytes()) }
    }
}

impl Lista {
    pub const VACIA: Lista = Lista { ptr: std::ptr::null_mut(), len: 0, cap: 0 };

    /// Añade un texto al final de una lista de textos.
    pub fn empuja_texto(&mut self, t: Texto) {
        if self.len == self.cap {
            unsafe { pacto_lista_crece(self, std::mem::size_of::<Texto>() as u64) };
        }
        unsafe { (self.ptr as *mut Texto).add(self.len as usize).write(t) };
        self.len += 1;
    }

    /// Una lista nueva de textos.
    pub fn de_textos(v: Vec<Texto>) -> Lista {
        if v.is_empty() {
            return Lista::VACIA;
        }
        let tam = std::mem::size_of::<Texto>();
        let p = pacto_reserva((v.len() * tam) as u64) as *mut Texto;
        for (i, t) in v.iter().enumerate() {
            unsafe { p.add(i).write(*t) };
        }
        Lista { ptr: p as *mut u8, len: v.len() as u64, cap: v.len() as u64 }
    }
}

/// Una cadena fija del compilador (puntero y longitud); vacía si el puntero es nulo.
///
/// # Safety
/// `p` apunta a `n` bytes UTF-8 que viven todo el programa.
pub unsafe fn cad<'a>(p: *const u8, n: u64) -> &'a str {
    if p.is_null() || n == 0 { "" } else { unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(p, n as usize)) } }
}
