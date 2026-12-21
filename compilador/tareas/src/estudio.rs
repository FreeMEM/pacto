//! `cargo tareas estudio`: los datos de Pacto Estudio. Ejecuta cada programa con `pacto traza` y deja
//! `estudio/datos.json` y `estudio/index.html` (la plantilla con los datos dentro).

use crate::{base, cargo, leer};
use serde_json::Value;
use std::process::Command;

const PROGRAMAS: [(&str, &str, &str); 9] = [
    ("gastos", "ejemplos/gastos.pacto", "Lee un CSV con una llave limitada a datos/"),
    ("contadores", "ejemplos/contadores.pacto", "Préstamo mut y contrato con old()"),
    ("descuentos", "ejemplos/descuentos.pacto", "Tipo refinado y contratos con frase"),
    ("figuras", "ejemplos/figuras.pacto", "Enumeración y match exhaustivo"),
    ("hola", "ejemplos/hola.pacto", "La llave mínima"),
    ("hostil", "fallos/f12_salir_de_la_carpeta.pacto", "Intenta leer fuera de su carpeta"),
    ("requires", "fallos/f09_requires_en_ejecucion.pacto", "Incumple un requires al ejecutar"),
    ("ensures", "fallos/f11_ensures_en_ejecucion.pacto", "Un error de lógica que atrapa el ensures"),
    ("efecto", "fallos/f01_efecto_no_declarado.pacto", "No compila: efecto sin declarar"),
];

pub fn construir() -> Result<(), String> {
    let base = base();
    cargo(&["build", "--release", "-q", "-p", "pacto"])?;
    let pacto = base.join("compilador/target/release/pacto");
    let mut out = Vec::new();
    for (clave, ruta, resumen) in PROGRAMAS {
        let o = Command::new(&pacto).args(["traza", ruta, "--root", "."]).current_dir(&base).output()
            .map_err(|e| format!("no puedo lanzar {}: {e}", pacto.display()))?;
        let mut d: Value = serde_json::from_slice(&o.stdout)
            .map_err(|e| format!("pacto traza {ruta} no dio JSON ({e}): {}", String::from_utf8_lossy(&o.stderr)))?;
        d["clave"] = clave.into();
        d["resumen"] = resumen.into();
        println!("{clave}: {} eventos, código {}, {} diagnósticos", d["eventos"].as_array().map_or(0, Vec::len), d["codigo"],
                 d["diagnosticos"].as_array().map_or(0, Vec::len));
        out.push(d);
    }
    let json = serde_json::to_string(&out).unwrap();
    std::fs::write(base.join("estudio/datos.json"), &json).map_err(|e| format!("no puedo escribir estudio/datos.json: {e}"))?;
    let plantilla = leer(&base.join("estudio/plantilla.html"));
    if plantilla.matches("/*DATOS*/").count() != 1 {
        return Err("estudio/plantilla.html debe tener /*DATOS*/ una sola vez".into());
    }
    std::fs::write(base.join("estudio/index.html"), plantilla.replace("/*DATOS*/", &json.replace("</", "<\\/")))
        .map_err(|e| format!("no puedo escribir estudio/index.html: {e}"))?;
    println!("estudio/datos.json y estudio/index.html: {} programas", out.len());
    Ok(())
}
