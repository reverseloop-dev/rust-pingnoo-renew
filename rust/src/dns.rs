//! Reverse DNS asincrono su thread worker.

use std::net::Ipv4Addr;

pub type ResolveFn = fn(Ipv4Addr) -> Option<String>;

pub struct DnsResolver {
    tx: std::sync::mpsc::Sender<Ipv4Addr>,
    rx: std::sync::mpsc::Receiver<(Ipv4Addr, String)>,
}

impl DnsResolver {
    pub fn spawn(resolve: ResolveFn) -> Self {
        let (tx, req_rx) = std::sync::mpsc::channel::<Ipv4Addr>();
        let (res_tx, rx) = std::sync::mpsc::channel::<(Ipv4Addr, String)>();
        std::thread::spawn(move || {
            // Cache per address: a restart asks again and must get the name from here.
            let mut cache = std::collections::HashMap::new();
            while let Ok(addr) = req_rx.recv() {
                let name = cache.entry(addr).or_insert_with(|| resolve(addr));
                if let Some(name) = name {
                    if res_tx.send((addr, name.clone())).is_err() {
                        break;
                    }
                }
            }
        });
        Self { tx, rx }
    }

    pub fn spawn_default() -> Self {
        Self::spawn(resolve_via_libc)
    }

    pub fn request(&self, addr: Ipv4Addr) {
        let _ = self.tx.send(addr);
    }

    pub fn try_recv(&self) -> Option<(Ipv4Addr, String)> {
        self.rx.try_recv().ok()
    }
}

/// `s_addr` va scritto con i byte dell'indirizzo in ordine di rete in memoria.
fn sockaddr_in(addr: Ipv4Addr) -> libc::sockaddr_in {
    let mut sin: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    sin.sin_family = libc::AF_INET as libc::sa_family_t;
    sin.sin_port = 0;
    sin.sin_addr = libc::in_addr {
        s_addr: u32::from_ne_bytes(addr.octets()),
    };
    sin
}

fn resolve_via_libc(addr: Ipv4Addr) -> Option<String> {
    let sin = sockaddr_in(addr);

    let mut host = [0 as libc::c_char; 1025];
    let rc = unsafe {
        libc::getnameinfo(
            &sin as *const libc::sockaddr_in as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
            host.as_mut_ptr(),
            host.len() as libc::socklen_t,
            std::ptr::null_mut(),
            0,
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(host.as_ptr()) };
    let name = name.to_str().ok()?;
    // getnameinfo senza NI_NAMEREQD ricade sull'indirizzo numerico: non è un nome.
    if name == addr.to_string() {
        return None;
    }
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn recv_within(r: &DnsResolver, ms: u64) -> Option<(Ipv4Addr, String)> {
        let deadline = Instant::now() + Duration::from_millis(ms);
        loop {
            if let Some(v) = r.try_recv() {
                return Some(v);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn sockaddr_in_stores_network_byte_order() {
        for octets in [[1u8, 2, 3, 4], [192, 168, 1, 10]] {
            let a = Ipv4Addr::from(octets);
            assert_eq!(sockaddr_in(a).sin_addr.s_addr.to_ne_bytes(), octets);
        }
    }

    #[test]
    fn resolves_through_injected_function() {
        let r = DnsResolver::spawn(|a| {
            if a == Ipv4Addr::new(10, 0, 0, 1) {
                Some("router".into())
            } else {
                None
            }
        });
        r.request(Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(
            recv_within(&r, 2000),
            Some((Ipv4Addr::new(10, 0, 0, 1), "router".to_string()))
        );
    }

    #[test]
    fn no_name_yields_no_result() {
        let r = DnsResolver::spawn(|_| None);
        r.request(Ipv4Addr::new(10, 0, 0, 2));
        assert!(recv_within(&r, 200).is_none());
    }

    #[test]
    fn repeated_request_re_emits_known_name() {
        let r = DnsResolver::spawn(|_| Some("host".into()));
        let a = Ipv4Addr::new(10, 0, 0, 3);
        r.request(a);
        assert_eq!(recv_within(&r, 2000), Some((a, "host".to_string())));
        // A restart asks again: the worker must answer from its cache.
        r.request(a);
        assert_eq!(recv_within(&r, 2000), Some((a, "host".to_string())));
    }
}
