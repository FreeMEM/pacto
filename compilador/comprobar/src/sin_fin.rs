//! E0711: un tipo que se contiene a sí mismo no tiene tamaño. Con una lista por medio sí: sus elementos van aparte.

use crate::Comprobador;
use pacto_sintaxis::ast::{Item, Refinado, Tipo};
use pacto_sintaxis::{Arreglo, Pos, fmt_tipo};
use std::collections::{HashMap, HashSet};

/// De cada tipo del programa, sus parámetros y los tipos de todos sus campos (o el que hay detrás de una condición).
type Tipos<'a> = HashMap<&'a str, (&'a [(String, Pos)], Vec<(&'a Tipo, Pos)>)>;

impl Comprobador<'_> {
    /// Los tipos con condición que se definen con ellos mismos, como `type U = U where …` o `type U = List[U] where …`.
    /// No se mira qué hay debajo de ellos: no se acabaría nunca.
    pub(crate) fn busca_circulares(&mut self) {
        self.circulares = self.refined.iter().filter(|(n, r)| llega(&self.refined, &r.base, n, &mut HashSet::new())).map(|(n, _)| n.clone()).collect();
    }

    pub(crate) fn check_sin_fin(&mut self) {
        let prog = self.prog;
        let mut tipos = Tipos::new();
        for it in &prog.items {
            let campos = match it {
                Item::Registro(r) => r.campos.iter().map(|c| (&c.tipo, c.pos)).collect(),
                Item::Enum(e) => e.variantes.iter().flat_map(|v| &v.campos).map(|c| (&c.tipo, c.pos)).collect(),
                Item::Refinado(r) => vec![(&r.base, r.pos)],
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
            if self.circulares.contains(it.nombre()) {
                self.err_con("E0711", "tipo_sin_fin", format!("'{}' se define consigo mismo: no se sabe qué tipo es", it.nombre()), it.pos(),
                             vec![Arreglo::nuevo("otra_base", "pon detrás de '=' un tipo que ya exista, como U64")]);
                dichos.insert(it.nombre().into());
                continue;
            }
            for (t, pos) in campos {
                let mut camino = vec![it.nombre().to_string()];
                if !vuelve(&tipos, t, it.nombre(), &mut camino, &mut HashSet::new()) {
                    continue;
                }
                let como = if camino.len() > 2 { format!(" ({})", camino.join(" → ")) } else { String::new() };
                let args = params.iter().map(|(n, pos)| Tipo { nombre: n.clone(), args: vec![], pos: *pos }).collect();
                let suyo = fmt_tipo(&Tipo { nombre: it.nombre().into(), args, pos: *pos });
                self.err_con("E0711", "tipo_sin_fin", format!("'{}' se contiene a sí mismo{como}: no se acabaría nunca", it.nombre()), *pos,
                             vec![Arreglo::nuevo("usar_lista", format!("guárdalo en una lista, que va aparte: List[{suyo}]"))]);
                dichos.extend(camino);
                break;
            }
        }
    }
}

/// Si por el tipo con condición `t` se llega a `n`.
fn llega(refinados: &HashMap<String, &Refinado>, t: &Tipo, n: &str, vistos: &mut HashSet<String>) -> bool {
    t.nombre == n || t.args.iter().any(|a| llega(refinados, a, n, vistos))
        || refinados.get(&t.nombre).is_some_and(|r| vistos.insert(t.nombre.clone()) && llega(refinados, &r.base, n, vistos))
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
    if campos.iter().any(|(t, _)| vuelve(tipos, &con(t, &sol), raiz, camino, vistos)) {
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
