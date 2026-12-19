// Rust con el mismo algoritmo: registros con String, índices ordenados por mezcla de abajo arriba.
use std::io::Write;

struct Registro {
    nombre: String,
    importe: u64,
}

fn main() {
    let n: usize = 200000;
    let mut regs = Vec::new();
    let mut x: u64 = 12345;
    for _ in 0..n {
        x = x * 48271 % 2147483647;
        regs.push(Registro { nombre: format!("n{}", x % 100000), importe: x % 1000000 });
    }
    let mut idx: Vec<usize> = (0..n).collect();
    let mut tmp: Vec<usize> = vec![0; n];
    let mut ancho = 1;
    while ancho < n {
        let mut izq = 0;
        while izq < n {
            let medio = (izq + ancho).min(n);
            let der = (izq + 2 * ancho).min(n);
            let (mut a, mut b) = (izq, medio);
            for k in izq..der {
                if a < medio && (b >= der || regs[idx[a]].importe <= regs[idx[b]].importe) {
                    tmp[k] = idx[a];
                    a += 1;
                } else {
                    tmp[k] = idx[b];
                    b += 1;
                }
            }
            izq += 2 * ancho;
        }
        std::mem::swap(&mut idx, &mut tmp);
        ancho *= 2;
    }
    let control: u64 = (0..n).map(|k| (k as u64 + 1) * regs[idx[k]].importe).sum();
    let mut o = std::io::stdout().lock();
    writeln!(o, "{}\n{}\n{control}", regs[idx[0]].nombre, regs[idx[n - 1]].nombre).unwrap();
}
