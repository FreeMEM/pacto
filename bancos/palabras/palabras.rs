// Rust con el mismo algoritmo: las líneas en un Vec y, por palabra, contains en cada una.
use std::io::Write;

const PALABRAS: [&str; 50] = ["p0", "p3", "p6", "p9", "p12", "p15", "p18", "p21", "p24", "p27", "p30", "p33", "p36", "p39", "p42", "p45", "p48", "p51", "p54", "p57", "p60", "p63", "p66", "p69", "p72", "p75", "p78", "p81", "p84", "p87", "p90", "p93", "p96", "p99", "p102", "p105", "p108", "p111", "p114", "p117", "p120", "p123", "p126", "p129", "p132", "p135", "p138", "p141", "p144", "p147"];

fn main() {
    let ruta = std::env::args().nth(1).unwrap_or_else(|| "texto.txt".into());
    let text = std::fs::read_to_string(ruta).expect("no puedo leer");
    let lineas: Vec<&str> = text.lines().collect();
    let mut o = std::io::stdout().lock();
    for p in PALABRAS {
        let n = lineas.iter().filter(|l| l.contains(p)).count();
        writeln!(o, "{p} {n}").unwrap();
    }
}
