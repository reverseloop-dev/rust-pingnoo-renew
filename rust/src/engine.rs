//! The ping worker thread: periodic probes, reply correlation and route discovery.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::icmp::{echo_request, parse_echo};
use crate::model::{PingResult, ResultCode};
use crate::probe::Probe;
use crate::socket::ErrorMsg;

const PAYLOAD: &[u8] = b"0123456789abcdef";

/// Longest wait between two passes of the worker loop.
const MAX_WAIT: Duration = Duration::from_millis(50);

/// What the UI/CLI asks the worker to do.
#[derive(Clone, Debug)]
pub enum Command {
    AddTarget { addr: Ipv4Addr, ttl: u16 },
    Start,
    Stop,
    Discover {
        addr: Ipv4Addr,
        max_hops: u16,
        timeout: Duration,
    },
    Shutdown,
}

/// What the worker reports back.
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Result(PingResult),
    RouteHop { ttl: u16, addr: Option<Ipv4Addr> },
    DiscoveryDone,
    Error(String),
}

/// Handle to a running worker thread.
pub struct Engine {
    tx: Sender<Command>,
    pub rx: Receiver<Event>,
}

impl Engine {
    pub fn spawn<P: Probe + Send + 'static>(
        probe: P,
        interval: Duration,
        timeout: Duration,
    ) -> Engine {
        let (tx, cmd_rx) = channel();
        let (ev_tx, rx) = channel();
        let worker = Worker {
            probe,
            started: Instant::now(),
            interval: interval.max(Duration::from_millis(1)),
            timeout,
            cmd_rx,
            ev_tx,
            targets: Vec::new(),
            running: false,
            next_send: None,
            pending: HashMap::new(),
            discovery: None,
            seq: 0,
            sample: 0,
        };
        thread::spawn(move || worker.run());
        Engine { tx, rx }
    }

    pub fn send(&self, cmd: Command) -> Result<(), std::sync::mpsc::SendError<Command>> {
        self.tx.send(cmd)
    }
}

/// Returns the counter's value and advances it, wrapping at `u16::MAX`.
fn take_seq(counter: &mut u16) -> u16 {
    let seq = *counter;
    *counter = counter.wrapping_add(1);
    seq
}

/// Parses an IPv4 literal, otherwise the first IPv4 address the host resolves to.
pub fn resolve(host: &str) -> io::Result<Ipv4Addr> {
    if let Ok(addr) = host.parse::<Ipv4Addr>() {
        return Ok(addr);
    }
    (host, 0)
        .to_socket_addrs()?
        .find_map(|a| match a {
            SocketAddr::V4(v4) => Some(*v4.ip()),
            SocketAddr::V6(_) => None,
        })
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, format!("no IPv4 address: {host}"))
        })
}

/// One probe waiting for its reply (or its timeout).
struct Pending {
    addr: Ipv4Addr,
    ttl: u16,
    sent: Instant,
    sample: u64,
}

/// State of one route discovery. `probe` is `(seq, deadline)` while a probe is in flight.
struct Discovery {
    addr: Ipv4Addr,
    max_hops: u16,
    timeout: Duration,
    ttl: u16,
    /// `(seq, deadline)` while a probe is in flight; the deadline is `None` if it overflows `Instant`.
    probe: Option<(u16, Option<Instant>)>,
}

struct Worker<P> {
    probe: P,
    started: Instant,
    interval: Duration,
    timeout: Duration,
    cmd_rx: Receiver<Command>,
    ev_tx: Sender<Event>,
    targets: Vec<(Ipv4Addr, u16)>,
    running: bool,
    /// `None` until `Start`, and also after an interval too long for `Instant` (never again).
    next_send: Option<Instant>,
    pending: HashMap<u16, Pending>,
    discovery: Option<Discovery>,
    seq: u16,
    sample: u64,
}

impl<P: Probe> Worker<P> {
    fn run(mut self) {
        loop {
            loop {
                match self.cmd_rx.try_recv() {
                    Ok(Command::Shutdown) => return,
                    Ok(cmd) => self.apply(cmd),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }

            let now = Instant::now();
            if self.discovery.is_some() {
                self.discovery_step(now);
            } else if self.running && self.next_send.is_some_and(|t| now >= t) {
                self.send_round();
                self.next_send = now.checked_add(self.interval);
            }
            self.expire(Instant::now());

            // The fake probe ignores this timeout, so every deadline lives in `Instant`s we keep.
            let wait = self.wait(Instant::now());
            if let Err(e) = self.probe.poll(wait) {
                self.emit(Event::Error(format!("poll: {e}")));
            }
            self.drain();
        }
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::AddTarget { addr, ttl } => self.targets.push((addr, ttl)),
            Command::Start => {
                self.running = true;
                self.next_send = Some(Instant::now());
            }
            Command::Stop => {
                self.running = false;
                // A discovery in flight would otherwise keep emitting hops after "Ferma".
                self.discovery = None;
            }
            Command::Discover {
                addr,
                max_hops,
                timeout,
            } => {
                self.discovery = Some(Discovery {
                    addr,
                    max_hops,
                    timeout,
                    ttl: 1,
                    probe: None,
                });
            }
            // Handled by the caller, which returns instead of applying it.
            Command::Shutdown => {}
        }
    }

    /// Probes every target once, each with its own TTL.
    fn send_round(&mut self) {
        for i in 0..self.targets.len() {
            let (addr, ttl) = self.targets[i];
            let seq = take_seq(&mut self.seq);
            let sent = Instant::now();
            if let Err(e) = self.probe_out(addr, ttl, seq) {
                self.emit(Event::Error(format!("send to {addr}: {e}")));
                continue;
            }
            self.sample += 1;
            self.pending.insert(
                seq,
                Pending {
                    addr,
                    ttl,
                    sent,
                    sample: self.sample,
                },
            );
        }
    }

    /// Sets the TTL of the next datagram, then sends one echo request.
    fn probe_out(&mut self, addr: Ipv4Addr, ttl: u16, seq: u16) -> io::Result<()> {
        self.probe.set_ttl(u32::from(ttl))?;
        self.probe.send(&echo_request(seq, PAYLOAD), addr)
    }

    fn expire(&mut self, now: Instant) {
        let timeout = self.timeout;
        let mut due = Vec::new();
        self.pending.retain(|_, p| {
            let expired = p.sent.checked_add(timeout).is_some_and(|t| now >= t);
            if expired {
                due.push((p.addr, p.ttl, p.sample));
            }
            !expired
        });
        for (addr, ttl, sample) in due {
            self.emit(Event::Result(PingResult {
                sample,
                code: ResultCode::NoReply,
                addr,
                request_time: SystemTime::now(),
                rtt: -1.0,
                ttl,
                t: self.started.elapsed().as_secs_f64(),
            }));
        }
    }

    /// How long the next `poll` may block: the nearest deadline, never more than `MAX_WAIT`.
    fn wait(&self, now: Instant) -> Duration {
        let mut wait = MAX_WAIT;
        if let Some(d) = &self.discovery {
            if let Some((_, Some(deadline))) = d.probe {
                wait = wait.min(deadline.saturating_duration_since(now));
            }
        } else if self.running {
            if let Some(next) = self.next_send {
                wait = wait.min(next.saturating_duration_since(now));
            }
        }
        for p in self.pending.values() {
            if let Some(deadline) = p.sent.checked_add(self.timeout) {
                wait = wait.min(deadline.saturating_duration_since(now));
            }
        }
        wait
    }

    fn drain(&mut self) {
        while let Ok(Some((from, buf))) = self.probe.recv() {
            self.on_echo(from, &buf);
        }
        while let Ok(Some(err)) = self.probe.recv_error() {
            self.on_error(err);
        }
    }

    fn on_echo(&mut self, from: Ipv4Addr, buf: &[u8]) {
        let Some(echo) = parse_echo(buf) else {
            return;
        };
        if self.discovery_probe_seq() == Some(echo.seq) {
            self.discovery_advance(ResultCode::Ok, Some(from));
            return;
        }
        if let Some(p) = self.pending.remove(&echo.seq) {
            // `rtt` is in seconds, like `model::Sample::rtt`.
            self.emit(Event::Result(PingResult {
                sample: p.sample,
                code: ResultCode::Ok,
                addr: from,
                request_time: SystemTime::now(),
                rtt: p.sent.elapsed().as_secs_f64(),
                ttl: p.ttl,
                t: self.started.elapsed().as_secs_f64(),
            }));
        }
    }

    fn on_error(&mut self, err: ErrorMsg) {
        if err.ee_type != 11 {
            return;
        }
        let Some(echo) = parse_echo(&err.payload) else {
            return;
        };
        if self.discovery_probe_seq() == Some(echo.seq) {
            self.discovery_advance(ResultCode::TimeExceeded, Some(err.offender));
            return;
        }
        if let Some(p) = self.pending.remove(&echo.seq) {
            self.emit(Event::Result(PingResult {
                sample: p.sample,
                code: ResultCode::TimeExceeded,
                addr: err.offender,
                request_time: SystemTime::now(),
                rtt: p.sent.elapsed().as_secs_f64(),
                ttl: p.ttl,
                t: self.started.elapsed().as_secs_f64(),
            }));
        }
    }

    fn discovery_probe_seq(&self) -> Option<u16> {
        self.discovery.as_ref()?.probe.map(|(seq, _)| seq)
    }

    fn discovery_step(&mut self, now: Instant) {
        let Some(mut d) = self.discovery.take() else {
            return;
        };
        match d.probe {
            Some((_, Some(deadline))) if now >= deadline => {
                self.discovery = Some(d);
                self.discovery_advance(ResultCode::NoReply, None);
            }
            Some(_) => self.discovery = Some(d),
            None => {
                let seq = take_seq(&mut self.seq);
                match self.probe_out(d.addr, d.ttl, seq) {
                    Ok(()) => {
                        d.probe = Some((seq, now.checked_add(d.timeout)));
                        self.discovery = Some(d);
                    }
                    Err(e) => {
                        self.emit(Event::Error(format!("discover {}: {e}", d.addr)));
                        self.emit(Event::DiscoveryDone);
                    }
                }
            }
        }
    }

    /// Reports one hop and either advances the TTL or ends the discovery.
    fn discovery_advance(&mut self, code: ResultCode, addr: Option<Ipv4Addr>) {
        let Some(mut d) = self.discovery.take() else {
            return;
        };
        let ttl = d.ttl;
        let done = code == ResultCode::Ok || ttl >= d.max_hops;
        if !done {
            d.ttl = ttl + 1;
            d.probe = None;
            self.discovery = Some(d);
        }
        self.emit(Event::RouteHop { ttl, addr });
        if done {
            self.emit(Event::DiscoveryDone);
        }
    }

    fn emit(&self, event: Event) {
        let _ = self.ev_tx.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{FakeProbe, Reply};
    use std::net::Ipv4Addr;
    use std::time::{Duration, Instant};

    #[test]
    fn take_seq_wraps() {
        let mut c = u16::MAX - 1;
        assert_eq!(take_seq(&mut c), u16::MAX - 1);
        assert_eq!(take_seq(&mut c), u16::MAX);
        assert_eq!(take_seq(&mut c), 0);
    }

    fn engine(rules: Vec<(u32, Ipv4Addr, Reply)>) -> Engine {
        Engine::spawn(
            FakeProbe::new(rules),
            Duration::from_millis(50),
            Duration::from_millis(50),
        )
    }

    #[test]
    fn discovery_stops_at_first_echo() {
        let host = Ipv4Addr::new(1, 1, 1, 1);
        let e = engine(vec![
            (1, host, Reply::TimeExceeded(Ipv4Addr::new(192, 168, 8, 1))),
            (2, host, Reply::Echo),
        ]);
        e.send(Command::Discover {
            addr: host,
            max_hops: 64,
            timeout: Duration::from_millis(50),
        })
        .unwrap();
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::RouteHop {
                ttl: 1,
                addr: Some(Ipv4Addr::new(192, 168, 8, 1))
            }
        );
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::RouteHop {
                ttl: 2,
                addr: Some(host)
            }
        );
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::DiscoveryDone
        );
    }

    #[test]
    fn silent_hops_are_empty() {
        let host = Ipv4Addr::new(1, 1, 1, 1);
        let e = engine(vec![(1, host, Reply::Silent), (2, host, Reply::Silent)]);
        e.send(Command::Discover {
            addr: host,
            max_hops: 2,
            timeout: Duration::from_millis(50),
        })
        .unwrap();
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::RouteHop { ttl: 1, addr: None }
        );
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::RouteHop { ttl: 2, addr: None }
        );
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::DiscoveryDone
        );
    }

    #[test]
    fn stop_cancels_a_running_discovery() {
        let host = Ipv4Addr::new(1, 1, 1, 1);
        let hop = Ipv4Addr::new(192, 168, 8, 1);
        // Only the first hop answers: the discovery stays alive but cannot queue
        // several hops before `Stop` reaches the worker.
        let e = engine(vec![(1, host, Reply::TimeExceeded(hop))]);
        e.send(Command::Discover {
            addr: host,
            max_hops: 64,
            timeout: Duration::from_millis(100),
        })
        .unwrap();
        assert_eq!(
            e.rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Event::RouteHop {
                ttl: 1,
                addr: Some(hop)
            }
        );
        e.send(Command::Stop).unwrap();
        let deadline = Instant::now() + Duration::from_millis(300);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match e.rx.recv_timeout(left) {
                Ok(Event::RouteHop { ttl, .. }) => panic!("hop {ttl} arrived after Stop"),
                Ok(_) => {}
                Err(_) => break,
            }
        }
    }

    #[test]
    fn results_carry_emit_time() {
        let host = Ipv4Addr::new(127, 0, 0, 1);
        let e = Engine::spawn(
            FakeProbe::new(vec![(5, host, Reply::Echo)]),
            Duration::from_millis(100),
            Duration::from_millis(50),
        );
        e.send(Command::AddTarget { addr: host, ttl: 5 }).unwrap();
        e.send(Command::Start).unwrap();
        let mut ts = Vec::new();
        while ts.len() < 2 {
            if let Ok(Event::Result(r)) = e.rx.recv_timeout(Duration::from_secs(2)) {
                ts.push(r.t);
            }
        }
        assert!(ts[1] > ts[0], "{ts:?}");
        let gap = ts[1] - ts[0];
        assert!((0.05..0.25).contains(&gap), "gap {gap}");
    }

    #[test]
    fn periodic_ping_reports_ok_and_timeout() {
        let host = Ipv4Addr::new(127, 0, 0, 1);
        let e = engine(vec![(5, host, Reply::Echo), (6, host, Reply::Silent)]);
        e.send(Command::AddTarget { addr: host, ttl: 5 }).unwrap();
        e.send(Command::AddTarget { addr: host, ttl: 6 }).unwrap();
        e.send(Command::Start).unwrap();
        let mut saw_ok = false;
        let mut saw_timeout = false;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && !(saw_ok && saw_timeout) {
            if let Ok(Event::Result(r)) = e.rx.recv_timeout(Duration::from_millis(200)) {
                match (r.ttl, r.code) {
                    (5, ResultCode::Ok) => {
                        assert_eq!(r.addr, host);
                        assert!(r.rtt >= 0.0);
                        saw_ok = true;
                    }
                    (6, ResultCode::NoReply) => saw_timeout = true,
                    _ => {}
                }
            }
        }
        assert!(saw_ok && saw_timeout);
    }
}
