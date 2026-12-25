//! E0711: un tipo que se contiene a sí mismo no tiene tamaño. Con una lista por medio sí: sus elementos van aparte.

use crate::Comprobador;
use pacto_sintaxis::ast::{Campo, Item, Tipo};
use pacto_sintaxis::{Arreglo, Pos, fmt_tipo};
use std::collections::{HashMap, HashSet};

/// De cada tipo del programa, sus parámetros y todos sus campos.
type Tipos<'a> = HashMap<&'a str, (&'a [(String, Pos)], Vec<&'a Campo>)>;

impl Comprobador<'_> {
    pub(crate) fn check_sin_fin(&mut self) {
        let prog = self.prog;
        let mut tipos = Tipos::new();
        for it in &prog.items {
            let campos = match it {
                Item::Registro(r) => r.campos.iter().collect(),
                Item::Enum(e) => e.variantes.iter().flat_map(|v| &v.campos).collect(),
                _ => continue,
            };
            tipos.entry(it.nombre()).or_insert((it.tipos(), campos));
        }
        let mut dichos: HashSet<String> = HashSet::new();
        for it in &prog.items {
            let Some((params, campos)) = tipos.get(it.nombre()) else { continue };
            if dichos.contains(it.nombre()) {
                continue;
            }
            for c in campos {
                let mut camino = vec![it.nombre().to_string()];
                if !vuelve(&tipos, &c.tipo, it.nombre(), &mut camino, &mut HashSet::new()) {
                    continue;
                }
                let como = if camino.len() > 2 { format!(" ({})", camino.join(" → ")) } else { String::new() };
                let args = params.iter().map(|(n, pos)| Tipo { nombre: n.clone(), args: vec![], pos: *pos }).collect();
                let suyo = fmt_tipo(&Tipo { nombre: it.nombre().into(), args, pos: c.pos });
                self.err_con("E0711", "tipo_sin_fin", format!("'{}' se contiene a sí mismo{como}: no se acabaría nunca", it.nombre()), c.pos,
                             vec![Arreglo::nuevo("usar_lista", format!("guárdalo en una lista, que va aparte: List[{suyo}]"))]);
                dichos.extend(camino);
                break;
            }
        }
    }
}

/// Si dentro de `t` hay un `raiz`. Deja en `camino` los tipos por los que se llega.
fn vuelve(tipos: &Tipos, t: &Tipo, raiz: &str, camino: &mut Vec<String>, vistos: &mut HashSet<String>) -> bool {
    if t.nombre == raiz {
        camino.push(raiz.into());
        return true;
    }
    if matches!(t.nombre.as_str(), "Option" | "Result") {
        return t.args.iter().any(|a| vuelve(tipos, a, raiz, camino, vistos));
    }
    let Some((params, campos)) = tipos.get(t.nombre.as_str()) else { return false };
    // Un genérico que se pide a sí mismo cada vez más grande no acaba: de ese ya se avisa al mirarlo a él.
    if vistos.len() > 1000 || camino.len() > 64 || !vistos.insert(fmt_tipo(t)) {
        return false;
    }
    let sol: HashMap<&str, &Tipo> = params.iter().map(|p| p.0.as_str()).zip(&t.args).collect();
    camino.push(t.nombre.clone());
    if campos.iter().any(|c| vuelve(tipos, &con(&c.tipo, &sol), raiz, camino, vistos)) {
        return true;
    }
    camino.pop();
    false
}

/// Un tipo con los parámetros cambiados por lo que valen.
fn con(t: &Tipo, sol: &HashMap<&str, &Tipo>) -> Tipo {
    match sol.get(t.nombre.as_str()) {
        Some(x) if t.args.is_empty() => (*x).clone(),
        _ => Tipo { args: t.args.iter().map(|a| con(a, sol)).collect(), ..t.clone() },
    }
}
