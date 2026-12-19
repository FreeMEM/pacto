//! Las llaves de disco del intérprete: una carpeta raíz y nada fuera de ella, como en el prototipo
//! (`os.path.realpath` sigue los enlaces, así que un enlace que lleva fuera queda fuera).

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

/// `os.path.realpath(p)` sin `strict`: resuelve los enlaces de lo que existe y deja el resto tal cual.
pub fn realpath(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| "/".into()).join(p) };
    let mut pend: VecDeque<OsString> = VecDeque::new();
    for c in abs.components() {
        match c {
            Component::Normal(n) => pend.push_back(n.to_os_string()),
            Component::ParentDir => pend.push_back("..".into()),
            _ => {}
        }
    }
    let mut res = PathBuf::from("/");
    let mut saltos = 0;
    while let Some(c) = pend.pop_front() {
        if c == ".." {
            res.pop();
            continue;
        }
        if c == "." {
            continue;
        }
        let cand = res.join(&c);
        match std::fs::symlink_metadata(&cand) {
            Ok(m) if m.file_type().is_symlink() && saltos < 40 => {
                saltos += 1;
                let Ok(dest) = std::fs::read_link(&cand) else {
                    res = cand;
                    continue;
                };
                if dest.is_absolute() {
                    res = PathBuf::from("/");
                }
                let mut nuevos: Vec<OsString> = Vec::new();
                for d in dest.components() {
                    match d {
                        Component::Normal(n) => nuevos.push(n.to_os_string()),
                        Component::ParentDir => nuevos.push("..".into()),
                        _ => {}
                    }
                }
                for n in nuevos.into_iter().rev() {
                    pend.push_front(n);
                }
            }
            _ => res = cand,
        }
    }
    res
}

/// `os.path.relpath(p, base)` para rutas ya absolutas y resueltas.
pub fn relpath(p: &Path, base: &Path) -> String {
    let a: Vec<_> = p.components().collect();
    let b: Vec<_> = base.components().collect();
    let comun = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut partes: Vec<String> = vec!["..".into(); b.len() - comun];
    partes.extend(a[comun..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    if partes.is_empty() { ".".into() } else { partes.join("/") }
}

/// La ruta de `path` dentro de la carpeta de la llave, o None si sale de ella.
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let full = realpath(&root.join(path));
    let root = realpath(root);
    full.starts_with(&root).then_some(full)
}

/// El texto de un error del sistema sin el "(os error N)" que añade Rust: el `strerror` de Python.
pub fn strerror(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(n) => {
            let s = std::io::Error::from_raw_os_error(n).to_string();
            match s.rfind(" (os error") {
                Some(i) => s[..i].to_string(),
                None => s,
            }
        }
        None => e.to_string(),
    }
}

/// Lee un texto con los saltos de línea universales de Python (`\r\n` y `\r` pasan a `\n`).
pub fn saltos_universales(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}
