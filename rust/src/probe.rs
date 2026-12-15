//! Probe abstraction: the real socket-backed probe and a scripted fake.

use std::collections::VecDeque;
use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use crate::icmp::{parse_echo, ECHO_REPLY};
use crate::socket::{ErrorMsg, IcmpSocket, Ready};

pub trait Probe {
    fn set_ttl(&mut self, ttl: u32) -> io::Result<()>;
    fn send(&mut self, buf: &[u8], to: Ipv4Addr) -> io::Result<()>;
    fn poll(&mut self, timeout: Duration) -> io::Result<Ready>;
    fn recv(&mut self) -> io::Result<Option<(Ipv4Addr, Vec<u8>)>>;
    fn recv_error(&mut self) -> io::Result<Option<ErrorMsg>>;
}

/// The real probe: an ICMP ping socket, with empty queues reported as `Ok(None)`.
pub struct SocketProbe {
    socket: IcmpSocket,
}

impl SocketProbe {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            socket: IcmpSocket::open()?,
        })
    }
}

impl Probe for SocketProbe {
    fn set_ttl(&mut self, ttl: u32) -> io::Result<()> {
        self.socket.set_ttl(ttl)
    }

    fn send(&mut self, buf: &[u8], to: Ipv4Addr) -> io::Result<()> {
        self.socket.send(buf, to).map(|_| ())
    }

    fn poll(&mut self, timeout: Duration) -> io::Result<Ready> {
        self.socket.poll(timeout)
    }

    fn recv(&mut self) -> io::Result<Option<(Ipv4Addr, Vec<u8>)>> {
        nonblocking(self.socket.recv())
    }

    fn recv_error(&mut self) -> io::Result<Option<ErrorMsg>> {
        nonblocking(self.socket.recv_error())
    }
}

fn nonblocking<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}

/// What a `FakeProbe` rule answers a probe with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    Echo,
    TimeExceeded(Ipv4Addr),
    Silent,
}

/// A probe driven by `(ttl, destination, reply)` rules instead of a socket.
pub struct FakeProbe {
    rules: Vec<(u32, Ipv4Addr, Reply)>,
    ttl: u32,
    sent: Vec<(u32, Ipv4Addr, u16)>,
    replies: VecDeque<(Ipv4Addr, Vec<u8>)>,
    errors: VecDeque<ErrorMsg>,
}

impl FakeProbe {
    pub fn new(rules: Vec<(u32, Ipv4Addr, Reply)>) -> Self {
        Self {
            rules,
            ttl: 0,
            sent: Vec::new(),
            replies: VecDeque::new(),
            errors: VecDeque::new(),
        }
    }

    pub fn sent(&self) -> &[(u32, Ipv4Addr, u16)] {
        &self.sent
    }
}

impl Probe for FakeProbe {
    fn set_ttl(&mut self, ttl: u32) -> io::Result<()> {
        self.ttl = ttl;
        Ok(())
    }

    fn send(&mut self, buf: &[u8], to: Ipv4Addr) -> io::Result<()> {
        let seq = parse_echo(buf)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?
            .seq;
        self.sent.push((self.ttl, to, seq));

        let rule = self
            .rules
            .iter()
            .find(|(ttl, dest, _)| *ttl == self.ttl && *dest == to)
            .map(|(_, _, reply)| *reply);
        match rule {
            Some(Reply::Echo) => {
                let mut reply = buf.to_vec();
                reply[0] = ECHO_REPLY;
                // The kernel assigns its own id on a ping socket; never echo the request's.
                reply[4..6].copy_from_slice(&0x1234u16.to_be_bytes());
                self.replies.push_back((to, reply));
            }
            Some(Reply::TimeExceeded(offender)) => {
                self.errors.push_back(ErrorMsg {
                    offender,
                    ee_type: 11,
                    ee_code: 0,
                    payload: buf.to_vec(),
                });
            }
            Some(Reply::Silent) | None => {}
        }
        Ok(())
    }

    fn poll(&mut self, _timeout: Duration) -> io::Result<Ready> {
        Ok(Ready {
            normal: !self.replies.is_empty(),
            error: !self.errors.is_empty(),
        })
    }

    fn recv(&mut self) -> io::Result<Option<(Ipv4Addr, Vec<u8>)>> {
        Ok(self.replies.pop_front())
    }

    fn recv_error(&mut self) -> io::Result<Option<ErrorMsg>> {
        Ok(self.errors.pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icmp::echo_request;
    use std::time::Duration;

    #[test]
    fn fake_probe_records_sends_and_replies() {
        let mut probe = FakeProbe::new(vec![(1, Ipv4Addr::new(127, 0, 0, 1), Reply::Echo)]);
        probe.set_ttl(1).unwrap();
        probe
            .send(
                &echo_request(5, b"0123456789abcdef"),
                Ipv4Addr::new(127, 0, 0, 1),
            )
            .unwrap();
        assert_eq!(probe.sent(), &[(1, Ipv4Addr::new(127, 0, 0, 1), 5)]);
        let ready = probe.poll(Duration::from_millis(0)).unwrap();
        assert!(ready.normal && !ready.error);
        let (from, buf) = probe.recv().unwrap().unwrap();
        assert_eq!(from, Ipv4Addr::new(127, 0, 0, 1));
        let echo = parse_echo(&buf).unwrap();
        assert_eq!(echo.id, 0x1234);
        assert_eq!(echo.seq, 5);
        assert!(probe.recv().unwrap().is_none());
    }

    #[test]
    fn fake_probe_queues_time_exceeded_and_stays_silent() {
        let hop = Ipv4Addr::new(10, 0, 0, 1);
        let target = Ipv4Addr::new(10, 0, 0, 9);
        let mut probe = FakeProbe::new(vec![
            (1, target, Reply::TimeExceeded(hop)),
            (2, target, Reply::Silent),
        ]);

        probe.set_ttl(1).unwrap();
        probe.send(&echo_request(7, b"x"), target).unwrap();
        let ready = probe.poll(Duration::from_millis(0)).unwrap();
        assert!(!ready.normal && ready.error);
        let err = probe.recv_error().unwrap().unwrap();
        assert_eq!(err.offender, hop);
        assert_eq!((err.ee_type, err.ee_code), (11, 0));
        assert_eq!(parse_echo(&err.payload).unwrap().seq, 7);
        assert!(probe.recv_error().unwrap().is_none());

        probe.set_ttl(2).unwrap();
        probe.send(&echo_request(8, b"x"), target).unwrap();
        let ready = probe.poll(Duration::from_millis(0)).unwrap();
        assert!(!ready.normal && !ready.error);
        assert_eq!(probe.sent().len(), 2);
    }
}
