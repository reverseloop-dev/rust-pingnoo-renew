//! Sonde applicative (HTTP/HTTPS e DNS) oltre al ping ICMP.

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::HopData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeKind {
    Http,
    Dns,
}

impl ProbeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Dns => "DNS",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Dns => "dns",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "http" => Some(Self::Http),
            "dns" => Some(Self::Dns),
            _ => None,
        }
    }
}

pub struct ProbeSeries {
    pub kind: ProbeKind,
    pub target: String,
    pub data: HopData,
}

#[derive(Clone, Copy, Debug)]
pub struct ExtraSample {
    pub kind: ProbeKind,
    pub t: f64,
    pub rtt: Option<f64>,
}

/// Tempo di risposta applicativo (secondi). Qualunque status HTTP conta come risposta.
pub fn http_probe(url: &str, timeout: Duration) -> Option<f64> {
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    let started = Instant::now();
    let result = match agent.head(url).call() {
        Err(ureq::Error::Status(code, _)) if code == 405 || code == 501 => agent.get(url).call(),
        other => other,
    };
    let elapsed = started.elapsed().as_secs_f64();
    match result {
        Ok(_) | Err(ureq::Error::Status(_, _)) => Some(elapsed),
        Err(_) => None,
    }
}

pub fn parse_nameserver(text: &str) -> Option<Ipv4Addr> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("nameserver") {
            if let Some(ip) = parts.next().and_then(|tok| tok.parse::<Ipv4Addr>().ok()) {
                return Some(ip);
            }
        }
    }
    None
}

/// Stima la PMTU del percorso via UDP con DF (`IP_PMTUDISC_DO`), senza root.
/// `None` su timeout o errore.
pub fn mtu_probe(target: Ipv4Addr, timeout: Duration) -> Option<u16> {
    // SAFETY: la funzione chiama solo syscall libc con buffer della dimensione giusta.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return None;
    }
    let result = unsafe { mtu_probe_fd(fd, target, timeout) };
    unsafe { libc::close(fd) };
    result
}

unsafe fn mtu_probe_fd(fd: libc::c_int, target: Ipv4Addr, timeout: Duration) -> Option<u16> {
    let one: libc::c_int = 1;
    let ptr = std::ptr::addr_of!(one).cast::<libc::c_void>();
    let len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    if libc::setsockopt(fd, libc::IPPROTO_IP, libc::IP_RECVERR, ptr, len) != 0 {
        return None;
    }
    let do_flag: libc::c_int = libc::IP_PMTUDISC_DO;
    if libc::setsockopt(
        fd,
        libc::IPPROTO_IP,
        libc::IP_MTU_DISCOVER,
        std::ptr::addr_of!(do_flag).cast::<libc::c_void>(),
        len,
    ) != 0
    {
        return None;
    }

    let mut addr: libc::sockaddr_in = std::mem::zeroed();
    addr.sin_family = libc::AF_INET as libc::sa_family_t;
    addr.sin_port = 33434u16.to_be();
    addr.sin_addr = libc::in_addr {
        s_addr: u32::from_ne_bytes(target.octets()),
    };
    if libc::connect(
        fd,
        std::ptr::addr_of!(addr).cast::<libc::sockaddr>(),
        std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
    ) != 0
    {
        return None;
    }

    let payload = [0u8; 1472];
    let sent = libc::send(fd, payload.as_ptr().cast(), payload.len(), 0);
    if sent < 0 {
        let err = std::io::Error::last_os_error().raw_os_error();
        if err == Some(libc::EMSGSIZE) {
            let mut mtu: libc::c_int = 0;
            let mut mtu_len = len;
            if libc::getsockopt(
                fd,
                libc::IPPROTO_IP,
                libc::IP_MTU,
                std::ptr::addr_of_mut!(mtu).cast::<libc::c_void>(),
                &mut mtu_len,
            ) == 0
            {
                return Some(mtu.clamp(576, 65535) as u16);
            }
        }
        return None;
    }

    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN | libc::POLLERR,
        revents: 0,
    };
    let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    if libc::poll(std::ptr::addr_of_mut!(pfd), 1, ms) <= 0 {
        return None;
    }

    let mut data = [0u8; 1];
    let mut iov = libc::iovec {
        iov_base: data.as_mut_ptr().cast(),
        iov_len: data.len(),
    };
    // Allineato per cmsghdr.
    let mut cmsg_buf = [0u64; 16];
    let mut msg: libc::msghdr = std::mem::zeroed();
    msg.msg_iov = std::ptr::addr_of_mut!(iov);
    msg.msg_iovlen = 1;
    msg.msg_control = cmsg_buf.as_mut_ptr().cast();
    msg.msg_controllen = std::mem::size_of_val(&cmsg_buf) as _;
    if libc::recvmsg(fd, std::ptr::addr_of_mut!(msg), libc::MSG_ERRQUEUE) < 0 {
        return None;
    }
    let mut cmsg = libc::CMSG_FIRSTHDR(std::ptr::addr_of!(msg));
    while !cmsg.is_null() {
        if (*cmsg).cmsg_level == libc::IPPROTO_IP && (*cmsg).cmsg_type == libc::IP_RECVERR {
            let ee = std::ptr::read_unaligned(
                libc::CMSG_DATA(cmsg).cast::<libc::sock_extended_err>(),
            );
            if ee.ee_origin == libc::SO_EE_ORIGIN_ICMP && ee.ee_type == 3 {
                if ee.ee_code == 4 {
                    // FRAG_NEEDED: ee_info è la MTU del next-hop.
                    return Some(ee.ee_info.clamp(576, 1500) as u16);
                }
                if ee.ee_code == 3 {
                    // PORT_UNREACH: il pacchetto da 1472 è arrivato intero.
                    // payload 1472 arrivato intero: l'MTU del percorso è almeno 1500; riporto 1500.
                    return Some(1500);
                }
            }
            return None;
        }
        cmsg = libc::CMSG_NXTHDR(std::ptr::addr_of!(msg), cmsg);
    }
    None
}

pub fn dns_resolver() -> Option<Ipv4Addr> {
    let text = std::fs::read_to_string("/etc/resolv.conf").ok()?;
    parse_nameserver(&text)
}

fn build_query(id: u16, name: &str) -> Option<Vec<u8>> {
    let mut query = Vec::with_capacity(32);
    query.extend_from_slice(&id.to_be_bytes());
    query.extend_from_slice(&[0x01, 0x00]); // RD
    query.extend_from_slice(&[0, 1]); // QDCOUNT
    query.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // AN/NS/AR
    let trimmed = name.trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return None;
        }
        query.push(bytes.len() as u8);
        query.extend_from_slice(bytes);
    }
    query.push(0);
    query.extend_from_slice(&[0, 1, 0, 1]); // QTYPE A, QCLASS IN
    Some(query)
}

/// Latenza del resolver (secondi) su una query A; `None` su timeout o errore.
pub fn dns_probe(server: Ipv4Addr, name: &str, timeout: Duration) -> Option<f64> {
    dns_probe_addr((server, 53).into(), name, timeout)
}

fn dns_probe_addr(server: std::net::SocketAddr, name: &str, timeout: Duration) -> Option<f64> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let id = (std::process::id() as u16).wrapping_add(nanos as u16);
    let query = build_query(id, name)?;
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    let started = Instant::now();
    let deadline = started + timeout;
    socket.send_to(&query, server).ok()?;
    let mut buf = [0u8; 512];
    loop {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        socket.set_read_timeout(Some(remaining)).ok()?;
        let (len, from) = socket.recv_from(&mut buf).ok()?;
        if from == server && len >= 12 && buf[0..2] == id.to_be_bytes() && buf[2] & 0x80 != 0 {
            return Some(started.elapsed().as_secs_f64());
        }
    }
}

pub fn spawn_extra(
    f: impl Fn() -> Option<f64> + Send + 'static,
    kind: ProbeKind,
    interval: Duration,
    started: Instant,
    tx: Sender<ExtraSample>,
    stop_rx: Receiver<()>,
) {
    std::thread::spawn(move || loop {
        let rtt = f();
        let t = started.elapsed().as_secs_f64();
        if tx.send(ExtraSample { kind, t, rtt }).is_err() {
            break;
        }
        match stop_rx.recv_timeout(interval) {
            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn probe_kind_roundtrip() {
        for kind in [ProbeKind::Http, ProbeKind::Dns] {
            assert_eq!(ProbeKind::parse(kind.key()), Some(kind));
            assert!(!kind.label().is_empty());
        }
        assert_eq!(ProbeKind::Http.label(), "HTTP");
        assert_eq!(ProbeKind::Dns.label(), "DNS");
        assert_eq!(ProbeKind::parse("nope"), None);
    }

    #[test]
    fn parse_nameserver_takes_first_ipv4_line() {
        let text = "# comment\nsearch lan\nnameserver 9.9.9.9\nnameserver 1.1.1.1\n";
        assert_eq!(parse_nameserver(text), Some(Ipv4Addr::new(9, 9, 9, 9)));
        assert_eq!(parse_nameserver("nameserver 1.1.1.1\n"), Some(Ipv4Addr::new(1, 1, 1, 1)));
        assert_eq!(parse_nameserver("search lan\n"), None);
        assert_eq!(parse_nameserver(""), None);
        // IPv6 first, then IPv4: skip the IPv6 and take the IPv4.
        let mixed = "nameserver 2a00:1450:4001::1\nnameserver 127.0.0.53\n";
        assert_eq!(parse_nameserver(mixed), Some(Ipv4Addr::new(127, 0, 0, 53)));
        assert_eq!(
            parse_nameserver("nameserver ::1\nnameserver 127.0.0.53\n"),
            Some(Ipv4Addr::new(127, 0, 0, 53))
        );
        assert_eq!(parse_nameserver("nameserver ::1\nnameserver 2a00::1\n"), None);
    }

    #[test]
    fn mtu_probe_localhost_closed_port_is_1500() {
        assert_eq!(
            mtu_probe(Ipv4Addr::LOCALHOST, Duration::from_secs(1)),
            Some(1500)
        );
    }

    #[test]
    fn mtu_probe_unreachable_does_not_panic() {
        // TEST-NET-1: instradato o no, deve solo terminare entro il timeout senza panic.
        let _ = mtu_probe(Ipv4Addr::new(192, 0, 2, 1), Duration::from_millis(200));
    }

    #[test]
    fn http_probe_local_server() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.flush();
            }
        });
        let url = format!("http://{addr}/");
        assert!(http_probe(&url, Duration::from_secs(2)).is_some());

        // A closed port: bind, take the port, drop the listener.
        let closed = TcpListener::bind("127.0.0.1:0").expect("bind");
        let closed_addr = closed.local_addr().expect("addr");
        drop(closed);
        let url = format!("http://{closed_addr}/");
        assert!(http_probe(&url, Duration::from_millis(500)).is_none());
    }

    #[test]
    fn dns_probe_fake_responder_and_timeout() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = server.local_addr().expect("addr");
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            if let Ok((len, from)) = server.recv_from(&mut buf) {
                if len >= 12 {
                    // Copy the ID and answer with QR=1.
                    let mut reply = buf[..len].to_vec();
                    reply[2] |= 0x80;
                    let _ = server.send_to(&reply, from);
                }
            }
        });
        assert!(dns_probe_addr(addr, "example.com", Duration::from_millis(500)).is_some());

        let silent = UdpSocket::bind("127.0.0.1:0").expect("bind");
        let silent_addr = silent.local_addr().expect("addr");
        drop(silent);
        assert!(dns_probe_addr(silent_addr, "example.com", Duration::from_millis(200)).is_none());
    }

    #[test]
    fn dns_probe_ignores_replies_from_other_senders() {
        let server = UdpSocket::bind("127.0.0.1:0").expect("bind");
        let server_addr = server.local_addr().expect("addr");
        let other = UdpSocket::bind("127.0.0.1:0").expect("bind");
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            if let Ok((len, from)) = server.recv_from(&mut buf) {
                if len >= 12 {
                    let mut reply = buf[..len].to_vec();
                    reply[2] |= 0x80;
                    let _ = other.send_to(&reply, from);
                }
            }
        });
        assert!(
            dns_probe_addr(server_addr, "example.com", Duration::from_millis(200)).is_none()
        );
    }
}
