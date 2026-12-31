//! Nada se copia sin decirlo (F3.3): en la MIR solo quedan las copias que el programa escribe con `.copy()`.

use pacto_mir::{bajar, mostrar};

fn mir_de(ruta: &str) -> String {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../").to_string() + ruta).unwrap();
    let p = pacto_sintaxis::analizar(&src).unwrap();
    let (errores, _) = pacto_comprobar::comprobar(&p, "");
    assert!(errores.is_empty(), "{:?}", errores.iter().map(|d| &d.mensaje).collect::<Vec<_>>());
    mostrar(&bajar(&pacto_comprobar::tipado::tipar(&p).unwrap()))
}

#[test]
fn solo_las_copias_escritas() {
    for ruta in ["oro/vistas/vistas.pacto", "oro/vistas/campos.pacto", "oro/vistas/regiones.pacto", "oro/vistas/entregar.pacto", "oro/condiciones/entrega.pacto"] {
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../").to_string() + ruta).unwrap();
        let escritas: usize = src.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.matches(".copy()").count()).sum();
        let m = mir_de(ruta);
        assert_eq!(m.matches("= copia ").count(), escritas, "{ruta}:\n{m}");
    }
}
