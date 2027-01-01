//! Léxico, análisis y formato de Pacto 0.1, con los mismos mensajes y posiciones que el prototipo de Python.

pub mod analizar;
pub mod ast;
pub mod constantes;
pub use constantes::TOPE_DE_ARRAY;
pub mod costumbres;
pub mod formato;
pub mod lexico;
pub mod medidas;
pub mod modulos;
pub mod parecidos;
pub mod proceso;
pub mod red;
pub mod py;

pub use analizar::{analizar, analizar_fichero};
pub use formato::{fmt_expr, fmt_tipo};

/// Posición en el fuente: línea y columna desde 1; la columna cuenta caracteres, no bytes. `fichero` dice de qué
/// fichero del programa es: 0 el de entrada, los demás los módulos que usa, en el orden en que se cargan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Pos {
    pub linea: u32,
    pub columna: u32,
    pub fichero: u16,
}

/// Un arreglo que el diagnóstico propone; `riesgo` solo lo llevan algunos.
#[derive(Debug, Clone, PartialEq)]
pub struct Arreglo {
    pub accion: String,
    pub descripcion: String,
    pub riesgo: Option<String>,
}

impl Arreglo {
    pub fn nuevo(accion: &str, descripcion: impl Into<String>) -> Arreglo {
        Arreglo { accion: accion.into(), descripcion: descripcion.into(), riesgo: None }
    }

    pub fn con_riesgo(accion: &str, descripcion: impl Into<String>, riesgo: &str) -> Arreglo {
        Arreglo { accion: accion.into(), descripcion: descripcion.into(), riesgo: Some(riesgo.into()) }
    }
}

/// Un diagnóstico: error, aviso o fallo en ejecución.
#[derive(Debug, Clone, PartialEq)]
pub struct Diag {
    pub codigo: &'static str,
    pub tipo: &'static str,
    pub mensaje: String,
    pub pos: Pos,
    pub funcion: Option<String>,
    pub arreglos: Vec<Arreglo>,
}

impl Diag {
    pub fn nuevo(codigo: &'static str, tipo: &'static str, mensaje: impl Into<String>, pos: Pos) -> Diag {
        Diag { codigo, tipo, mensaje: mensaje.into(), pos, funcion: None, arreglos: Vec::new() }
    }

    pub fn con(mut self, arreglos: Vec<Arreglo>) -> Diag {
        self.arreglos = arreglos;
        self
    }
}
