//! La segunda capa: el intérprete exige las llaves aunque falte el comprobador. Estos programas no pasarían `check`;
//! se ejecutan a propósito sin él (antes, en `probar.py`).

use pacto_ejecutar::Interprete;
use std::path::PathBuf;

/// Una carpeta temporal propia para cada prueba, que se borra al acabar.
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva(nombre: &str) -> Carpeta {
        let p = std::env::temp_dir().join(format!("pacto-sin-comprobador-{}-{nombre}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Carpeta(p)
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Analiza y ejecuta `fuente` en `raiz` sin comprobarlo: el código de la trampa, si la hubo.
fn trampa(fuente: &str, raiz: &std::path::Path) -> Option<String> {
    let prog = pacto_sintaxis::analizar(fuente).expect("el programa de la prueba se analiza");
    let mut it = Interprete::nuevo(&prog, raiz, Box::new(std::io::sink()), Box::new(std::io::empty()), None);
    it.sin_tipos = true;
    it.ejecutar_main(&[], &[]).err().map(|d| d.codigo.to_string())
}

/// Una `FsRead` que intenta escribir para con R0007 sin crear el fichero.
#[test]
fn fs_read_no_escribe() {
    let raiz = Carpeta::nueva("escribe");
    let fuente = "module prueba.capa\nfn main(k: Key[FsRead]) effects { fs.write } {\n    let r = k.write_text(\"escrito.txt\", \"no\");\n}\n";
    assert_eq!(trampa(fuente, &raiz.0).as_deref(), Some("R0007"));
    assert!(!raiz.0.join("escrito.txt").exists(), "creó el fichero");
}

/// Una llave no sube por la pila: devolverla para con R0007 antes de que se use.
#[test]
fn una_llave_no_sube_por_la_pila() {
    let raiz = Carpeta::nueva("sube");
    std::fs::write(raiz.0.join("secreto.txt"), "contenido secreto").unwrap();
    std::fs::create_dir_all(raiz.0.join("datos")).unwrap();
    let fuente = "module prueba.sube\nfn sube(k: Key[FsRead]) -> Key[FsRead] {\n    k\n}\n\
fn main(out: Key[Console], k: Key[FsRead]) effects { console.print, fs.read } {\n\
    let d = k.restrict(\"datos\");\n    let s = sube(k);\n    out.print(s.read_text(\"secreto.txt\"));\n}\n";
    assert_eq!(trampa(fuente, &raiz.0).as_deref(), Some("R0007"));
}
