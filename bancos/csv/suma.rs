// Rust como se escribiría sin pensar en la velocidad: lines, split y parse, con las listas de Pacto (collect).
use std::io::Write;

fn main() {
    let ruta = std::env::args().nth(1).unwrap_or_else(|| "gastos.csv".into());
    let text = std::fs::read_to_string(ruta).expect("no puedo leer");
    let (mut total, mut malas) = (0u64, 0u64);
    for line in text.lines() {
        let parts: Vec<&str> = line.split(';').collect();
        if parts.len() == 2 {
            match parts[1].trim().parse::<i64>() {
                Ok(n) => total += u64::try_from(n).expect("negativo"),
                Err(_) => malas += 1,
            }
        } else {
            malas += 1;
        }
    }
    let mut o = std::io::stdout().lock();
    writeln!(o, "{total}\n{malas}").unwrap();
}
