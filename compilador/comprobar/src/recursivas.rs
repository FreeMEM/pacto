//! Qué funciones acaban llamándose a sí mismas, solas o por medio de otras. Son las que cuentan para R0009: cualquier
//! recursión sin fin pasa por ellas, y las demás no se pueden anidar más veces de las que dice el propio programa.
//!
//! Cuentan también las que se llaman en la condición de un tipo, que se mira cada vez que algo llega a un sitio de ese tipo.

use std::collections::{HashMap, HashSet};

/// `llaman`: quién llama a quién, con los nombres que llevan en el programa. Sin nombre, la condición de un tipo.
pub(crate) fn recursivas(llaman: &HashSet<(Option<String>, String)>) -> HashSet<String> {
    let mut salen: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut vienen: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut da = HashSet::new();
    for (de, a) in llaman {
        match de {
            Some(de) if de != a => {
                salen.entry(de).or_default().push(a);
                vienen.entry(a).or_default().push(de);
            }
            _ => {
                da.insert(a.clone());
            }
        }
    }
    // En qué orden se acaba con cada una: detrás de todas las que llama, si no la llaman también ellas.
    let mut orden = vec![];
    let mut vistas = HashSet::new();
    for &x in salen.keys() {
        if !vistas.insert(x) {
            continue;
        }
        let mut pila = vec![(x, 0)];
        while let Some((u, k)) = pila.last_mut() {
            let Some(&v) = salen.get(u).and_then(|l| l.get(*k)) else {
                orden.push(*u);
                pila.pop();
                continue;
            };
            *k += 1;
            if vistas.insert(v) {
                pila.push((v, 0));
            }
        }
    }
    // Y de la última a la primera, las que llegan a cada una sin haber salido ya: son las que también llama ella.
    let mut hechas = HashSet::new();
    for x in orden.into_iter().rev() {
        if !hechas.insert(x) {
            continue;
        }
        let mut juntas = vec![x];
        let mut k = 0;
        while k < juntas.len() {
            let llegan = vienen.get(juntas[k]).into_iter().flatten();
            juntas.extend(llegan.copied().filter(|v| hechas.insert(v)));
            k += 1;
        }
        if juntas.len() > 1 {
            da.extend(juntas.into_iter().map(String::from));
        }
    }
    da
}

#[cfg(test)]
mod tests {
    use super::*;

    fn de(llaman: &str) -> String {
        let pares = llaman.split(' ').map(|p| {
            let (de, a) = p.split_once('>').unwrap();
            (Some(de.to_string()).filter(|d| !d.is_empty()), a.to_string())
        });
        let mut l: Vec<String> = recursivas(&pares.collect()).into_iter().collect();
        l.sort();
        l.concat()
    }

    #[test]
    fn las_que_vuelven_a_si_mismas() {
        assert_eq!(de("m>a a>b b>c m>c"), "");
        assert_eq!(de("m>a a>a a>b"), "a");
        assert_eq!(de("m>a a>b b>c c>a c>d d>e"), "abc");
        // Lo que va de una a otra no vuelve.
        assert_eq!(de("m>a a>b b>a b>x x>c c>d d>c d>y"), "abcd");
        assert_eq!(de("a>b b>c c>d d>b d>a e>a e>f f>g g>f"), "abcdfg");
        // La condición de un tipo.
        assert_eq!(de("m>a >p p>q"), "p");
    }
}
