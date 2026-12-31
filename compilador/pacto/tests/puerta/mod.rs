//! Puertas para las pruebas de red.

use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};

static VAN: AtomicU32 = AtomicU32::new(0);

/// Una puerta que nadie usa, para dársela a otro programa. Está por debajo de las que Linux reparte solas (desde la
/// 32768): una de esas se la puede quedar cualquiera entre que se mira y el programa la abre.
pub fn libre() -> u16 {
    loop {
        let n = std::process::id().wrapping_mul(61).wrapping_add(VAN.fetch_add(1, Ordering::Relaxed));
        let p = 20000 + (n % 12000) as u16;
        if TcpListener::bind(("127.0.0.1", p)).is_ok() {
            return p;
        }
    }
}
