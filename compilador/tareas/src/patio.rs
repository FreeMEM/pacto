//! `cargo tareas patio`: el patio de juegos. Compila `pacto` a `wasm32-wasip1`, lo deja en `patio/pacto.wasm` y genera
//! `patio/index.html` con los ejemplos y un disco virtual (`datos/` y `secreto.txt`). Publicar el patio es subir esos
//! dos ficheros.

use crate::{base, cargo, leer};
use serde_json::{json, Value};

const EJEMPLOS: [(&str, &str, &str); 19] = [
    ("Funcionan", "ejemplos/gastos.pacto", "Lee un CSV con una llave limitada a datos/"),
    ("Funcionan", "ejemplos/hola.pacto", "La llave mínima"),
    ("Funcionan", "ejemplos/contadores.pacto", "Préstamo mut y contrato con old()"),
    ("Funcionan", "ejemplos/descuentos.pacto", "Tipo refinado y contratos con frase"),
    ("Funcionan", "ejemplos/figuras.pacto", "Enumeración y match exhaustivo"),
    ("No compilan", "fallos/f01_efecto_no_declarado.pacto", "Efecto sin declarar"),
    ("No compilan", "fallos/f02_llave_fabricada.pacto", "Intenta fabricarse una llave"),
    ("No compilan", "fallos/f03_uso_tras_mover.pacto", "Usa un valor después de moverlo"),
    ("No compilan", "fallos/f04_match_incompleto.pacto", "match al que le falta un caso"),
    ("No compilan", "fallos/f05_modo_de_paso.pacto", "La llamada no repite el modo de paso"),
    ("No compilan", "fallos/f06_llave_en_registro.pacto", "Guarda una llave en un registro"),
    ("No compilan", "fallos/f07_efecto_en_contrato.pacto", "Un contrato con efectos"),
    ("No compilan", "fallos/f08_prestamo_devuelto.pacto", "Devuelve algo prestado"),
    ("Fallan al ejecutar", "fallos/f09_requires_en_ejecucion.pacto", "Incumple un requires"),
    ("Fallan al ejecutar", "fallos/f10_refinado_en_ejecucion.pacto", "Se sale de un tipo refinado"),
    ("Fallan al ejecutar", "fallos/f11_ensures_en_ejecucion.pacto", "Un error de lógica que atrapa el ensures"),
    ("Fallan al ejecutar", "fallos/f12_salir_de_la_carpeta.pacto", "Intenta leer fuera de su carpeta"),
    ("Fallan al ejecutar", "fallos/f13_desbordamiento.pacto", "Desbordamiento de un entero"),
    ("Fallan al ejecutar", "fallos/f16_bucle_sin_fin.pacto", "Un bucle que no acaba nunca"),
];

/// Los ficheros de una carpeta y sus subcarpetas, ordenados.
fn ficheros(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut hijos: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    hijos.sort();
    for h in hijos {
        if h.is_dir() { ficheros(&h, out) } else if h.is_file() { out.push(h) }
    }
}

pub fn construir() -> Result<(), String> {
    let base = base();
    cargo(&["build", "--release", "-q", "-p", "pacto", "--target", "wasm32-wasip1"])?;
    let wasm = base.join("compilador/target/wasm32-wasip1/release/pacto.wasm");
    let destino = base.join("patio/pacto.wasm");
    std::fs::copy(&wasm, &destino).map_err(|e| format!("no puedo copiar {}: {e}", wasm.display()))?;
    let peso = std::fs::metadata(&destino).map(|m| m.len()).unwrap_or(0) as f64 / 1e6;

    let ejemplos: Vec<Value> = EJEMPLOS.iter().map(|(grupo, ruta, resumen)| {
        let p = base.join(ruta);
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let clave = if ruta.starts_with("fallos/") { stem.split_once('_').map(|(_, c)| c.to_string()).unwrap_or(stem) } else { stem };
        json!({"clave": clave, "archivo": ruta, "resumen": resumen, "grupo": grupo, "fuente": leer(&p)})
    }).collect();
    let mut disco = serde_json::Map::new();
    let mut fs = Vec::new();
    ficheros(&base.join("datos"), &mut fs);
    for f in fs {
        let rel = f.strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/");
        disco.insert(rel, Value::String(leer(&f)));
    }
    disco.insert("secreto.txt".into(), Value::String(leer(&base.join("secreto.txt"))));
    let n_disco = disco.len();
    let datos = json!({"ejemplos": ejemplos, "disco": disco});
    let js = serde_json::to_string(&datos).unwrap().replace("</", "<\\/");
    let plantilla = leer(&base.join("patio/plantilla.html"));
    if plantilla.matches("/*DATOS*/").count() != 1 {
        return Err("patio/plantilla.html debe tener /*DATOS*/ una sola vez".into());
    }
    let salida = base.join("patio/index.html");
    std::fs::write(&salida, plantilla.replace("/*DATOS*/", &js)).map_err(|e| format!("no puedo escribir {}: {e}", salida.display()))?;
    println!("patio/index.html: {} ejemplos, {n_disco} archivos en el disco virtual", EJEMPLOS.len());
    println!("patio/pacto.wasm: {peso:.1} MB");
    Ok(())
}
