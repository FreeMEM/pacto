// El mismo cálculo que mandel.pacto, en el mismo orden (Rust no contrae a fma).
fn dentro(cr: f64, ci: f64) -> bool {
    let (mut zr, mut zi) = (0.0f64, 0.0f64);
    for _ in 0..500u64 {
        let (zr2, zi2) = (zr * zr, zi * zi);
        if zr2 + zi2 > 4.0 {
            return false;
        }
        zi = 2.0 * zr * zi + ci;
        zr = zr2 - zi2 + cr;
    }
    true
}

fn main() {
    let mut n: u64 = 0;
    for j in 0..800u64 {
        let ci = -1.0 + j as f64 * (2.0 / 800.0);
        for i in 0..1200u64 {
            let cr = -2.0 + i as f64 * (2.5 / 1200.0);
            if dentro(cr, ci) {
                n += 1;
            }
        }
    }
    println!("{n}");
}
