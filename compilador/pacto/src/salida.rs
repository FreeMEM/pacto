//! Cómo salen los diagnósticos y el JSON. Al cambiarlo hay que cambiar `propio/informe.pacto`.

use pacto_sintaxis::modulos::Fichero;
use pacto_sintaxis::{py, Diag};
use serde::Serialize;
use serde_json::{json, Map, Value};

/// `json.dumps(v, ensure_ascii=False, indent=n)` de Python.
pub fn json_con_sangria(v: &Value, n: usize) -> String {
    let sangria = vec![b' '; n];
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(&sangria));
    v.serialize(&mut ser).unwrap();
    String::from_utf8(buf).unwrap()
}

/// La ruta del fichero de un diagnóstico (el de entrada si no hay otro).
fn ruta(d: &Diag, ficheros: &[Fichero]) -> String {
    ficheros.get(d.pos.fichero as usize).or(ficheros.first()).map(|f| f.ruta.clone()).unwrap_or_default()
}

pub fn diag_json(d: &Diag, ficheros: &[Fichero], gravedad: &str) -> Value {
    let archivo = ruta(d, ficheros);
    let mut donde = Map::new();
    donde.insert("archivo".into(), json!(archivo));
    donde.insert("linea".into(), json!(d.pos.linea));
    donde.insert("columna".into(), json!(d.pos.columna));
    if let Some(f) = &d.funcion {
        donde.insert("funcion".into(), json!(f));
    }
    let mut out = Map::new();
    out.insert("codigo".into(), json!(d.codigo));
    out.insert("gravedad".into(), json!(gravedad));
    out.insert("tipo".into(), json!(d.tipo));
    out.insert("mensaje".into(), json!(d.mensaje));
    out.insert("donde".into(), Value::Object(donde));
    if !d.arreglos.is_empty() {
        let arr = d.arreglos.iter().map(|a| {
            let mut m = Map::new();
            m.insert("accion".into(), json!(a.accion));
            m.insert("descripcion".into(), json!(a.descripcion));
            if let Some(r) = &a.riesgo {
                m.insert("riesgo".into(), json!(r));
            }
            Value::Object(m)
        });
        out.insert("arreglos".into(), Value::Array(arr.collect()));
    }
    Value::Object(out)
}

/// El diagnóstico en texto, con la línea y el `^` bajo la columna.
pub fn texto(d: &Diag, ficheros: &[Fichero], gravedad: &str) -> String {
    let archivo = ruta(d, ficheros);
    let lineas = ficheros.get(d.pos.fichero as usize).map(|f| py::splitlines(&f.fuente)).unwrap_or_default();
    let etiqueta = match gravedad {
        "error" => "error",
        "aviso" => "aviso",
        _ => "fallo en ejecución",
    };
    let en = d.funcion.as_ref().map(|f| format!(" (en {f})")).unwrap_or_default();
    let mut s = format!("{etiqueta}[{}] {}\n  --> {archivo}:{}:{}{en}\n", d.codigo, d.mensaje, d.pos.linea, d.pos.columna);
    let l = d.pos.linea as usize;
    if 0 < l && l <= lineas.len() {
        s += &format!("   | {}\n   | {}^\n", lineas[l - 1], " ".repeat((d.pos.columna as usize).saturating_sub(1)));
    }
    for a in &d.arreglos {
        s += &format!("  arreglo: {}\n", a.descripcion);
    }
    s
}

/// Los errores y los avisos en un JSON.
pub fn en_json(ficheros: &[Fichero], errores: &[Diag], avisos: &[Diag], extra: Option<Map<String, Value>>) -> String {
    let mut diags: Vec<Value> = errores.iter().map(|e| diag_json(e, ficheros, "error")).collect();
    diags.extend(avisos.iter().map(|w| diag_json(w, ficheros, "aviso")));
    let mut out = Map::new();
    out.insert("archivo".into(), json!(ficheros.first().map(|f| f.ruta.as_str()).unwrap_or_default()));
    out.insert("ok".into(), json!(errores.is_empty()));
    out.insert("diagnosticos".into(), Value::Array(diags));
    if let Some(x) = extra {
        out.extend(x);
    }
    json_con_sangria(&Value::Object(out), 2)
}

/// Los errores y los avisos en texto, cada lista ordenada por posición.
pub fn en_texto(ficheros: &[Fichero], errores: &[Diag], avisos: &[Diag]) -> String {
    let mut s = String::new();
    for (lista, gravedad) in [(errores, "error"), (avisos, "aviso")] {
        let mut v: Vec<&Diag> = lista.iter().collect();
        v.sort_by_key(|d| (d.pos.fichero, d.pos.linea, d.pos.columna));
        s.extend(v.into_iter().map(|d| texto(d, ficheros, gravedad)));
    }
    s
}

/// `report` del prototipo: en JSON a la salida, o en texto a la salida de errores.
pub fn informe(ficheros: &[Fichero], errores: &[Diag], avisos: &[Diag], como_json: bool, extra: Option<Map<String, Value>>) {
    if como_json {
        println!("{}", en_json(ficheros, errores, avisos, extra));
    } else {
        eprint!("{}", en_texto(ficheros, errores, avisos));
    }
}
