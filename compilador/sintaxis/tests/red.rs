//! El motor de red de `Key[Listen]`, con clientes que se portan bien y mal.
#![cfg(target_os = "linux")]

use pacto_sintaxis::red::{Fallo, Limites, Permiso, Red, Suceso, permiso};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn deja(s: &str) -> Permiso {
    permiso(s).unwrap().unwrap()
}

/// Una red que escucha en una puerta libre.
fn abre(limites: Limites) -> (Red, u16) {
    static OTRA: AtomicU64 = AtomicU64::new(0);
    loop {
        let p = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut r = Red::nueva(limites.clone()).unwrap();
        match r.escucha(p as u64, &deja("Listen"), None) {
            Ok(()) => return (r, p),
            Err(Fallo::EnUso) if OTRA.fetch_add(1, Ordering::Relaxed) < 100 => {}
            Err(e) => panic!("{e:?}"),
        }
    }
}

fn llama(p: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", p)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s
}

/// Un eco: contesta lo que llega hasta que `sigue` diga que no.
fn eco(r: &mut Red, mut sigue: impl FnMut(&Red) -> bool) {
    let fin = Instant::now() + Duration::from_secs(20);
    while sigue(r) {
        assert!(Instant::now() < fin, "el eco no acaba");
        for s in r.espera(20) {
            if let Suceso::Llega(c, b) = s {
                let _ = r.manda(c, &b);
            }
        }
    }
}

#[test]
fn lo_que_deja_el_sistema() {
    assert!(permiso("Run").is_none() && permiso("Listening").is_none());
    for malo in ["Listen=", "Listen=hola", "Listen=70000", "Listen=0", "Listen=-1", "Listen=1.2.3:80", "Listen=0.0.0.0", "Listen=0.0.0.0:0"] {
        assert!(permiso(malo).unwrap().is_err(), "{malo}");
    }
    let (mut r, p) = abre(Limites::default());
    let otra = if p == 65535 { 1025 } else { p as u64 + 1 };
    assert_eq!(r.escucha(p as u64, &deja("Listen"), None), Err(Fallo::EnUso));
    assert_eq!(r.escucha(otra, &deja(&format!("Listen={p}")), None), Err(Fallo::Negada));
    assert_eq!(r.escucha(otra, &deja("Listen"), Some(p)), Err(Fallo::Negada));
    for malo in [0, 65536, u64::MAX] {
        assert!(matches!(r.escucha(malo, &deja("Listen"), None), Err(Fallo::NoVale(_))));
    }
    // Desde esta máquina se entra por las dos direcciones, si hay IPv6.
    if TcpListener::bind("[::1]:0").is_ok() {
        assert!(TcpStream::connect(("::1", p)).is_ok());
    }
}

#[test]
fn abre_llega_y_cierra() {
    let (mut r, p) = abre(Limites::default());
    let mut c = llama(p);
    assert_eq!(r.espera(5000), [Suceso::Abre(1)]);
    c.write_all(b"hola").unwrap();
    assert_eq!(r.espera(5000), [Suceso::Llega(1, b"hola".to_vec())]);
    let antes = Instant::now();
    assert_eq!(r.espera(50), []);
    assert!(antes.elapsed() >= Duration::from_millis(50) && antes.elapsed() < Duration::from_secs(2));
    drop(c);
    assert_eq!(r.espera(5000), [Suceso::Cierra(1)]);
    r.espera(0);
    assert_eq!(r.manda(1, b"tarde"), Err(Fallo::Cerrada));
    assert_eq!(r.manda(77, b"nadie"), Err(Fallo::Cerrada));
    r.cierra(1);
    r.cierra(77);
    let _otra = llama(p);
    assert_eq!(r.espera(5000), [Suceso::Abre(2)]);
}

/// Quien manda su petición y cierra su lado recibe la respuesta, aunque sea grande.
#[test]
fn a_medio_cerrar() {
    let (mut r, p) = abre(Limites::default());
    let mut c = llama(p);
    c.write_all(b"dame").unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    let mut visto = vec![];
    while !visto.contains(&Suceso::Cierra(1)) {
        visto.extend(r.espera(5000));
    }
    assert_eq!(visto, [Suceso::Abre(1), Suceso::Llega(1, b"dame".to_vec()), Suceso::Cierra(1)]);
    let grande: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    r.manda(1, &grande).unwrap();
    let h = std::thread::spawn(move || {
        let mut v = vec![];
        c.read_to_end(&mut v).unwrap();
        v
    });
    while r.cuentas().0 > 0 {
        assert_eq!(r.espera(20), []);
    }
    assert!(h.join().unwrap() == grande);
}

/// Cerrar con algo del otro sin leer no le borra la respuesta.
#[test]
fn se_despide() {
    let (mut r, p) = abre(Limites { lee: 10, ..Limites::default() });
    let mut c = llama(p);
    c.write_all(&[b'x'; 100_000]).unwrap();
    assert_eq!(r.espera(5000)[0], Suceso::Abre(1));
    r.manda(1, b"no me cuentes tu vida").unwrap();
    r.cierra(1);
    assert_eq!(r.manda(1, b"otra"), Err(Fallo::Cerrada));
    let h = std::thread::spawn(move || {
        let mut v = String::new();
        c.read_to_string(&mut v).unwrap();
        v
    });
    while r.cuentas().0 > 0 {
        assert_eq!(r.espera(20), []);
    }
    assert_eq!(h.join().unwrap(), "no me cuentes tu vida");
}

/// Quien no cierra nunca no se queda para siempre.
#[test]
fn no_espera_siempre_al_que_no_cierra() {
    let (mut r, p) = abre(Limites::default());
    let _c = llama(p);
    assert_eq!(r.espera(5000), [Suceso::Abre(1)]);
    r.cierra(1);
    let antes = Instant::now();
    while r.cuentas().0 > 0 {
        assert_eq!(r.espera(50), []);
        assert!(antes.elapsed() < Duration::from_secs(8));
    }
}

/// A quien no lee se le cierra, y lo que se guarda para él tiene un tope.
#[test]
fn el_que_no_lee() {
    let (mut r, p) = abre(Limites::default());
    let _c = llama(p);
    assert_eq!(r.espera(5000), [Suceso::Abre(1)]);
    let trozo = vec![7u8; 100_000];
    let mut veces = 0;
    while r.manda(1, &trozo).is_ok() {
        veces += 1;
        assert!(r.cuentas().1 < 4 << 20 && veces < 1000, "{:?} {veces}", r.cuentas());
    }
    assert_eq!(r.espera(5000), [Suceso::Cierra(1)]);
    assert_eq!(r.cuentas(), (0, 0));
}

/// Mil a la vez, y cada una recibe lo suyo en orden.
#[test]
fn mil_a_la_vez() {
    let (mut r, p) = abre(Limites::default());
    let h = std::thread::spawn(move || {
        let mut todas: Vec<TcpStream> = (0..1000).map(|_| llama(p)).collect();
        for vuelta in 0..3 {
            for (k, c) in todas.iter_mut().enumerate() {
                c.write_all(format!("{k:04}-{vuelta}").as_bytes()).unwrap();
            }
            for (k, c) in todas.iter_mut().enumerate() {
                let mut b = [0; 6];
                c.read_exact(&mut b).unwrap();
                assert_eq!(b, format!("{k:04}-{vuelta}").as_bytes());
            }
        }
    });
    let mut mas = 0;
    eco(&mut r, |r| {
        mas = mas.max(r.cuentas().0);
        !h.is_finished()
    });
    h.join().unwrap();
    assert_eq!(mas, 1000);
}

/// Con el cupo lleno, los demás esperan y entran cuando se va alguien. Esperando no se gasta procesador.
#[test]
fn el_cupo() {
    let (mut r, p) = abre(Limites { conexiones: 4, ..Limites::default() });
    let todas: Vec<TcpStream> = (0..10).map(|_| llama(p)).collect();
    let mut abiertas: Vec<u64> = vec![];
    let junta = |r: &mut Red, v: &mut Vec<u64>, n: usize| {
        let fin = Instant::now() + Duration::from_secs(5);
        while v.len() < n && Instant::now() < fin {
            v.extend(r.espera(50).into_iter().filter_map(|s| if let Suceso::Abre(c) = s { Some(c) } else { None }));
        }
        assert_eq!(v.len(), n);
    };
    junta(&mut r, &mut abiertas, 4);
    let gasta = || unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t);
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    };
    let antes = gasta();
    assert_eq!(r.espera(300), []);
    assert!(gasta() - antes < Duration::from_millis(50), "da vueltas mientras espera");
    drop(todas);
    junta(&mut r, &mut abiertas, 10);
}

/// Lo que manda uno llega entero y en orden, lo corte como lo corte, mientras otro manda sin parar.
#[test]
fn trozos_y_uno_que_no_calla() {
    let (mut r, p) = abre(Limites { lee: 1000, ..Limites::default() });
    let pesado = std::thread::spawn(move || {
        let mut c = llama(p);
        for _ in 0..300 {
            c.write_all(&[b'z'; 1000]).unwrap();
        }
        c.shutdown(Shutdown::Write).unwrap();
    });
    let poco = std::thread::spawn(move || {
        let mut c = llama(p);
        c.set_nodelay(true).unwrap();
        for b in b"letra a letra" {
            c.write_all(&[*b]).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        c.shutdown(Shutdown::Write).unwrap();
    });
    let mut todo: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut cerradas = 0;
    let fin = Instant::now() + Duration::from_secs(10);
    while cerradas < 2 && Instant::now() < fin {
        let mut esta: HashMap<u64, usize> = HashMap::new();
        for s in r.espera(1000) {
            match s {
                Suceso::Abre(c) => assert!(todo.insert(c, vec![]).is_none()),
                Suceso::Llega(c, b) => {
                    *esta.entry(c).or_default() += b.len();
                    todo.get_mut(&c).unwrap().extend(b);
                }
                Suceso::Cierra(_) => cerradas += 1,
            }
        }
        assert!(esta.values().all(|n| *n <= 1000));
    }
    pesado.join().unwrap();
    poco.join().unwrap();
    let mut v: Vec<Vec<u8>> = todo.into_values().collect();
    v.sort_by_key(Vec::len);
    assert_eq!(v[0], b"letra a letra");
    assert_eq!(v[1].len(), 300_000);
}

/// El que se va de golpe (con algo suyo sin leer) solo se cierra a sí mismo.
#[test]
fn el_que_se_va_de_golpe() {
    let (mut r, p) = abre(Limites::default());
    let (a, mut b) = (llama(p), llama(p));
    let mut abiertas = 0;
    while abiertas < 2 {
        abiertas += r.espera(5000).len();
    }
    r.manda(1, b"no lo leas").unwrap();
    std::thread::sleep(Duration::from_millis(20));
    drop(a);
    assert_eq!(r.espera(5000), [Suceso::Cierra(1)]);
    for _ in 0..5 {
        let _ = r.manda(1, &[0; 1000]);
    }
    r.manda(2, b"sigues").unwrap();
    let mut v = [0; 6];
    b.read_exact(&mut v).unwrap();
    assert_eq!(&v, b"sigues");
}

/// Al acabar sale lo pendiente, y la puerta queda libre.
#[test]
fn al_acabar() {
    let (mut r, p) = abre(Limites::default());
    let mut c = llama(p);
    assert_eq!(r.espera(5000), [Suceso::Abre(1)]);
    r.manda(1, &vec![9; 8_000_000]).unwrap();
    let h = std::thread::spawn(move || {
        let mut v = vec![];
        c.read_to_end(&mut v).unwrap();
        v.len()
    });
    r.acaba();
    assert_eq!(h.join().unwrap(), 8_000_000);
    let mut otra = Red::nueva(Limites::default()).unwrap();
    otra.escucha(p as u64, &deja("Listen"), None).unwrap();
}
