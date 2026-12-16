# Pingnoo in Rust — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un binario Rust `pingnoo` che fa traceroute, ping periodico per ogni hop, tabella hop e grafici di latenza e jitter, con test automatici e AppImage.

**Architecture:** Un crate in `rust/` con lib e bin. La lib contiene ICMP, socket, modello, un trait `Probe` (reale e simulato), un engine a thread singolo che comunica con canali `mpsc`, la CLI e la UI eframe. L'engine è testabile con il probe simulato; la UI consuma gli eventi dell'engine.

**Tech Stack:** Rust 1.96.0, `socket2` 0.6, `libc` 0.2, `eframe` 0.38.0 (`default-features = false`, features `default_fonts`, `glow`, `wayland`, `x11`), `egui_plot` 0.39.0, `appimagetool` (tag `continuous`).

**Spec:** `docs/superpowers/specs/2026-12-13-pingnoo-rust-design.md`

## Global Constraints

- Tutto il codice Rust vive in `rust/`. Nessun file fuori da `rust/` viene modificato prima del task 11, salvo `.gitignore` nel task 1.
- Solo IPv4, solo `SOCK_DGRAM`/`IPPROTO_ICMP`, senza privilegi. Nessun `SOCK_RAW`.
- Unità: secondi nel modello; millisecondi solo nella UI e nell'output CLI.
- Nessuna dipendenza oltre a `socket2`, `libc`, `eframe`, `egui_plot`.
- Dopo ogni task: `cargo clippy --all-targets -- -D warnings` esce 0 e `cargo test` è verde.
- Ogni task finisce con un commit git (il repo viene inizializzato nel task 1).
- Scritture solo dentro `/var/home/hybrid/Documenti/Progetti/pingnoo-loopdev/pingnoo-develop`.
- API eframe 0.38: `eframe::App` richiede `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`; `egui` si importa come `eframe::egui`; `egui_plot::Line::new(name, series)`; `ctx.screen_rect()` non esiste, si usa `ctx.input(|i| i.viewport_rect())`.
- Il tempo per RTT e scadenze è `Instant` (monotono). `SystemTime` solo in `PingResult::request_time`.

## Review Focus

1. Sequenza `u16` in overflow con voci `pending` ancora vive: un eco tardivo non deve essere attribuito a un probe nuovo. Test: task 6 (`take_seq` e rimozione delle voci scadute).
2. Hop che non risponde mai (il primo hop di questa rete tace a TTL 1): deve comparire come hop vuoto senza far fallire la scoperta. Test: task 6.
3. Coda errori non letta: i time exceeded si accumulano e la scoperta si blocca. Test: task 6 (probe simulato che consegna un errore) e smoke nel task 7.
4. Intervallo non valido o host non risolvibile: messaggio di errore, nessun panic. Test: task 4 (parsing) e task 8 (`record_result`, resolve).
5. Socket non disponibile su un altro sistema: messaggio chiaro, exit non-zero nella CLI, nessun panic nella UI. Test: task 3 e task 7 (il test di integrazione si salta), task 8.

---

### Task 1: Scaffold del crate e git

**Files:**
- Create: `rust/Cargo.toml`, `rust/src/lib.rs`, `rust/src/main.rs`
- Modify: `.gitignore` (in coda)

**Interfaces:**
- Produces: crate `pingnoo` con lib (`rust/src/lib.rs`) e bin (`rust/src/main.rs`), dipendenze come da Global Constraints.

- [ ] **Step 1: Inizializzare git e importare la working tree**

```bash
git init
git add -A
git commit -m "chore: import C++ pingnoo before Rust port"
```

- [ ] **Step 2: Creare il crate**

`cargo new --lib rust`, poi creare `rust/src/main.rs` con `fn main() {}` e scrivere in `rust/Cargo.toml`:

```toml
[package]
name = "pingnoo"
version = "0.1.0"
edition = "2021"

[lib]
path = "src/lib.rs"

[[bin]]
name = "pingnoo"
path = "src/main.rs"

[dependencies]
socket2 = "0.6"
libc = "0.2"
eframe = { version = "0.38.0", default-features = false, features = ["default_fonts", "glow", "wayland", "x11"] }
egui_plot = "0.39.0"
```

- [ ] **Step 3: Verificare build e clippy**

Run: `cd rust && cargo build --release && cargo clippy --all-targets -- -D warnings`
Expected: exit 0 per entrambi.

- [ ] **Step 4: Aggiornare `.gitignore`**

Aggiungere in coda:

```
# Rust
rust/target/
*.AppImage
pingnoo-backup-*.tar.gz
```

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "chore: scaffold rust crate"
```

---

### Task 2: `icmp.rs`

**Files:**
- Create: `rust/src/icmp.rs`
- Modify: `rust/src/lib.rs` (aggiungere `pub mod icmp;`)
- Test: test unitari in `rust/src/icmp.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces:
  - `pub const ECHO_REQUEST: u8 = 8;` e `pub const ECHO_REPLY: u8 = 0;`
  - `pub fn checksum(data: &[u8]) -> u16` — somma a parole little-endian (l'ultimo byte dispari vale come parola con il byte alto a zero), piegata due volte su 16 bit, complementata. È la convenzione dell'originale.
  - `pub fn echo_request(seq: u16, payload: &[u8]) -> Vec<u8>` — 8 byte di header (tipo 8, codice 0, checksum, id 0, seq) seguiti dal payload. Il kernel riscrive id e checksum.
  - `pub struct Echo { pub id: u16, pub seq: u16 }`
  - `pub fn parse_echo(buf: &[u8]) -> Option<Echo>` — accetta solo tipo 0 o 8 e lunghezza almeno 8; `id` a offset 4..6, `seq` a offset 6..8, big-endian.

- [ ] **Step 1: Scrivere il test del checksum**

```rust
#[test]
fn checksum_matches_original_vector() {
    assert_eq!(checksum(b"This Is A Test Of The ICMP Checksum Routine"), 0x38D1);
}
```

- [ ] **Step 2: Verificare che il test fallisce**

Run: `cargo test --lib icmp`
Expected: FAIL (il modulo non esiste).

- [ ] **Step 3: Implementare `icmp.rs`**

- [ ] **Step 4: Scrivere i test di roundtrip e di rifiuto**

```rust
#[test]
fn echo_request_roundtrip() {
    let pkt = echo_request(7, b"0123456789abcdef");
    assert_eq!(pkt.len(), 24);
    assert_eq!(pkt[0], ECHO_REQUEST);
    assert_eq!(parse_echo(&pkt), Some(Echo { id: 0, seq: 7 }));
}

#[test]
fn parse_echo_rejects_invalid() {
    assert_eq!(parse_echo(&[0u8; 7]), None);
    let mut pkt = echo_request(1, b"");
    pkt[0] = 11;
    assert_eq!(parse_echo(&pkt), None);
}
```

- [ ] **Step 5: Verificare**

Run: `cargo test --lib icmp && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.

- [ ] **Step 6: Commit**

```bash
git add -A
git commit -m "feat(icmp): echo request build and parse"
```

---

### Task 3: `socket.rs` e test di integrazione su loopback

**Files:**
- Create: `rust/src/socket.rs`, `rust/tests/loopback.rs`
- Modify: `rust/src/lib.rs` (aggiungere `pub mod socket;`)

**Interfaces:**
- Produces:
  - `pub struct Ready { pub normal: bool, pub error: bool }`
  - `pub struct ErrorMsg { pub offender: Ipv4Addr, pub ee_type: u8, pub ee_code: u8, pub payload: Vec<u8> }`
  - `pub struct IcmpSocket` con:
    - `pub fn open() -> io::Result<Self>` — `socket(AF_INET, SOCK_DGRAM | SOCK_CLOEXEC, IPPROTO_ICMP)` e `setsockopt(SOL_IP, IP_RECVERR, 1)`.
    - `pub fn set_ttl(&self, ttl: u32) -> io::Result<()>` — `IP_TTL`.
    - `pub fn send(&self, buf: &[u8], to: Ipv4Addr) -> io::Result<usize>`
    - `pub fn poll(&self, timeout: Duration) -> io::Result<Ready>` — `POLLIN` su `revents` è `normal`, `POLLERR` è `error`.
    - `pub fn recv(&self) -> io::Result<(Ipv4Addr, Vec<u8>)>` — coda normale, mittente da `msg_name`, `MSG_DONTWAIT`; `ErrorKind::WouldBlock` se vuota.
    - `pub fn recv_error(&self) -> io::Result<ErrorMsg>` — `recvmsg(MSG_ERRQUEUE | MSG_DONTWAIT)`, `WouldBlock` se vuota.
  - `pub fn parse_error_cmsg(data: &[u8]) -> Option<(u8, u8, Ipv4Addr)>` — funzione pura: `ee_type` a offset 5, `ee_code` a offset 6, `sockaddr_in` dell'offender a offset 16 (family a 16..18, indirizzo a 20..24); `None` se la lunghezza è minore di 24 o la family non è `AF_INET`.

- [ ] **Step 1: Scrivere il test del parsing del cmsg**

```rust
#[test]
fn parses_time_exceeded_cmsg() {
    let cmsg = [
        0x71, 0, 0, 0, 0x02, 0x0b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0x02, 0, 0, 0, 192, 168, 8, 1, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(
        parse_error_cmsg(&cmsg),
        Some((11, 0, Ipv4Addr::new(192, 168, 8, 1)))
    );
    assert_eq!(parse_error_cmsg(&cmsg[..10]), None);
}
```

- [ ] **Step 2: Verificare che il test fallisce**

Run: `cargo test --lib socket`
Expected: FAIL.

- [ ] **Step 3: Implementare `socket.rs`**

- [ ] **Step 4: Scrivere il test di integrazione su loopback**

In `rust/tests/loopback.rs`: aprire `IcmpSocket::open()`; se fallisce, stampare `eprintln!("skip: socket ICMP non disponibile")` e tornare senza fallire. Altrimenti `set_ttl(1)`, inviare `echo_request(1, b"0123456789abcdef")` a `127.0.0.1`, fare `poll` per 2 s, e se `normal` è vero leggere con `recv` e verificare `parse_echo` con `seq == 1` e tipo 0. Il test fallisce se il socket si apre ma non arriva risposta entro 2 s.

- [ ] **Step 5: Verificare**

Run: `cargo test && cargo clippy --all-targets -- -D warnings`
Expected: tutti PASS, clippy exit 0.

- [ ] **Step 6: Commit**

```bash
git add -A
git commit -m "feat(socket): unprivileged ICMP socket with error queue"
```

---

### Task 4: `model.rs`

**Files:**
- Create: `rust/src/model.rs`
- Modify: `rust/src/lib.rs` (aggiungere `pub mod model;`)
- Test: test unitari in `rust/src/model.rs`

**Interfaces:**
- Produces:
  - `pub enum ResultCode { Ok, NoReply, TimeExceeded }` — `Clone, Copy, PartialEq, Eq, Debug`.
  - `pub struct PingResult { pub sample: u64, pub code: ResultCode, pub addr: Ipv4Addr, pub request_time: SystemTime, pub rtt: f64, pub ttl: u16 }` — deriva `Clone, PartialEq, Debug`.
  - `pub struct Sample { pub t: f64, pub rtt: Option<f64> }` — `t` in secondi dall'avvio dell'engine, monotoni.
  - `pub const MAX_SAMPLES: usize = 3600;`
  - `pub struct HopData { pub ttl: u16, pub addr: Option<Ipv4Addr>, pub samples: VecDeque<Sample>, pub replies: u64, pub timeouts: u64, pub min: f64, pub max: f64, pub avg: f64, pub last: f64, pub jitter: f64 }` con:
    - `pub fn new(ttl: u16, addr: Option<Ipv4Addr>) -> Self` — `min`, `max`, `avg`, `last`, `jitter` a `-1.0`.
    - `pub fn record(&mut self, t: f64, rtt: Option<f64>)`
    - `pub fn packet_loss(&self) -> f64`
  - `pub fn parse_interval(text: &str) -> Result<Duration, String>` — `<numero><unità>` con unità `ms`, `s`, `m`, `h`; senza unità si intende secondi; rifiuta numeri negativi, zero, unità ignote e valori fuori da 1 ms..=86 400 s (deciso nel task 10: oltre quel limite l'engine smette di inviare in silenzio o va in overflow di `Instant`).

- Semantica di `record`:
  - `Some(rtt)`: `replies += 1`; somma privata `+= rtt`; `avg = somma / replies`; `min` e `max` passano da `-1.0` al primo valore e poi fanno min/max; `last = rtt`; `jitter = |rtt - precedente|` se c'è un precedente, altrimenti `-1.0`; il precedente diventa `rtt`.
  - `None`: `timeouts += 1`; `last`, `jitter`, `min`, `max`, `avg` non cambiano.
  - Il campione entra in `samples`; se la lunghezza supera `MAX_SAMPLES` si toglie il più vecchio.
  - `packet_loss`: `-1.0` se non ci sono campioni, altrimenti `timeouts / (replies + timeouts) * 100.0`.

- [ ] **Step 1: Scrivere i test**

```rust
#[test]
fn empty_hop_has_sentinels() {
    let hop = HopData::new(1, None);
    assert_eq!(hop.packet_loss(), -1.0);
    assert_eq!(hop.min, -1.0);
}

#[test]
fn record_updates_stats() {
    let mut hop = HopData::new(1, Some(Ipv4Addr::new(127, 0, 0, 1)));
    hop.record(0.0, Some(0.010));
    hop.record(1.0, Some(0.020));
    hop.record(2.0, None);
    assert_eq!(hop.replies, 2);
    assert_eq!(hop.timeouts, 1);
    assert_eq!(hop.min, 0.010);
    assert_eq!(hop.max, 0.020);
    assert!((hop.avg - 0.015).abs() < 1e-12);
    assert_eq!(hop.last, 0.020);
    assert!((hop.jitter - 0.010).abs() < 1e-12);
    assert!((hop.packet_loss() - 100.0 / 3.0).abs() < 1e-9);
}

#[test]
fn ring_buffer_keeps_last_samples() {
    let mut hop = HopData::new(1, None);
    for i in 0..=MAX_SAMPLES {
        hop.record(i as f64, Some(0.001));
    }
    assert_eq!(hop.samples.len(), MAX_SAMPLES);
    assert_eq!(hop.samples.front().unwrap().t, 1.0);
}

#[test]
fn parses_intervals() {
    assert_eq!(parse_interval("2.5s"), Ok(Duration::from_millis(2500)));
    assert_eq!(parse_interval("500ms"), Ok(Duration::from_millis(500)));
    assert_eq!(parse_interval("1m"), Ok(Duration::from_secs(60)));
    assert_eq!(parse_interval("3"), Ok(Duration::from_secs(3)));
    for bad in ["0s", "-1s", "abc", "5x"] {
        assert!(parse_interval(bad).is_err(), "{bad}");
    }
}
```

- [ ] **Step 2: Verificare che i test falliscono**

Run: `cargo test --lib model`
Expected: FAIL.

- [ ] **Step 3: Implementare `model.rs`**

- [ ] **Step 4: Verificare**

Run: `cargo test --lib model && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(model): ping results, hop statistics, interval parsing"
```

---

### Task 5: `probe.rs`

**Files:**
- Create: `rust/src/probe.rs`
- Modify: `rust/src/lib.rs` (aggiungere `pub mod probe;`)
- Test: test unitari in `rust/src/probe.rs`

**Interfaces:**
- Consumes: `socket::{IcmpSocket, Ready, ErrorMsg}`.
- Produces:
  - `pub trait Probe`:
    - `fn set_ttl(&mut self, ttl: u32) -> io::Result<()>`
    - `fn send(&mut self, buf: &[u8], to: Ipv4Addr) -> io::Result<()>`
    - `fn poll(&mut self, timeout: Duration) -> io::Result<Ready>`
    - `fn recv(&mut self) -> io::Result<Option<(Ipv4Addr, Vec<u8>)>>`
    - `fn recv_error(&mut self) -> io::Result<Option<ErrorMsg>>`
  - `pub struct SocketProbe` con `pub fn new() -> io::Result<Self>` e `impl Probe`. `recv` e `recv_error` mappano `ErrorKind::WouldBlock` su `Ok(None)`.
  - `pub enum Reply { Echo, TimeExceeded(Ipv4Addr), Silent }`
  - `pub struct FakeProbe` con `pub fn new(rules: Vec<(u32, Ipv4Addr, Reply)>) -> Self`, `pub fn sent(&self) -> &[(u32, Ipv4Addr, u16)]` (ttl, destinazione, seq letta a offset 6..8 del buffer inviato) e `impl Probe`. `send` registra l'invio e, se una regola corrisponde a `(ttl, to)` e non è `Silent`, mette in coda la risposta: per `Echo` un messaggio di tipo 0 con la stessa seq, per `TimeExceeded(offender)` un `ErrorMsg` con `ee_type = 11`, `ee_code = 0`, `offender` e payload uguale al messaggio eco inviato. `poll` restituisce `Ready` in base alle code; `recv` e `recv_error` estraggono dalla coda giusta.

- [ ] **Step 1: Scrivere i test**

```rust
#[test]
fn fake_probe_records_sends_and_replies() {
    let mut probe = FakeProbe::new(vec![(1, Ipv4Addr::new(127, 0, 0, 1), Reply::Echo)]);
    probe.set_ttl(1).unwrap();
    probe.send(&echo_request(5, b"0123456789abcdef"), Ipv4Addr::new(127, 0, 0, 1)).unwrap();
    assert_eq!(probe.sent(), &[(1, Ipv4Addr::new(127, 0, 0, 1), 5)]);
    let ready = probe.poll(Duration::from_millis(0)).unwrap();
    assert!(ready.normal && !ready.error);
    let (from, buf) = probe.recv().unwrap().unwrap();
    assert_eq!(from, Ipv4Addr::new(127, 0, 0, 1));
    assert_eq!(parse_echo(&buf).unwrap().seq, 5);
    assert!(probe.recv().unwrap().is_none());
}
```

- [ ] **Step 2: Verificare che il test fallisce**

Run: `cargo test --lib probe`
Expected: FAIL.

- [ ] **Step 3: Implementare `probe.rs`**

- [ ] **Step 4: Verificare**

Run: `cargo test --lib probe && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(probe): probe trait with socket and scripted implementations"
```

---

### Task 6: `engine.rs`

**Files:**
- Create: `rust/src/engine.rs`
- Modify: `rust/src/lib.rs` (aggiungere `pub mod engine;`)
- Test: test unitari in `rust/src/engine.rs`

**Interfaces:**
- Consumes: `probe::{Probe, FakeProbe, Reply}`, `icmp::{echo_request, parse_echo, ECHO_REPLY}`, `model::{PingResult, ResultCode}`.
- Produces:
  - `pub enum Command { AddTarget { addr: Ipv4Addr, ttl: u16 }, Start, Stop, Discover { addr: Ipv4Addr, max_hops: u16, timeout: Duration }, Shutdown }`
  - `pub enum Event { Result(PingResult), RouteHop { ttl: u16, addr: Option<Ipv4Addr> }, DiscoveryDone, Error(String) }`
  - `pub struct Engine { tx: Sender<Command>, pub rx: Receiver<Event> }`
  - `impl Engine { pub fn spawn<P: Probe + Send + 'static>(probe: P, interval: Duration, timeout: Duration) -> Engine; pub fn send(&self, cmd: Command) -> Result<(), SendError<Command>>; }`
  - `pub fn resolve(host: &str) -> io::Result<Ipv4Addr>` — `host.parse::<Ipv4Addr>()`, altrimenti `ToSocketAddrs` e primo IPv4.
  - `fn take_seq(counter: &mut u16) -> u16` — restituisce il valore corrente e incrementa con `wrapping_add(1)`.

- Comportamento del worker (un solo thread, possiede probe e stato):
  - Esce quando riceve `Shutdown` o quando il canale dei comandi si chiude.
  - `pending: HashMap<u16, Pending { addr: Ipv4Addr, ttl: u16, sent: Instant, sample: u64 }>`; la sequenza è unica fra tutti i target.
  - Ad ogni giro: svuota i comandi; se una scoperta è attiva fa un passo di scoperta, altrimenti se `running` e `now >= next_send` invia un eco a ogni target e imposta `next_send = now + interval`; poi fa scadere le voci di `pending` più vecchie di `timeout` emettendo `Result` con `NoReply`; poi `poll` con attesa pari alla scadenza più vicina (massimo 50 ms); poi legge la coda normale (eco di tipo 0: `Ok`, mittente, RTT = `sent.elapsed()`) e la coda errori (`ee_type == 11`: `TimeExceeded`, mittente = offender, RTT = `sent.elapsed()`), togliendo la voce da `pending`. Una risposta con seq assente da `pending` viene ignorata.
  - Scoperta: stato `Discovery { addr, max_hops, timeout, ttl, probe: Option<(u16, Instant)> }`. Ad ogni passo, se non c'è un probe in volo imposta il ttl, invia un eco e fissa la scadenza. Quando arriva la risposta (Ok o TimeExceeded) o la scadenza (NoReply), emette `RouteHop { ttl, addr }` con `Some(mittente)` per Ok e TimeExceeded e `None` per NoReply; se il codice è `Ok` o `ttl == max_hops` emette `DiscoveryDone` e chiude la scoperta, altrimenti passa a `ttl + 1`. Durante la scoperta i target regolari non inviano.
  - `AddTarget` aggiunge un target; `Start` e `Stop` attivano e fermano l'invio periodico.

- [ ] **Step 1: Scrivere i test**

```rust
#[test]
fn take_seq_wraps() {
    let mut c = u16::MAX - 1;
    assert_eq!(take_seq(&mut c), u16::MAX - 1);
    assert_eq!(take_seq(&mut c), u16::MAX);
    assert_eq!(take_seq(&mut c), 0);
}

fn engine(rules: Vec<(u32, Ipv4Addr, Reply)>) -> Engine {
    Engine::spawn(FakeProbe::new(rules), Duration::from_millis(50), Duration::from_millis(50))
}

#[test]
fn discovery_stops_at_first_echo() {
    let host = Ipv4Addr::new(1, 1, 1, 1);
    let e = engine(vec![
        (1, host, Reply::TimeExceeded(Ipv4Addr::new(192, 168, 8, 1))),
        (2, host, Reply::Echo),
    ]);
    e.send(Command::Discover { addr: host, max_hops: 64, timeout: Duration::from_millis(50) }).unwrap();
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::RouteHop { ttl: 1, addr: Some(Ipv4Addr::new(192, 168, 8, 1)) });
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::RouteHop { ttl: 2, addr: Some(host) });
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::DiscoveryDone);
}

#[test]
fn silent_hops_are_empty() {
    let host = Ipv4Addr::new(1, 1, 1, 1);
    let e = engine(vec![(1, host, Reply::Silent), (2, host, Reply::Silent)]);
    e.send(Command::Discover { addr: host, max_hops: 2, timeout: Duration::from_millis(50) }).unwrap();
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::RouteHop { ttl: 1, addr: None });
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::RouteHop { ttl: 2, addr: None });
    assert_eq!(e.rx.recv_timeout(Duration::from_secs(2)).unwrap(), Event::DiscoveryDone);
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
                (5, ResultCode::Ok) => { assert_eq!(r.addr, host); assert!(r.rtt >= 0.0); saw_ok = true; }
                (6, ResultCode::NoReply) => saw_timeout = true,
                _ => {}
            }
        }
    }
    assert!(saw_ok && saw_timeout);
}
```

`Event` deriva `Clone, PartialEq, Debug`; `PingResult` deriva `Clone, PartialEq, Debug` (task 4), perché questi test usino `assert_eq!`.

- [ ] **Step 2: Verificare che i test falliscono**

Run: `cargo test --lib engine`
Expected: FAIL.

- [ ] **Step 3: Implementare `engine.rs`**

- [ ] **Step 4: Verificare**

Run: `cargo test --lib engine && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "feat(engine): ping worker and route discovery"
```

---

### Task 7: CLI e dispatch in `main.rs`

**Files:**
- Create: `rust/src/cli.rs`
- Modify: `rust/src/main.rs`, `rust/src/lib.rs` (aggiungere `pub mod cli;`)

**Interfaces:**
- Consumes: `engine::{Engine, Command, Event, resolve}`, `probe::SocketProbe`, `model::ResultCode`.
- Produces:
  - `pub enum Mode { Traceroute { host: String, max_hops: u16, timeout: Duration }, Ping { host: String, ttl: u16, count: u32, interval: Duration } }` — deriva `Clone, PartialEq, Debug`.
  - `pub fn parse_args(args: &[String]) -> Result<Mode, String>`
  - `pub fn run(args: &[String]) -> i32`
  - `main.rs`: se `std::env::args().len() > 1` chiama `cli::run` e fa `std::process::exit` con il codice restituito, altrimenti avvia la UI.

- Formato dell'output, una riga per risultato:
  - `seq=<n> ttl=<t> from=<ip> code=<Ok|NoReply|TimeExceeded> rtt_ms=<f64 con 3 decimali>`
  - Per un hop trovato in traceroute: `ttl=<t> from=<ip> code=<Ok|TimeExceeded>`; per un hop vuoto: `ttl=<t> from=- code=NoReply`
- Codici di uscita: 0 se almeno un risultato è `Ok`, 1 se nessuno lo è, 2 per errore d'uso o socket non disponibile.

- [ ] **Step 1: Scrivere i test di `parse_args`**

```rust
#[test]
fn parses_ping_and_traceroute() {
    let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        parse_args(&a(&["--ping", "1.1.1.1", "--ttl", "3", "--count", "2", "--interval-ms", "100"])),
        Ok(Mode::Ping { host: "1.1.1.1".into(), ttl: 3, count: 2, interval: Duration::from_millis(100) })
    );
    assert_eq!(
        parse_args(&a(&["--traceroute", "1.1.1.1"])),
        Ok(Mode::Traceroute { host: "1.1.1.1".into(), max_hops: 64, timeout: Duration::from_millis(1000) })
    );
    assert!(parse_args(&a(&["--ping"])).is_err());
    assert!(parse_args(&a(&["--boh", "1.1.1.1"])).is_err());
}
```

- [ ] **Step 2: Verificare che i test falliscono**

Run: `cargo test --lib cli`
Expected: FAIL.

- [ ] **Step 3: Implementare `cli.rs` e il dispatch in `main.rs`**

- [ ] **Step 4: Verificare i test e la CLI su loopback**

Run: `cargo test && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.
Run: `cargo run --release -- --ping 127.0.0.1 --ttl 1 --count 2 --interval-ms 200`
Expected: exit 0, due righe con `code=Ok`.

- [ ] **Step 5: Smoke della scoperta su rete reale**

Run: `cargo run --release -- --traceroute 1.1.1.1 --max-hops 6 --timeout-ms 800`
Expected: exit 0, almeno una riga con `code=Ok`; su questa rete `ttl=1` è atteso `from=-`.

- [ ] **Step 6: Commit**

```bash
git add -A
git commit -m "feat(cli): headless traceroute and ping modes"
```

---

### Task 8: UI eframe

**Files:**
- Create: `rust/src/ui.rs`
- Modify: `rust/src/main.rs` (chiamare `ui::run()` quando non ci sono argomenti), `rust/src/lib.rs` (aggiungere `pub mod ui;`)
- Test: test unitari in `rust/src/ui.rs`

**Interfaces:**
- Consumes: `engine::{Engine, Command, Event, resolve}`, `probe::SocketProbe`, `model::{HopData, PingResult, ResultCode, parse_interval}`, `eframe`, `egui_plot`.
- Produces:
  - `pub fn run() -> eframe::Result<()>`
  - `pub struct Options { pub host: Option<String>, pub autostart: bool, pub selected: usize, pub size: (f32, f32), pub exit_after: Option<Duration> }` e `pub fn run_with(options: Options) -> eframe::Result<()>`. `run()` equivale a `run_with(Options { host: None, autostart: false, selected: 0, size: (1280.0, 800.0), exit_after: None })`. Con `exit_after: Some(d)` l'app chiude la finestra da sola dopo `d`. Con `autostart: true` l'app esegue all'avvio la stessa sequenza del pulsante "Avvia", usando l'host precompilato e l'intervallo predefinito. Servono al binario di esempio che produce gli screenshot del README (task 12).
  - `pub(crate) fn record_result(hops: &mut [HopData], r: &PingResult, t: f64)` — trova l'hop con `ttl == r.ttl`; se non c'è non fa nulla; registra `Some(r.rtt)` per `Ok` e `TimeExceeded` (un router intermedio risponde con time exceeded e ha un RTT valido, come nell'originale `PingData.cpp:141-151`) e `None` solo per `NoReply`.

- Stato di `App`: `host: String`, `interval: String` (predefinito `"2.5s"`), `status: String`, `engine: Option<Engine>`, `start: Option<Instant>`, `hops: Vec<HopData>`, `selected: usize`, `running: bool`, `resolve_rx: Option<Receiver<io::Result<Ipv4Addr>>>`.
- Layout:
  - Pannello in alto: campo host, campo intervallo, pulsante "Avvia" (o "Ferma" se in corso), etichetta di stato.
  - Pannello laterale sinistro: `egui::Grid` con le colonne TTL, Indirizzo, Loss %, Ultimo, Min, Medio, Max, Jitter (valori in ms, `-` quando la sentinella è `-1.0`); la riga selezionata si sceglie con un click.
  - Pannello centrale: due `egui_plot::Plot` verticali, latenza e jitter dell'hop selezionato; asse x in secondi dall'avvio limitato agli ultimi 600 s; y minimo 10 ms; i timeout come punti rossi.
- Flusso:
  - "Avvia": `parse_interval` (errore → `status`, nessun invio); poi `SocketProbe::new()` (errore → `status` che spiega che servono `CAP_NET_RAW` o `net.ipv4.ping_group_range`, nessun panic); poi un nuovo `Engine::spawn(probe, interval, Duration::from_secs(1))` che sostituisce quello precedente (il worker vecchio esce quando il suo canale si chiude); poi `std::thread::spawn` con `resolve(&host)` e invio del risultato su `resolve_rx`.
  - Quando `resolve_rx` consegna un indirizzo: svuota `hops`, imposta `start = Instant::now()`, invia `Discover { addr, max_hops: 64, timeout: 1 s }`. Se consegna un errore: `status` con il messaggio, nessun invio.
  - Su `RouteHop`: `hops.push(HopData::new(ttl, addr))`.
  - Su `DiscoveryDone`: per ogni hop con `addr.is_some()` invia `AddTarget { addr, ttl }`, poi `Start`.
  - Su `Result`: `record_result(&mut hops, &r, start.elapsed().as_secs_f64())`.
  - "Ferma": invia `Stop`; i dati restano.

- [ ] **Step 1: Scrivere il test di `record_result`**

```rust
#[test]
fn record_result_routes_to_matching_hop() {
    let mut hops = vec![HopData::new(1, None), HopData::new(2, Some(Ipv4Addr::new(127, 0, 0, 1)))];
    let ok = PingResult { sample: 1, code: ResultCode::Ok, addr: Ipv4Addr::new(127, 0, 0, 1), request_time: SystemTime::now(), rtt: 0.012, ttl: 2 };
    record_result(&mut hops, &ok, 1.0);
    assert_eq!(hops[1].replies, 1);
    let lost = PingResult { code: ResultCode::NoReply, ttl: 2, ..ok.clone() };
    record_result(&mut hops, &lost, 2.0);
    assert_eq!(hops[1].timeouts, 1);
    let unknown = PingResult { ttl: 9, ..ok };
    record_result(&mut hops, &unknown, 3.0);
    assert_eq!(hops[0].samples.len(), 0);
}
```

- [ ] **Step 2: Verificare che il test fallisce**

Run: `cargo test --lib ui`
Expected: FAIL.

- [ ] **Step 3: Implementare `ui.rs` (con `Options` e `run_with`) e il dispatch in `main.rs`**

- [ ] **Step 4: Verificare test e clippy**

Run: `cargo test && cargo clippy --all-targets -- -D warnings`
Expected: PASS, clippy exit 0.

- [ ] **Step 5: Smoke della GUI**

Run: `timeout 15 cargo run --release; echo "exit=$?"`
Expected: `exit=124` (il processo è ancora vivo a 15 s) e stderr vuoto.

- [ ] **Step 6: Commit**

```bash
git add -A
git commit -m "feat(ui): egui hop table with latency and jitter plots"
```

---

### Task 9: AppImage

**Files:**
- Create: `rust/packaging/appimage.sh`, `rust/packaging/pingnoo.desktop`, `rust/packaging/pingnoo.png`

**Interfaces:**
- Consumes: il binario release `rust/target/release/pingnoo`.
- Produces: `pingnoo-x86_64.AppImage` nella root del repo, costruito da `rust/packaging/appimage.sh`.

- [ ] **Step 1: Preparare icona e desktop file**

Copiare `src/app/images/appicon/colour/appicon-256x256.png` in `rust/packaging/pingnoo.png` (se manca, generare un PNG 256x256 con python3 e zlib). Scrivere `rust/packaging/pingnoo.desktop`:

```
[Desktop Entry]
Type=Application
Name=Pingnoo
Comment=Open source traceroute analyser
Exec=pingnoo
Icon=pingnoo
Categories=Network;
Terminal=false
```

- [ ] **Step 2: Scrivere lo script**

`rust/packaging/appimage.sh`, con `set -euo pipefail`, deve:
1. Risolvere la root del repo (due livelli sopra lo script) e creare `build/appimage/`.
2. Eseguire `cargo build --release` in `rust/`.
3. Creare `build/appimage/AppDir/usr/bin` e `usr/share/applications` e `usr/share/icons/hicolor/256x256/apps`; copiarvi il binario, il desktop file e l'icona.
4. Scrivere `AppDir/AppRun` (script `#!/bin/sh` che esegue `exec "$(dirname "$0")/usr/bin/pingnoo" "$@"`), reso eseguibile.
5. Scaricare `appimagetool-x86_64.AppImage` in `build/appimage/` se assente e verificare lo sha256 `e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03`; se non corrisponde, fermarsi con errore.
6. Eseguire `ARCH=x86_64 ./appimagetool-x86_64.AppImage AppDir ../../pingnoo-x86_64.AppImage` dalla directory `build/appimage/`.

- [ ] **Step 3: Costruire l'AppImage**

Run: `bash rust/packaging/appimage.sh`
Expected: exit 0 e `pingnoo-x86_64.AppImage` presente nella root del repo.

- [ ] **Step 4: Verificare l'AppImage**

Run: `./pingnoo-x86_64.AppImage --ping 127.0.0.1 --ttl 1 --count 2 --interval-ms 200`
Expected: exit 0, due righe con `code=Ok`.
Run: `timeout 15 ./pingnoo-x86_64.AppImage; echo "exit=$?"`
Expected: `exit=124`, stderr vuoto.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "build: AppImage packaging script"
```

---

### Task 10: Caccia ai bug

**Files:**
- Modify: qualsiasi file in `rust/src/` e `rust/tests/` (solo fix mirati)

**Interfaces:**
- Consumes: il crate completo dei task 1-9.
- Produces: codice corretto, con un test per ogni bug confermato.

- [ ] **Step 1: Verifica di base**

Run: `cargo clippy --all-targets -- -D warnings && cargo test && cargo build --release`
Expected: exit 0 per tutti e tre; riportare l'output.

- [ ] **Step 2: Revisione indipendente**

Far revisionare il codice Rust da un subagent esterno, con attenzione a: race tra thread e canali, eventi persi, panic su input inattesi, aritmetica `u16` e overflow, svuotamento della coda errori, chiusura del socket, tempo che va indietro, valori NaN o infiniti nei grafici, gestione degli errori di `send`.

- [ ] **Step 3: Riprodurre e correggere**

Per ogni bug confermato: scrivere prima un test che lo riproduce, poi correggere. Nessun fix senza test.

- [ ] **Step 4: Verifica finale**

Run: `cargo clippy --all-targets -- -D warnings && cargo test && cargo build --release`
Expected: exit 0 per tutti e tre.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "fix: bugs found in review"
```

---

### Task 11: Rimozione del C++ e documentazione

**Files:**
- Remove: i percorsi elencati nella sezione "Rimozione del C++" del design doc
- Modify: `DEVELOPING.md`

**Interfaces:**
- Consumes: il crate Rust completo e verificato.
- Produces: un repo che contiene solo il porting Rust, la documentazione aggiornata e il backup.

- [ ] **Step 1: Backup**

```bash
tar -czf ../pingnoo-backup-$(date +%F).tar.gz --exclude=./rust/target --exclude=./.git -C .. pingnoo-develop
```

Expected: exit 0; riportare la dimensione del file.

- [ ] **Step 2: Rimuovere i percorsi C++**

Rimuovere: `src/`, `tests/`, `translations/`, `cmake/`, `docker/`, `dpkg/`, `installer/`, `pkg/`, `rpm/`, `travis/`, `tools/`, `pingnoo_support_python/`, `docs/Doxyfile`, `docs/autobuild/`, `docs/build/`, `docs/sphinx/`, `CMakeLists.txt`, `.travis.yml`, `.clang-tidy`, `.gitmodules`, `createhooks.py`, `deploy.py`, `pingnoo.dic`, `valgrind.sh`. Conservare `artwork/`, `docs/superpowers/`, `LICENSE`, `COPYING.md`, `SECURITY.md`, `contributing.md`, `ROADMAP.md`, `.gitignore` e `rust/`.

- [ ] **Step 3: Riscrivere DEVELOPING.md**

`DEVELOPING.md` descrive il progetto Rust: build (`cd rust && cargo build --release`), test (`cargo test`), AppImage (`bash rust/packaging/appimage.sh`), requisiti (ping socket non privilegiato: `net.ipv4.ping_group_range` deve coprire l'utente; il fallback `SOCK_RAW` non è implementato in questa fase), limiti della fase 1 (niente IPv6, plugin, mappa, i18n, persistenza). `README.md` non si tocca qui: lo scrive il task 12.

- [ ] **Step 4: Verifica finale**

Run: `cd rust && cargo build --release && cargo test && cargo clippy --all-targets -- -D warnings`
Expected: exit 0 per tutti e tre.
Run: `bash rust/packaging/appimage.sh && ./pingnoo-x86_64.AppImage --ping 127.0.0.1 --ttl 1 --count 2 --interval-ms 200`
Expected: exit 0, due righe con `code=Ok`.

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "chore: remove C++ sources, document the Rust port"
```

---

### Task 12: README con screenshot

**Files:**
- Create: `rust/examples/screenshot.rs`, `docs/screenshots/` (immagini PNG), `docs/logo.svg`
- Modify: `README.md`, `contributing.md`

**Interfaces:**
- Consumes: `ui::{Options, run_with}` (task 8), il binario release (task 1-10), `rust/packaging/appimage.sh` (task 9).
- Produces: `README.md` riscritto in inglese, con uno screenshot per argomento e le parti tecniche in menu a tendina.

- [ ] **Step 1: Scrivere l'esempio per gli screenshot**

`rust/examples/screenshot.rs` avvia la stessa finestra della UI. Può farlo in due modi: (a) chiamando `pingnoo::ui::run_with(Options { host: Some(host), autostart: true, selected, size, exit_after: Some(wait) })`; oppure (b) avvolgendo `pingnoo::ui::App` in un proprio `eframe::App` che delega `ui()` all'`App` interno. Il modo (b) serve per la cattura descritta nello step 2. Host, hop selezionato, secondi di attesa, dimensione della finestra e percorso di uscita arrivano dagli argomenti dell'esempio. L'esempio esce da solo dopo l'attesa.

- [ ] **Step 2: Catturare gli screenshot**

La cattura non passa da strumenti X11: su questa macchina (GNOME Wayland) `import -window root` fallisce e `ffmpeg -f x11grab` sul root di XWayland restituisce un'immagine nera anche con la finestra aperta. L'esempio cattura invece la propria finestra: quando è passata l'attesa invia `egui::ViewportCommand::Screenshot`, riceve `egui::Event::Screenshot` con l'immagine e scrive i pixel RGBA grezzi e le dimensioni in un file; un comando ImageMagick li converte in PNG (`convert -size WxH -depth 8 rgba:<file> <out.png>`). Se l'API di screenshot di egui non fosse disponibile nella versione installata, fermarsi e riportare BLOCKED invece di ripiegare su X11. Per ogni soggetto:
1. finestra principale con la tabella hop di una scoperta reale verso `1.1.1.1`;
2. grafico di latenza di un hop intermedio che risponde;
3. grafico di latenza e jitter dell'hop finale (il target);
4. output reale della CLI `--traceroute` e `--ping`, reso come immagine con `convert` a partire dal testo.
Salvare in `docs/screenshots/` con nomi stabili, dimensioni non superiori a 1280x800.

- [ ] **Step 3: Verificare gli screenshot**

Ogni PNG deve aprirsi, avere le dimensioni attese e mostrare l'app con i dati, non una finestra vuota: controllare con `identify` e guardare le immagini.

- [ ] **Step 4: Riscrivere README.md**

In inglese. Struttura:
0. In apertura il logo, centrato: `<p align="center"><img src="docs/logo.svg" width="720" alt="rust-pingnoo-renew"></p>`. `docs/logo.svg` è un SVG 1200x360 con sfondo a gradiente colorato, una fila di punti collegati (gli hop di un percorso) e la scritta `rust-pingnoo-renew` grande e centrata; deve essere leggibile sul tema chiaro e su quello scuro di GitHub e non deve referenziare risorse esterne né script.
1. Subito dopo la dichiarazione di fork: "This is a fork of the late [pingnoo](https://github.com/nedrysoft/pingnoo) project by Nedrysoft. The upstream repository is no longer maintained; I picked it up again and am reworking it my own way, starting from a full rewrite in Rust." Segue una frase sul perché: l'originale è C++/Qt e richiede Qt per compilare, questa riscrittura è un binario singolo con GUI nativa.
2. Una sezione per argomento, ognuna con il proprio screenshot: panoramica della finestra, tabella degli hop, grafico di latenza, grafico di jitter, riga di comando, AppImage.
3. Le parti tecniche (build, test, packaging, come funziona il ping socket, limiti della fase 1) in menu a tendina HTML `<details><summary>…</summary>…</details>`.
4. Requisiti e licenza (GPL-3.0 come l'originale).
5. In fondo al README una sezione "Credits" che dice esplicitamente che questa è una versione non ufficiale di [pingnoo](https://github.com/nedrysoft/pingnoo), non affiliata né approvata dal progetto originale, e ringrazia gli autori originali per il lavoro da cui questo porting è partito.

- [ ] **Step 5: Verificare il README**

Ogni immagine referenziata deve esistere, i link devono essere validi e i menu a tendina devono aprirsi nel rendering di GitHub (HTML valido, nessun tag non supportato). `docs/logo.svg` deve essere XML valido (verifica con `python3 -c "import xml.dom.minidom,sys; xml.dom.minidom.parse('docs/logo.svg')"`) e, se ImageMagick ha un delegato SVG, va rasterizzato in un PNG temporaneo fuori dal repo per controllare che la scritta sia centrata e leggibile.

- [ ] **Step 6: Riscrivere contributing.md**

`contributing.md` (circa 820 righe di regole C++/Qt) va riscritto per il progetto Rust, in modo breve: come compilare (`cd rust && cargo build --release`), come lanciare i test (`cargo test`), come costruire l'AppImage (`bash rust/packaging/appimage.sh`), come inviare una modifica (branch, commit, verifica con `cargo clippy --all-targets -- -D warnings` e `cargo test`), e dove discutere i problemi. Niente regole specifiche di C++ o Qt.

- [ ] **Step 7: Commit**

```bash
git add -A
git commit -m "docs: README with screenshots, Rust contributing guide"
```

---

### Task 13: Rinomina del programma in `pingnoo-renew`

Va eseguito prima del Task 12, che scrive il README con i nomi finali.

**Files:**
- Modify: `rust/Cargo.toml`, `rust/src/main.rs`, `rust/src/cli.rs`, `rust/src/ui.rs`, `rust/tests/loopback.rs`, `rust/packaging/appimage.sh`, `DEVELOPING.md`, `docs/superpowers/specs/2026-12-13-pingnoo-rust-design.md`
- Rename: `rust/packaging/pingnoo.desktop` → `rust/packaging/pingnoo-renew.desktop`, `rust/packaging/pingnoo.png` → `rust/packaging/pingnoo-renew.png`

**Interfaces:**
- Consumes: il crate completo (task 1-11).
- Produces: pacchetto e binario `pingnoo-renew` (lib `pingnoo_renew`), finestra con titolo `pingnoo-renew` e nome visibile nella barra in alto, AppImage `pingnoo-renew-x86_64.AppImage`.

- [ ] **Step 1: Rinominare pacchetto e binario**

In `rust/Cargo.toml`: `name = "pingnoo-renew"` e `[[bin]] name = "pingnoo-renew"`. La lib si chiama di conseguenza `pingnoo_renew`. Aggiornare `rust/src/main.rs` e `rust/tests/loopback.rs` perché usino `pingnoo_renew::`.

- [ ] **Step 2: Titolo della finestra e nome visibile**

In `rust/src/ui.rs` il titolo della finestra diventa `pingnoo-renew`; nella barra in alto, a sinistra del campo host, una scritta in grassetto `pingnoo-renew`.

- [ ] **Step 3: Testo d'uso della CLI**

In `rust/src/cli.rs` la stringa d'uso dice `pingnoo-renew`.

- [ ] **Step 4: Packaging**

Rinominare i due file in `rust/packaging/`; nel desktop file `Name=pingnoo-renew`, `Exec=pingnoo-renew`, `Icon=pingnoo-renew`; in `appimage.sh` il binario è `rust/target/release/pingnoo-renew`, l'output è `pingnoo-renew-x86_64.AppImage`, il desktop file e l'icona hanno il nuovo nome. Rimuovere il vecchio `pingnoo-x86_64.AppImage` dalla root del repo.

- [ ] **Step 5: Documentazione**

`DEVELOPING.md`: percorso del binario, nome dell'AppImage, esempi di avvio. Nel design doc: le frasi che chiamano il binario `pingnoo` e l'AppImage `pingnoo-x86_64.AppImage`, e la riga che dice che il messaggio d'errore nomina `CAP_NET_RAW`.

- [ ] **Step 6: Verifica**

`cd rust && cargo build --release && cargo test && cargo clippy --all-targets -- -D warnings` (exit 0); `bash rust/packaging/appimage.sh` (exit 0); `./pingnoo-renew-x86_64.AppImage --ping 127.0.0.1 --ttl 1 --count 2 --interval-ms 200` (exit 0, due righe `code=Ok`); `timeout 15 ./pingnoo-renew-x86_64.AppImage; echo "exit=$?"` (`exit=124`, stderr vuoto); `git grep -n 'pingnoo' -- rust DEVELOPING.md` non deve mostrare riferimenti al vecchio nome se non dove si parla del progetto originale.

- [ ] **Step 7: Commit**

```bash
git add -A
git commit -m "refactor: rename the program to pingnoo-renew"
```
