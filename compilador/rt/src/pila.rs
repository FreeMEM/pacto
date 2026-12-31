//! La pila de cada hilo de un programa: grande y, si se llena, el programa para con R0009 en vez de caerse.
//!
//! El IR lleva `"probe-stack"`: una función que reserva más de una página las toca todas al entrar. Sin eso, un `Array`
//! que se reserva y no se usa saltaba la guarda, y la función escribía en la pila de otro hilo. Tocar la guarda es un
//! SIGSEGV, y aquí se convierte en el fallo de siempre.

/// La `main` de C de un programa: arranca, llama a la de Pacto y dice con qué código se sale.
pub type Principal = unsafe extern "C" fn(i32, *const *const libc::c_char) -> i32;

/// Lanza el programa con una pila grande, que la del sistema suele ser de 8 MB. Mejor la del hilo principal, agrandada: en
/// otro hilo, reservar memoria va más despacio (`ordenar`, de `bancos/`, tardaba un 10 % más).
///
/// # Safety
/// `argv` tiene `argc` cadenas C válidas.
#[cfg(not(target_family = "wasm"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_en_su_pila(principal: Principal, argc: i32, argv: *const *const libc::c_char) -> i32 {
    use std::sync::atomic::{AtomicI32, Ordering};
    if nativa::agranda() {
        return unsafe { principal(argc, argv) };
    }
    static SALE: AtomicI32 = AtomicI32::new(0);
    let argv_ = argv as usize;
    let h = hilo(move || SALE.store(unsafe { principal(argc, argv_ as *const *const libc::c_char) }, Ordering::Relaxed));
    match h {
        Some(h) => {
            unsafe { libc::pthread_join(h, std::ptr::null_mut()) };
            SALE.load(Ordering::Relaxed)
        }
        // Si el sistema no da ni un hilo, con la pila que haya.
        None => unsafe { principal(argc, argv) },
    }
}

/// En WASM no hay hilos: la pila la fija el enlazador, debajo de todo lo demás, y salirse de ella para el programa.
///
/// # Safety
/// `argv` tiene `argc` cadenas C válidas.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pacto_en_su_pila(principal: Principal, argc: i32, argv: *const *const libc::c_char) -> i32 {
    unsafe { principal(argc, argv) }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) use nativa::hilo;

#[cfg(not(target_family = "wasm"))]
mod nativa {
    use std::cell::Cell;
    use std::mem::zeroed;
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    /// Lo que se le pide al sistema para una pila, la misma para todos los hilos: un `par for` no puede fallar según a
    /// quién le toque cada trozo. Solo ocupa memoria lo que se usa. Si no la da, se le pide menos.
    const TAMANOS: [usize; 3] = [1 << 28, 1 << 26, 1 << 24];
    /// Más de una página: lo que viene de C no siempre las toca todas.
    const GUARDA: usize = 1 << 20;
    /// La pila donde corre `en_fallo`, que ya no puede usar la llena.
    const DE_AVISO: usize = 1 << 16;

    thread_local! {
        /// Dónde está la guarda de este hilo.
        static LA_GUARDA: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    }

    /// Lo que hacía cada señal antes de `en_fallo`.
    static ANTES: OnceLock<[(i32, libc::sigaction); 2]> = OnceLock::new();

    /// Agranda la pila del hilo principal, que en Linux crece sola hasta donde deje `ulimit -s`: se sube el límite, se hace
    /// crecer de una vez y se deja como estaba, que lo heredan los programas que este lance. `false` si no se ha podido.
    pub(super) fn agranda() -> bool {
        let aqui = 0u8;
        let abajo = ((&raw const aqui as usize) & !4095).saturating_sub(TAMANOS[0]);
        unsafe {
            // Que el sistema dé tanta memoria, y que no haya nada donde va a llegar: allí se deja la guarda, para que pare en
            // el mismo sitio aunque `ulimit -s` diga que no hay límite.
            let (desde, tam) = ((abajo - GUARDA) as *mut libc::c_void, GUARDA + 4096);
            let (leer, suya) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS);
            let cabe = libc::mmap(null_mut(), TAMANOS[0], leer, suya, -1, 0);
            if cabe == libc::MAP_FAILED {
                return false;
            }
            libc::munmap(cabe, TAMANOS[0]);
            let hueco = libc::mmap(desde, tam, libc::PROT_NONE, suya | libc::MAP_FIXED_NOREPLACE, -1, 0);
            if hueco == libc::MAP_FAILED {
                return false;
            }
            let mut antes: libc::rlimit = zeroed();
            if hueco != desde || libc::getrlimit(libc::RLIMIT_STACK, &mut antes) != 0 {
                libc::munmap(hueco, tam);
                return false;
            }
            libc::munmap(abajo as *mut libc::c_void, 4096);
            libc::setrlimit(libc::RLIMIT_STACK, &libc::rlimit { rlim_cur: antes.rlim_max, ..antes });
            // Lo escribe el sistema, y no este programa: si la pila no puede crecer (qemu, por ejemplo), da un error y no
            // una caída. `libc::getrandom` no vale, que a veces escribe sin entrar en el sistema.
            let crece = libc::syscall(libc::SYS_getrandom, abajo, 1usize, libc::GRND_NONBLOCK) == 1;
            libc::setrlimit(libc::RLIMIT_STACK, &antes);
            if crece {
                vigila(abajo - GUARDA, abajo);
            } else {
                libc::munmap(desde, GUARDA);
            }
            crece
        }
    }

    type Cuerpo = Box<dyn FnOnce() + Send>;

    /// Un hilo con su pila vigilada.
    pub(crate) fn hilo(f: impl FnOnce() + Send + 'static) -> Option<libc::pthread_t> {
        let cuerpo: *mut Cuerpo = Box::into_raw(Box::new(Box::new(f)));
        for tam in TAMANOS {
            unsafe {
                let (mut a, mut h): (libc::pthread_attr_t, libc::pthread_t) = (zeroed(), zeroed());
                libc::pthread_attr_init(&mut a);
                libc::pthread_attr_setstacksize(&mut a, tam);
                libc::pthread_attr_setguardsize(&mut a, GUARDA);
                let mal = libc::pthread_create(&mut h, &a, empieza, cuerpo.cast());
                libc::pthread_attr_destroy(&mut a);
                if mal == 0 {
                    return Some(h);
                }
            }
        }
        drop(unsafe { Box::from_raw(cuerpo) });
        None
    }

    extern "C" fn empieza(cuerpo: *mut libc::c_void) -> *mut libc::c_void {
        unsafe {
            let mut a: libc::pthread_attr_t = zeroed();
            if libc::pthread_getattr_np(libc::pthread_self(), &mut a) == 0 {
                let (mut abajo, mut tam, mut guarda) = (null_mut(), 0, 0);
                libc::pthread_attr_getstack(&a, &mut abajo, &mut tam);
                libc::pthread_attr_getguardsize(&a, &mut guarda);
                libc::pthread_attr_destroy(&mut a);
                // Según la versión de glibc, la guarda está justo debajo de `abajo` o justo encima.
                vigila((abajo as usize).saturating_sub(guarda), abajo as usize + guarda);
            }
            let f = Box::from_raw(cuerpo.cast::<Cuerpo>());
            f();
        }
        null_mut()
    }

    /// Apunta dónde está la guarda de este hilo y prepara lo que hará falta si se toca.
    fn vigila(desde: usize, hasta: usize) {
        LA_GUARDA.set((desde, hasta));
        unsafe {
            let otra = libc::mmap(null_mut(), DE_AVISO, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
            if otra == libc::MAP_FAILED {
                return;
            }
            libc::sigaltstack(&libc::stack_t { ss_sp: otra, ss_flags: 0, ss_size: DE_AVISO }, null_mut());
            ANTES.get_or_init(|| [libc::SIGSEGV, libc::SIGBUS].map(|s| {
                let mut antes: libc::sigaction = zeroed();
                libc::sigaction(s, std::ptr::null(), &mut antes);
                (s, antes)
            }));
            for s in [libc::SIGSEGV, libc::SIGBUS] {
                let mut nueva: libc::sigaction = zeroed();
                nueva.sa_sigaction = en_fallo as *const () as usize;
                nueva.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigaction(s, &nueva, null_mut());
            }
        }
    }

    /// El programa ha tocado donde no podía. Si es la guarda de su pila, R0009; si no, no es cosa nuestra: se deja la
    /// señal como estaba y, al volver, falla otra vez como si esto no existiera.
    extern "C" fn en_fallo(senal: i32, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
        let donde = unsafe { (*info).si_addr() } as usize;
        let (a, b) = LA_GUARDA.get();
        if (a..b).contains(&donde) {
            crate::trampa::pila_llena();
        }
        for (s, antes) in ANTES.get().into_iter().flatten() {
            if *s == senal {
                unsafe { libc::sigaction(senal, antes, null_mut()) };
            }
        }
    }
}
