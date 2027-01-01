//! Reparte un programa ya escrito para LLVM en trozos que clang puede compilar a la vez (`pacto build --deprisa`).
//!
//! Cada trozo lleva los tipos y las declaraciones de todos, sus funciones y los textos fijos que usan. Lo que antes solo
//! se veía dentro del fichero (`internal`) ahora se ve desde los otros trozos, pero no desde fuera del ejecutable
//! (`hidden`). De las funciones cortas de otro trozo se lleva una copia que solo sirve para meterla donde se llama: sin
//! ellas, el programa va bastante más lento.

use std::collections::{HashMap, HashSet};

/// Las funciones de otro trozo que se copian no pasan de estos bytes, escritas.
const CORTA: usize = 6000;

struct Funcion<'a> {
    nombre: &'a str,
    texto: &'a str,
    /// Las que se escriben en todos los trozos que las usan: LLVM las mete siempre donde se llaman.
    suelta: bool,
}

/// Los nombres globales (`@algo`, `@"p.algo"`) que salen en `t`.
fn nombres(t: &str) -> impl Iterator<Item = &str> {
    t.match_indices('@').filter_map(|(i, _)| {
        let r = &t[i + 1..];
        let fin = match r.strip_prefix('"') {
            Some(d) => d.find('"')? + 2,
            None => r.find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_').unwrap_or(r.len()),
        };
        (fin > 0).then(|| &r[..fin])
    })
}

/// El programa `ll` en `cuantos` trozos como mucho. Con uno, sale como entró.
pub fn repartir(ll: &str, cuantos: usize) -> Vec<String> {
    if cuantos < 2 {
        return vec![ll.into()];
    }
    let mut comun = String::new();
    let mut fijos: HashMap<&str, &str> = HashMap::new();
    // Las variables: en el primer trozo están y en los demás se nombran.
    let (mut estan, mut se_nombran) = (String::new(), String::new());
    let mut funciones: Vec<Funcion> = Vec::new();
    let mut resto = ll;
    while !resto.is_empty() {
        let fin = resto.find('\n').map_or(resto.len(), |i| i + 1);
        let linea = &resto[..fin];
        let mut lleva = fin;
        if linea.starts_with("define ") {
            lleva = resto.find("\n}\n").map_or(resto.len(), |i| i + 3);
            let nombre = nombres(linea).next().expect("una función tiene nombre");
            funciones.push(Funcion { nombre, texto: &resto[..lleva], suelta: linea.contains(" alwaysinline ") });
        } else if linea.starts_with('@') && linea.contains(" = private ") {
            fijos.insert(nombres(linea).next().expect("un texto fijo tiene nombre"), linea);
        } else if linea.starts_with('@') && linea.contains(" = internal ") {
            estan += &linea.replacen(" = internal ", " = hidden ", 1);
            let sin_valor = linea.trim_end().rsplit_once(' ').expect("una variable tiene valor").0;
            se_nombran += &sin_valor.replacen(" = internal ", " = external hidden ", 1);
            se_nombran.push('\n');
        } else {
            comun += linea;
        }
        resto = &resto[lleva..];
    }
    let donde: HashMap<&str, usize> = funciones.iter().enumerate().map(|(i, f)| (f.nombre, i)).collect();
    // Seguidas, como están en el programa: las de un módulo se llaman sobre todo entre ellas.
    let total: usize = funciones.iter().map(|f| f.texto.len()).sum();
    let toca = total.div_ceil(cuantos).max(1);
    let mut trozos: Vec<Vec<usize>> = Vec::new();
    let mut va = 0;
    for (i, f) in funciones.iter().enumerate().filter(|(_, f)| !f.suelta) {
        if trozos.is_empty() || va >= toca {
            trozos.push(Vec::new());
            va = 0;
        }
        trozos.last_mut().expect("hay uno").push(i);
        va += f.texto.len();
    }
    std::thread::scope(|s| {
        let hilos: Vec<_> = trozos
            .iter()
            .enumerate()
            .map(|(k, suyas)| {
                let (funciones, fijos, donde) = (&funciones, &fijos, &donde);
                let (comun, variables) = (&comun, if k == 0 { &estan } else { &se_nombran });
                s.spawn(move || trozo(suyas, funciones, donde, fijos, comun, variables))
            })
            .collect();
        hilos.into_iter().map(|h| h.join().expect("repartir no falla")).collect()
    })
}

fn trozo(suyas: &[usize], funciones: &[Funcion], donde: &HashMap<&str, usize>, fijos: &HashMap<&str, &str>, comun: &str, variables: &str) -> String {
    let mias: HashSet<usize> = suyas.iter().copied().collect();
    let mut sale = format!("{comun}{variables}");
    let mut puestos: HashSet<&str> = HashSet::new();
    let mut vistas: HashSet<usize> = HashSet::new();
    let mut fuera: Vec<usize> = Vec::new();
    let mut mira = |t: &str, sale: &mut String, fuera: &mut Vec<usize>| {
        // Una lista constante nombra su tabla, y una tabla de textos, los suyos.
        let mut por_mirar = vec![t];
        while let Some(t) = por_mirar.pop() {
            for n in nombres(t) {
                if let Some(&i) = donde.get(n) {
                    if !mias.contains(&i) && vistas.insert(i) {
                        fuera.push(i);
                    }
                } else if let Some((&n, &linea)) = fijos.get_key_value(n)
                    && puestos.insert(n)
                {
                    *sale += linea;
                    if !n.starts_with("s.") {
                        por_mirar.push(linea);
                    }
                }
            }
        }
    };
    for &i in suyas {
        let t = funciones[i].texto;
        mira(t, &mut sale, &mut fuera);
        sale += &t.replacen("define internal ", "define hidden ", 1);
    }
    // Las cortas, con lo que ellas llaman; de las demás basta con saber cómo se llaman.
    while let Some(i) = fuera.pop() {
        let f = &funciones[i];
        if f.suelta {
            mira(f.texto, &mut sale, &mut fuera);
            sale += f.texto;
        } else if f.texto.len() <= CORTA {
            mira(f.texto, &mut sale, &mut fuera);
            sale += &f.texto.replacen("define internal ", "define available_externally hidden ", 1);
        } else {
            let cabeza = f.texto.lines().next().expect("tiene cabeza").trim_end_matches(" {");
            sale += &cabeza.replacen("define internal ", "declare hidden ", 1);
            sale.push('\n');
        }
    }
    sale
}
