//! «¿querías decir 'contador'?»: de los nombres que sí hay, el que más se parece a uno que no está. El mismo fichero, en
//! Pacto, es `propio/parecidos.pacto`.

use crate::Arreglo;

/// Un nombre sin mayúsculas, sin `_` y sin acentos: `máxLargo` y `max_largo` son el mismo.
fn llano(n: &str) -> Vec<u8> {
    let mut da = vec![];
    for c in n.to_lowercase().chars() {
        match c {
            '_' => {}
            'á' => da.push(b'a'),
            'é' => da.push(b'e'),
            'í' => da.push(b'i'),
            'ó' => da.push(b'o'),
            'ú' | 'ü' => da.push(b'u'),
            'ñ' => da.push(b'n'),
            c => da.extend(c.encode_utf8(&mut [0; 4]).bytes()),
        }
    }
    da
}

/// Cuántas letras hay que poner, quitar, cambiar o cruzar con la de al lado para ir de una palabra a otra.
fn distancia(a: &[u8], b: &[u8]) -> usize {
    let (mut antes, mut fila): (Vec<usize>, Vec<usize>) = (vec![], (0..=b.len()).collect());
    for i in 1..=a.len() {
        let mut esta = vec![i];
        for j in 1..=b.len() {
            let cambia = fila[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut va = cambia.min(fila[j] + 1).min(esta[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                va = va.min(antes[j - 2] + 1);
            }
            esta.push(va);
        }
        antes = std::mem::replace(&mut fila, esta);
    }
    fila[b.len()]
}

/// Si llevan las mismas letras, en otro orden.
fn mismas_letras(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().all(|x| a.iter().filter(|y| *y == x).count() == b.iter().filter(|y| *y == x).count())
}

/// El nombre de `hay` que más se parece a `nombre`, si se parece de verdad: una letra distinta por cada tres, y tres como mucho.
/// Entre dos igual de cerca, el que solo las lleva cambiadas de sitio: de `U46`, `U64` y no `U16`.
pub fn parecido<'a>(nombre: &str, hay: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let suyo = llano(nombre);
    let tope = (suyo.len() / 3).min(3);
    let lejos = |x: &str| {
        let otro = llano(x);
        2 * distancia(&suyo, &otro) + usize::from(!mismas_letras(&suyo, &otro))
    };
    hay.into_iter().filter(|x| *x != nombre).map(|x| (lejos(x), x)).filter(|x| x.0 <= 2 * tope + 1).min().map(|x| x.1)
}

/// Lo mismo, como consejo.
pub fn quiere_decir<'a>(nombre: &str, hay: impl IntoIterator<Item = &'a str>) -> Vec<Arreglo> {
    parecido(nombre, hay).map(|x| Arreglo::nuevo("parecido", format!("¿querías decir '{x}'?"))).into_iter().collect()
}
