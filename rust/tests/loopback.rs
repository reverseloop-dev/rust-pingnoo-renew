use std::net::Ipv4Addr;
use std::time::Duration;

use pingnoo_renew::icmp::{echo_request, parse_echo, ECHO_REPLY};
use pingnoo_renew::socket::IcmpSocket;

#[test]
fn loopback_echo_reply() {
    let Ok(sock) = IcmpSocket::open() else {
        eprintln!("skip: socket ICMP non disponibile");
        return;
    };

    sock.set_ttl(1).expect("IP_TTL");
    let sent = sock
        .send(&echo_request(1, b"0123456789abcdef"), Ipv4Addr::LOCALHOST)
        .expect("sendto 127.0.0.1");
    assert_eq!(sent, 24, "short sendto");

    let ready = sock.poll(Duration::from_secs(2)).expect("poll");
    assert!(
        ready.normal,
        "socket opened but no echo reply on 127.0.0.1 within 2 s (error queue: {})",
        ready.error
    );

    let (from, data) = sock.recv().expect("recvmsg");
    assert_eq!(from, Ipv4Addr::LOCALHOST);
    let echo = parse_echo(&data).expect("not an ICMP echo reply");
    assert_eq!(data[0], ECHO_REPLY);
    assert_eq!(echo.seq, 1);
}
