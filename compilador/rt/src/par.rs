//! `par for` (F6): reparte un rango entre los hilos de un grupo que se crea una vez.
//!
//! El rango se parte en trozos que los hilos cogen en orden. Las reglas del lenguaje (E1201-E1204) hacen que dé igual
//! quién haga cada uno. Si una vuelta falla, su trozo espera a que acaben los anteriores: así el fallo que se escribe
//! es siempre el de la primera vuelta que falla, como en el intérprete.

/// Lo compilado: hace las vueltas `[desde, hasta)` con lo que haya en `entorno`.
pub type CuerpoPar = unsafe extern "C" fn(entorno: *const u8, desde: u64, hasta: u64);

#[cfg(target_family = "wasm")]
mod hilos {
    use super::CuerpoPar;

    pub fn repartir(cuerpo: CuerpoPar, entorno: *const u8, desde: u64, n: u64) {
        unsafe { cuerpo(entorno, desde, desde.wrapping_add(n)) }
    }

    pub fn espera_anteriores() {}
}

#[cfg(not(target_family = "wasm"))]
mod hilos {
    use super::CuerpoPar;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, OnceLock};

    /// La de un programa principal en Linux (8 MB) y holgura: caben las 2000 llamadas anidadas de R0009.
    const PILA: usize = 16 << 20;
    /// Trozos por hilo: más de uno, para que un trozo pesado no deje parados a los demás.
    const TROZOS: usize = 8;

    struct Trabajo {
        cuerpo: CuerpoPar,
        entorno: *const u8,
        desde: u64,
        n: u64,
        trozos: usize,
        siguiente: AtomicUsize,
        /// Qué trozos han acabado, y cuántos.
        hechos: Mutex<(Vec<bool>, usize)>,
        avisa: Condvar,
    }

    // `entorno` es de la pila de quien llama a `pacto_par`, que no vuelve hasta que acaban todos los trozos; un hilo
    // que llegue tarde no encuentra trozos y no lo mira.
    unsafe impl Send for Trabajo {}
    unsafe impl Sync for Trabajo {}

    struct Grupo {
        hilos: usize,
        /// El último trabajo y su número de orden.
        trabajo: Mutex<(u64, Option<Arc<Trabajo>>)>,
        hay: Condvar,
    }

    thread_local! {
        /// El trozo que hace este hilo.
        static TROZO: Cell<Option<(*const Trabajo, usize)>> = const { Cell::new(None) };
    }

    /// Cuántos hilos: `PACTO_HILOS` o los núcleos de la máquina.
    fn cuantos() -> usize {
        std::env::var("PACTO_HILOS").ok().and_then(|v| v.parse().ok()).filter(|n| *n > 0)
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
    }

    fn grupo() -> &'static Grupo {
        static GRUPO: OnceLock<Grupo> = OnceLock::new();
        static LANZADOS: OnceLock<()> = OnceLock::new();
        let g = GRUPO.get_or_init(|| Grupo { hilos: cuantos(), trabajo: Mutex::new((0, None)), hay: Condvar::new() });
        LANZADOS.get_or_init(|| {
            for _ in 1..g.hilos {
                // Si el sistema no da más hilos, se sigue con los que haya: quien llama también trabaja.
                if std::thread::Builder::new().stack_size(PILA).spawn(|| trabajar(g)).is_err() {
                    break;
                }
            }
        });
        g
    }

    fn trabajar(g: &'static Grupo) {
        let mut visto = 0;
        loop {
            let t = {
                let mut m = g.trabajo.lock().unwrap();
                while m.0 == visto || m.1.is_none() {
                    m = g.hay.wait(m).unwrap();
                }
                visto = m.0;
                m.1.clone().unwrap()
            };
            hacer(&t);
        }
    }

    /// Hace trozos hasta que no quedan.
    fn hacer(t: &Trabajo) {
        loop {
            let k = t.siguiente.fetch_add(1, Ordering::Relaxed);
            if k >= t.trozos {
                return;
            }
            let borde = |k: usize| t.desde.wrapping_add((t.n as u128 * k as u128 / t.trozos as u128) as u64);
            TROZO.set(Some((t, k)));
            unsafe { (t.cuerpo)(t.entorno, borde(k), borde(k + 1)) };
            TROZO.set(None);
            crate::memoria::vuelca_cuentas();
            let mut h = t.hechos.lock().unwrap();
            h.0[k] = true;
            h.1 += 1;
            t.avisa.notify_all();
        }
    }

    pub fn repartir(cuerpo: CuerpoPar, entorno: *const u8, desde: u64, n: u64) {
        // Un `par for` dentro de otro se hace en el hilo que lo encuentra: los demás ya están ocupados.
        if n < 2 || TROZO.get().is_some() || grupo().hilos == 1 {
            return unsafe { cuerpo(entorno, desde, desde.wrapping_add(n)) };
        }
        let g = grupo();
        let trozos = n.min((g.hilos * TROZOS) as u64) as usize;
        let t = Arc::new(Trabajo {
            cuerpo, entorno, desde, n, trozos,
            siguiente: AtomicUsize::new(0),
            hechos: Mutex::new((vec![false; trozos], 0)),
            avisa: Condvar::new(),
        });
        {
            let mut m = g.trabajo.lock().unwrap();
            m.0 += 1;
            m.1 = Some(t.clone());
            g.hay.notify_all();
        }
        hacer(&t);
        let mut h = t.hechos.lock().unwrap();
        while h.1 < trozos {
            h = t.avisa.wait(h).unwrap();
        }
        drop(h);
        g.trabajo.lock().unwrap().1 = None;
    }

    /// Antes de parar el programa por un fallo: si es en un trozo, espera a que acaben los anteriores. Si uno de ellos
    /// falla, es él quien para el programa y esta espera no acaba.
    pub fn espera_anteriores() {
        let Some((t, k)) = TROZO.get() else { return };
        let t = unsafe { &*t };
        let mut h = t.hechos.lock().unwrap();
        while !h.0[..k].iter().all(|x| *x) {
            h = t.avisa.wait(h).unwrap();
        }
    }

    pub fn dentro() -> bool {
        TROZO.get().is_some()
    }
}

pub(crate) use hilos::espera_anteriores;
#[cfg(not(target_family = "wasm"))]
pub(crate) use hilos::dentro;

/// Hace las `n` vueltas que empiezan en `desde`, repartidas entre los hilos.
///
/// # Safety
/// `cuerpo` y `entorno` son los que pone el compilador para un mismo `par for`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_par(cuerpo: CuerpoPar, entorno: *const u8, desde: u64, n: u64) {
    if n > 0 {
        hilos::repartir(cuerpo, entorno, desde, n);
    }
}
