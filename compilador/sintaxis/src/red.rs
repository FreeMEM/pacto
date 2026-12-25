//! La red, para la llave `Key[Listen]`: lo mismo interpretado (`ejecutar`) que compilado (`rt`).
//!
//! Una `Red` lleva las conexiones de un programa. Cada una es un número que no se repite. `espera` da de una vez todo lo que
//! ha pasado; `manda` no espera nunca. Los límites los pone quien la crea, no el programa.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Dónde deja escuchar el sistema.
#[derive(Debug, Clone, PartialEq)]
pub struct Permiso {
    /// Las direcciones en las que se abre la puerta.
    en: Vec<IpAddr>,
    /// Solo esa puerta.
    puerta: Option<u16>,
}

/// Lo que ha pasado en una conexión.
#[derive(Debug, Clone, PartialEq)]
pub enum Suceso {
    Abre(u64),
    Llega(u64, Vec<u8>),
    /// El otro no va a mandar más. Lo que se le mande antes de volver a esperar aún le llega, si sigue ahí.
    Cierra(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fallo {
    EnUso,
    Negada,
    Cerrada,
    NoVale(String),
}

#[derive(Debug, Clone)]
pub struct Limites {
    /// Conexiones a la vez: las demás esperan en la cola del sistema.
    pub conexiones: usize,
    /// Bytes de cada conexión en cada espera: el resto se queda en el sistema.
    pub lee: usize,
    /// Bytes sin salir a partir de los que mandar más cierra la conexión.
    pub pendiente: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites { conexiones: 1024, lee: 64 << 10, pendiente: 1 << 20 }
    }
}

/// Lo que sigue a `--allow`, si es de esta llave: `Listen`, `Listen=8080` o `Listen=0.0.0.0:8080`. Sin dirección, solo se
/// escucha en esta máquina.
pub fn permiso(escrito: &str) -> Option<Result<Permiso, String>> {
    let aqui = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)];
    if escrito == "Listen" {
        return Some(Ok(Permiso { en: aqui, puerta: None }));
    }
    let donde = escrito.strip_prefix("Listen=")?;
    let p = if let Ok(p) = donde.parse::<u16>() {
        Permiso { en: aqui, puerta: Some(p) }
    } else if let Ok(a) = donde.parse::<SocketAddr>() {
        Permiso { en: vec![a.ip()], puerta: Some(a.port()) }
    } else {
        return Some(Err(format!("no entiendo '{escrito}': es Listen, Listen=8080 o Listen=0.0.0.0:8080")));
    };
    Some(if p.puerta == Some(0) { Err("la puerta 0 no existe: van de 1 a 65535".into()) } else { Ok(p) })
}

/// Los permisos de esta llave entre todo lo que va detrás de cada `--allow`. Sin ninguno, no se concede.
pub fn permisos(conceder: &[String]) -> Result<Vec<Permiso>, String> {
    conceder.iter().filter_map(|k| permiso(k)).collect()
}

/// `restrict` de una llave: su límite es 0 si vale para todas las puertas, o la única que abre (-1, una que no existe).
/// `None` si la llave no llega a tanto.
pub fn limita(limite: i32, puerta: u64) -> Option<i32> {
    let nuevo = u16::try_from(puerta).ok().filter(|p| *p > 0).map_or(-1, i32::from);
    (limite == 0 || limite == nuevo).then_some(nuevo)
}

/// La red de un programa en marcha: lo que se le ha concedido y sus conexiones, que no hay hasta que escucha.
#[derive(Default)]
pub struct EnMarcha {
    pub permisos: Vec<Permiso>,
    red: Option<Red>,
}

impl EnMarcha {
    pub const fn nueva() -> EnMarcha {
        EnMarcha { permisos: vec![], red: None }
    }

    pub fn escucha(&mut self, limite: i32, puerta: u64) -> Result<(), Fallo> {
        if self.red.is_none() {
            self.red = Some(Red::nueva(Limites::default())?);
        }
        self.red.as_mut().map_or(Ok(()), |r| r.escucha(puerta, &self.permisos, limite))
    }

    pub fn manda(&mut self, con: u64, bytes: &[u8]) -> Result<(), Fallo> {
        self.red.as_mut().map_or(Err(Fallo::Cerrada), |r| r.manda(con, bytes))
    }

    pub fn cierra(&mut self, con: u64) {
        if let Some(r) = &mut self.red {
            r.cierra(con);
        }
    }

    pub fn espera(&mut self, ms: u64) -> Vec<Suceso> {
        match &mut self.red {
            Some(r) => r.espera(ms),
            None => {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                vec![]
            }
        }
    }

    /// Al acabar bien el programa.
    pub fn acaba(&mut self) {
        if let Some(mut r) = self.red.take() {
            r.acaba();
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::Red;

#[cfg(target_os = "linux")]
mod linux {
    use super::{Fallo, Limites, Permiso, Suceso};
    use std::collections::HashMap;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::time::{Duration, Instant};

    /// Cuánto se espera a que el otro lea lo último y cierre, después de cerrar nosotros.
    const DESPEDIDA: Duration = Duration::from_secs(2);
    /// Cuánto se espera sin que salga nada de lo pendiente de una conexión que ya se ha cerrado.
    const ATASCO: Duration = Duration::from_secs(10);
    /// Los números de las puertas, para no confundirlas con conexiones.
    const PUERTA: u64 = 1 << 63;

    #[derive(PartialEq, Clone, Copy)]
    enum Va {
        Abierta,
        /// El otro ya no manda. Se quita al volver a esperar, cuando no quede nada por salir.
        SinMas,
        /// El programa la ha cerrado: sale lo pendiente y se despide.
        Cerrando,
        /// Ya no se escribe: se tira lo que llegue hasta que el otro cierre.
        Despide,
    }

    struct Conexion {
        s: TcpStream,
        va: Va,
        /// Lo que falta por salir, desde `sale`.
        cola: Vec<u8>,
        sale: usize,
        /// Hasta cuándo se la espera, si ya no es del programa.
        hasta: Option<Instant>,
        /// Lo que se le ha pedido a epoll.
        pide: u32,
    }

    impl Conexion {
        fn falta(&self) -> usize {
            self.cola.len() - self.sale
        }

        /// Escribe lo que quepa. `false` si se ha roto.
        fn empuja(&mut self) -> bool {
            while self.falta() > 0 {
                match self.s.write(&self.cola[self.sale..]) {
                    Ok(0) => return false,
                    Ok(n) => {
                        self.sale += n;
                        if self.hasta.is_some() {
                            self.hasta = Some(Instant::now() + ATASCO);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => return false,
                }
            }
            if self.falta() == 0 {
                // Lo que ocupó una respuesta grande no se guarda.
                if self.cola.capacity() > 64 << 10 { self.cola = Vec::new() } else { self.cola.clear() }
                self.sale = 0;
            } else if self.sale > self.cola.len() / 2 {
                self.cola.drain(..self.sale);
                self.sale = 0;
            }
            true
        }
    }

    pub struct Red {
        epoll: OwnedFd,
        limites: Limites,
        puertas: Vec<(TcpListener, u16)>,
        conexiones: HashMap<u64, Conexion>,
        siguiente: u64,
        /// Las puertas no miran quién llega: no caben más. Hasta cuándo, si es porque faltan descriptores.
        en_pausa: Option<Option<Instant>>,
        /// Las que se han cerrado sin que el programa lo pidiera, y aún no lo sabe.
        por_decir: Vec<u64>,
        lee: Vec<u8>,
    }

    fn fallo(e: &std::io::Error) -> Fallo {
        match e.kind() {
            ErrorKind::AddrInUse => Fallo::EnUso,
            ErrorKind::PermissionDenied => Fallo::Negada,
            _ => {
                let s = e.to_string();
                Fallo::NoVale(s.rfind(" (os error").map_or(s.clone(), |i| s[..i].to_string()))
            }
        }
    }

    /// Sube el tope de ficheros abiertos hasta lo que deje el sistema, y dice cuántas conexiones caben.
    fn caben(quiere: usize) -> usize {
        unsafe {
            let mut l: libc::rlimit = std::mem::zeroed();
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut l) != 0 {
                return quiere;
            }
            let pide = (quiere as libc::rlim_t + 64).min(l.rlim_max);
            if l.rlim_cur < pide {
                let nuevo = libc::rlimit { rlim_cur: pide, rlim_max: l.rlim_max };
                if libc::setrlimit(libc::RLIMIT_NOFILE, &nuevo) == 0 {
                    l = nuevo;
                }
            }
            quiere.min((l.rlim_cur.saturating_sub(64) as usize).max(16))
        }
    }

    impl Red {
        pub fn nueva(mut limites: Limites) -> Result<Red, Fallo> {
            limites.conexiones = caben(limites.conexiones);
            let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
            if fd < 0 {
                return Err(fallo(&std::io::Error::last_os_error()));
            }
            let lee = vec![0; limites.lee];
            Ok(Red {
                epoll: unsafe { OwnedFd::from_raw_fd(fd) },
                limites, puertas: vec![], conexiones: HashMap::new(), siguiente: 1, en_pausa: None, por_decir: vec![], lee,
            })
        }

        fn vigila(&self, op: i32, fd: RawFd, pide: u32, quien: u64) -> bool {
            let mut e = libc::epoll_event { events: pide, u64: quien };
            unsafe { libc::epoll_ctl(self.epoll.as_raw_fd(), op, fd, &mut e) == 0 }
        }

        /// Abre una puerta donde deja el último permiso que habla de ella. `limite`: el de la llave, como lo da `limita`.
        pub fn escucha(&mut self, puerta: u64, permisos: &[Permiso], limite: i32) -> Result<(), Fallo> {
            let Some(p) = u16::try_from(puerta).ok().filter(|p| *p > 0) else {
                return Err(Fallo::NoVale(format!("la puerta {puerta} no existe: van de 1 a 65535")));
            };
            let deja = permisos.iter().rev().find(|x| x.puerta.is_none_or(|q| q == p));
            let Some(permiso) = deja.filter(|_| limite == 0 || limite == i32::from(p)) else {
                return Err(Fallo::Negada);
            };
            let mut nuevas = vec![];
            for (k, ip) in permiso.en.iter().enumerate() {
                match TcpListener::bind(SocketAddr::new(*ip, p)).and_then(|l| l.set_nonblocking(true).map(|()| l)) {
                    Ok(l) => nuevas.push(l),
                    // Una máquina sin IPv6 escucha solo en la otra dirección.
                    Err(e) if k > 0 && !matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => {}
                    Err(e) => return Err(fallo(&e)),
                }
            }
            for l in nuevas {
                let pide = if self.en_pausa.is_some() { 0 } else { libc::EPOLLIN as u32 };
                if !self.vigila(libc::EPOLL_CTL_ADD, l.as_raw_fd(), pide, PUERTA | self.puertas.len() as u64) {
                    return Err(fallo(&std::io::Error::last_os_error()));
                }
                self.puertas.push((l, p));
            }
            Ok(())
        }

        /// Las puertas dejan de mirar quién llega, o vuelven a hacerlo.
        fn pausa(&mut self, nueva: Option<Option<Instant>>) {
            if nueva.is_some() != self.en_pausa.is_some() {
                let pide = if nueva.is_some() { 0 } else { libc::EPOLLIN as u32 };
                for (k, (l, _)) in self.puertas.iter().enumerate() {
                    self.vigila(libc::EPOLL_CTL_MOD, l.as_raw_fd(), pide, PUERTA | k as u64);
                }
            }
            self.en_pausa = nueva;
        }

        fn quita(&mut self, con: u64) {
            // Al soltar el descriptor, epoll lo olvida.
            if self.conexiones.remove(&con).is_some() && self.en_pausa.is_some() {
                self.pausa(None);
            }
        }

        /// Pide a epoll lo que le hace falta a una conexión según cómo va.
        fn atiende(&mut self, con: u64) {
            let Some(c) = self.conexiones.get_mut(&con) else { return };
            let lee = if matches!(c.va, Va::Abierta | Va::Despide) { libc::EPOLLIN as u32 } else { 0 };
            let pide = lee | if c.falta() > 0 { libc::EPOLLOUT as u32 } else { 0 };
            if pide != c.pide {
                c.pide = pide;
                let fd = c.s.as_raw_fd();
                self.vigila(libc::EPOLL_CTL_MOD, fd, pide, con);
            }
        }

        /// Se ha roto: si aún era del programa, se le dice.
        fn rompe(&mut self, con: u64) {
            if self.conexiones.get(&con).is_some_and(|c| c.va == Va::Abierta) {
                self.por_decir.push(con);
            }
            self.quita(con);
        }

        /// Manda unos bytes, o los guarda para cuando quepan.
        pub fn manda(&mut self, con: u64, bytes: &[u8]) -> Result<(), Fallo> {
            let tope = self.limites.pendiente;
            let Some(c) = self.conexiones.get_mut(&con).filter(|c| matches!(c.va, Va::Abierta | Va::SinMas)) else {
                return Err(Fallo::Cerrada);
            };
            // El otro no lee: no se guarda más. Una respuesta grande, si no hay nada delante, sí.
            if c.falta() >= tope {
                self.rompe(con);
                return Err(Fallo::Cerrada);
            }
            c.cola.extend_from_slice(bytes);
            if !c.empuja() {
                self.rompe(con);
                return Err(Fallo::Cerrada);
            }
            self.atiende(con);
            Ok(())
        }

        /// Cierra una conexión cuando haya salido lo pendiente. Si ya no estaba, nada.
        pub fn cierra(&mut self, con: u64) {
            let Some(c) = self.conexiones.get_mut(&con).filter(|c| matches!(c.va, Va::Abierta | Va::SinMas)) else { return };
            c.va = Va::Cerrando;
            c.hasta = Some(Instant::now() + ATASCO);
            self.despide(con);
        }

        /// Si a una que se cierra no le queda nada por salir, se dice adiós. Cerrar de golpe con algo sin leer borraría lo
        /// último que se mandó: por eso se espera un poco a que cierre el otro.
        fn despide(&mut self, con: u64) {
            if let Some(c) = self.conexiones.get_mut(&con)
                && c.va == Va::Cerrando && c.falta() == 0 {
                    if c.s.shutdown(Shutdown::Write).is_err() {
                        return self.quita(con);
                    }
                    c.va = Va::Despide;
                    c.hasta = Some(Instant::now() + DESPEDIDA);
                }
            self.atiende(con);
        }

        /// Deja entrar a los que esperan en una puerta.
        fn entran(&mut self, k: usize, salen: &mut Vec<Suceso>) {
            loop {
                if self.conexiones.len() >= self.limites.conexiones {
                    return self.pausa(Some(None));
                }
                match self.puertas[k].0.accept() {
                    Ok((s, _)) => {
                        let _ = s.set_nodelay(true);
                        let con = self.siguiente;
                        let pide = libc::EPOLLIN as u32;
                        if s.set_nonblocking(true).is_err() || !self.vigila(libc::EPOLL_CTL_ADD, s.as_raw_fd(), pide, con) {
                            continue;
                        }
                        self.siguiente += 1;
                        self.conexiones.insert(con, Conexion { s, va: Va::Abierta, cola: vec![], sale: 0, hasta: None, pide });
                        salen.push(Suceso::Abre(con));
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                    Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::ConnectionAborted) => {}
                    // Faltan descriptores o memoria: se vuelve a probar en un rato, o al cerrar otra.
                    Err(_) => return self.pausa(Some(Some(Instant::now() + Duration::from_millis(100)))),
                }
            }
        }

        /// Lee lo que haya llegado a una conexión, hasta el límite.
        fn llega(&mut self, con: u64, salen: &mut Vec<Suceso>) {
            let Some(c) = self.conexiones.get_mut(&con) else { return };
            let tira = c.va == Va::Despide;
            match c.s.read(&mut self.lee) {
                Ok(0) if tira => self.quita(con),
                Ok(0) => {
                    c.va = Va::SinMas;
                    salen.push(Suceso::Cierra(con));
                    self.atiende(con);
                }
                Ok(n) if !tira => salen.push(Suceso::Llega(con, self.lee[..n].to_vec())),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(_) => {
                    if !tira {
                        salen.push(Suceso::Cierra(con));
                    }
                    self.quita(con);
                }
            }
        }

        /// Antes de esperar: se van las que ya no mandan y no tienen nada por salir, y las que han tardado demasiado. Da
        /// cuándo toca volver a mirar.
        fn repasa(&mut self) -> Option<Instant> {
            let ahora = Instant::now();
            let fuera: Vec<u64> = self.conexiones.iter().filter(|(_, c)| c.va == Va::SinMas || c.hasta.is_some_and(|h| h <= ahora))
                .map(|(k, _)| *k).collect();
            for k in fuera {
                let c = self.conexiones.get_mut(&k).unwrap();
                if c.va == Va::SinMas && c.falta() > 0 {
                    c.va = Va::Cerrando;
                    c.hasta = Some(ahora + ATASCO);
                } else {
                    self.quita(k);
                }
            }
            if let Some(Some(h)) = self.en_pausa
                && h <= ahora {
                    self.pausa(None);
                }
            self.conexiones.values().filter_map(|c| c.hasta).chain(self.en_pausa.flatten()).min()
        }

        /// Espera a que pase algo, o `ms` milisegundos, y da todo lo que haya pasado. Lo de cada conexión, en su orden.
        pub fn espera(&mut self, ms: u64) -> Vec<Suceso> {
            let fin = Instant::now().checked_add(Duration::from_millis(ms));
            let mut salen = vec![];
            let mut hay: Vec<libc::epoll_event> = Vec::with_capacity(self.limites.conexiones + 8);
            loop {
                let toca = self.repasa();
                salen.extend(self.por_decir.drain(..).map(Suceso::Cierra));
                let ahora = Instant::now();
                let hasta = if salen.is_empty() { fin.into_iter().chain(toca).min() } else { Some(ahora) };
                // Hacia arriba: si no, el último milisegundo se pasaría dando vueltas.
                let queda = hasta.map_or(-1, |h| h.saturating_duration_since(ahora).as_micros().div_ceil(1000).min(60_000) as i32);
                let n = unsafe { libc::epoll_wait(self.epoll.as_raw_fd(), hay.as_mut_ptr(), hay.capacity() as i32, queda) };
                unsafe { hay.set_len(n.max(0) as usize) };
                for e in &hay {
                    let (quien, que) = (e.u64, e.events);
                    if quien & PUERTA != 0 {
                        self.entran((quien & !PUERTA) as usize, &mut salen);
                        continue;
                    }
                    if que & libc::EPOLLOUT as u32 != 0 {
                        let bien = self.conexiones.get_mut(&quien).is_none_or(|c| c.empuja());
                        if bien { self.despide(quien) } else { self.rompe(quien) }
                    }
                    let Some(c) = self.conexiones.get(&quien) else { continue };
                    if c.pide & libc::EPOLLIN as u32 != 0 {
                        if que & (libc::EPOLLIN | libc::EPOLLHUP | libc::EPOLLERR) as u32 != 0 {
                            self.llega(quien, &mut salen);
                        }
                    } else if que & (libc::EPOLLHUP | libc::EPOLLERR) as u32 != 0 {
                        self.rompe(quien);
                    }
                }
                salen.extend(self.por_decir.drain(..).map(Suceso::Cierra));
                if !salen.is_empty() || fin.is_some_and(|f| f <= Instant::now()) {
                    return salen;
                }
            }
        }

        /// Al acabar el programa: cierra las puertas y espera un poco a que salga lo pendiente.
        pub fn acaba(&mut self) {
            self.puertas.clear();
            let fin = Instant::now() + DESPEDIDA;
            for k in self.conexiones.keys().copied().collect::<Vec<_>>() {
                self.cierra(k);
            }
            while self.conexiones.values().any(|c| c.falta() > 0) && Instant::now() < fin {
                self.espera(20);
            }
            self.conexiones.clear();
        }

        /// Cuántas conexiones hay, también las que se están cerrando, y cuántos bytes suyos se guardan.
        pub fn cuentas(&self) -> (usize, usize) {
            (self.conexiones.len(), self.conexiones.values().map(|c| c.cola.capacity()).sum())
        }
    }
}

/// En los demás sistemas aún no hay red.
#[cfg(not(target_os = "linux"))]
pub struct Red;

#[cfg(not(target_os = "linux"))]
impl Red {
    pub fn nueva(_: Limites) -> Result<Red, Fallo> {
        Err(Fallo::NoVale("en este sistema aún no se puede escuchar en la red".into()))
    }

    pub fn escucha(&mut self, _: u64, _: &[Permiso], _: i32) -> Result<(), Fallo> {
        Err(Fallo::Negada)
    }

    pub fn manda(&mut self, _: u64, _: &[u8]) -> Result<(), Fallo> {
        Err(Fallo::Cerrada)
    }

    pub fn cierra(&mut self, _: u64) {}

    pub fn espera(&mut self, _: u64) -> Vec<Suceso> {
        vec![]
    }

    pub fn acaba(&mut self) {}
}
