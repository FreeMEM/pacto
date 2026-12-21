//! `cargo tareas probar`: todas las pruebas del repositorio (antes, `probar.py`). `cargo test` del compilador y el
//! patio en Chrome sin ventana. Las pruebas que necesitan algo que falta (ARM64: la libc de aarch64 y qemu; WASM y
//! el patio: node) se saltan diciéndolo, sin contar como fallo.

use crate::{base, node};
use std::path::Path;
use std::process::Command;

pub fn probar() -> Result<(), String> {
    let base = base();
    let compilador = base.join("compilador");
    let mut fallos = 0;
    let mut saltadas = Vec::new();

    let mut saltar = Vec::new();
    let arm64 = Path::new("/usr/aarch64-linux-gnu/lib").is_dir() && Command::new("qemu-aarch64").arg("--version").output().is_ok();
    if !arm64 {
        saltar.push("aarch64_da_lo_mismo");
        saltadas.push("ARM64 (falta gcc-aarch64-linux-gnu, libc6-dev-arm64-cross o qemu-user)");
    }
    let node = node();
    if node.is_none() {
        saltar.push("wasm_da_lo_mismo");
        saltadas.push("WASM y el patio (falta node 20 o más)");
    }
    println!("cargo test en compilador/ (unos minutos):");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut c = Command::new(cargo);
    c.args(["test", "-q", "--"]).current_dir(&compilador);
    for s in &saltar {
        c.args(["--skip", s]);
    }
    let ok = c.status().map_err(|e| format!("no puedo lanzar cargo: {e}"))?.success();
    fallos += !ok as u32;
    println!("{} cargo test: paridad con los oros, el intérprete, lo compilado (nativo{}) y el runtime",
             if ok { "ok   " } else { "FALLA" }, if node.is_some() { " y WASM" } else { "" });

    if let Some(node) = node {
        println!("\nPatio en Chrome sin ventana (unos 40 s):");
        crate::patio::construir()?;
        let r = Command::new(node).arg(base.join("patio/probar.mjs")).status().map_err(|e| format!("no puedo lanzar node: {e}"))?;
        match r.code() {
            Some(0) => println!("ok    el patio"),
            Some(2) => saltadas.push("el patio (no hay Chrome)"),
            _ => {
                fallos += 1;
                println!("FALLA el patio (patio/probar.mjs)");
            }
        }
    }
    for s in &saltadas {
        println!("sin probar: {s}");
    }
    if fallos == 0 { Ok(()) } else { Err(format!("\n{fallos} grupos de pruebas fallan")) }
}
