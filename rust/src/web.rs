//! Minimal LAN web dashboard: serves the current snapshot as HTML and JSON.

use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Serialize, Clone, Debug)]
pub struct Snapshot {
    pub host: String,
    pub running: bool,
    pub interval: String,
    pub status: String,
    pub theme: &'static str,
    pub hops: Vec<HopRow>,
    pub loss_pct: f64,
    pub rtt_avg_ms: f64,
    pub jitter_ms: f64,
    pub samples: Vec<SampleRow>,
    pub selected: String,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            host: String::new(),
            running: false,
            interval: String::new(),
            status: String::new(),
            theme: "dark",
            hops: Vec::new(),
            loss_pct: -1.0,
            rtt_avg_ms: -1.0,
            jitter_ms: -1.0,
            samples: Vec::new(),
            selected: String::new(),
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct SampleRow {
    pub t: f64,
    pub rtt_ms: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct HopRow {
    pub ttl: u16,
    pub addr: String,
    pub hostname: String,
    pub loss_pct: f64,
    pub last_ms: f64,
    pub min_ms: f64,
    pub avg_ms: f64,
    pub max_ms: f64,
    pub jitter_ms: f64,
}

pub struct WebServer {
    addr: SocketAddr,
    snap: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl WebServer {
    pub fn start(port: u16) -> std::io::Result<WebServer> {
        let listener = if port == 0 {
            TcpListener::bind(("0.0.0.0", 0))?
        } else {
            match TcpListener::bind(("0.0.0.0", port)) {
                Ok(l) => l,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                    TcpListener::bind(("0.0.0.0", 0))?
                }
                Err(e) => return Err(e),
            }
        };
        let addr = listener.local_addr()?;
        let snap = Arc::new(Mutex::new(Snapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_snap = Arc::clone(&snap);
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if thread_stop.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(stream) = stream {
                    // Bound silent clients so stop() can join the accept loop promptly.
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let _ = handle_conn(stream, &thread_snap);
                }
            }
        });
        Ok(WebServer {
            addr,
            snap,
            stop,
            handle: Some(handle),
        })
    }

    pub fn update(&self, snap: Snapshot) {
        *self.snap.lock().unwrap_or_else(|e| e.into_inner()) = snap;
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake the blocking accept so the thread exits and drops the listener.
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }

    pub fn lan_ip() -> Option<Ipv4Addr> {
        unsafe {
            let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
            if libc::getifaddrs(&mut ifap) != 0 {
                return None;
            }
            let mut result = None;
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                if !ifa.ifa_addr.is_null() && (*ifa.ifa_addr).sa_family == libc::AF_INET as u16 {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    if !ip.is_loopback() {
                        result = Some(ip);
                        break;
                    }
                }
                cur = ifa.ifa_next;
            }
            libc::freeifaddrs(ifap);
            result
        }
    }
}

fn handle_conn(stream: TcpStream, snap: &Arc<Mutex<Snapshot>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(_) => {}
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            return Ok(());
        }
        Err(e) => return Err(e),
    }
    let path = line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let mut out = stream;
    let (status, ctype, body) = match path.as_str() {
        "/" => ("200 OK", "text/html; charset=utf-8", PAGE.to_string()),
        "/data.json" => {
            let json = serde_json::to_string(&*snap.lock().unwrap_or_else(|e| e.into_inner()))
                .unwrap_or_else(|_| "{}".to_string());
            ("200 OK", "application/json", json)
        }
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            "404 Not Found".to_string(),
        ),
    };
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    out.flush()
}

const PAGE: &str = r##"<!DOCTYPE html>
<html lang="it">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>pingnoo-renew</title>
<style>
:root { color-scheme: dark; }
body { margin: 0; padding: 16px; background: #10131a; color: #e6e9ef; font: 14px/1.4 system-ui, sans-serif; }
header { display: flex; gap: 16px; flex-wrap: wrap; align-items: baseline; margin-bottom: 16px; }
header h1 { margin: 0; font-size: 18px; }
.meta { color: #9aa4b2; }
.gauges { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px; margin-bottom: 16px; }
.gauge { display: flex; flex-direction: column; align-items: center; gap: 4px; }
.gauge svg { width: 100%; max-width: 150px; height: auto; }
.gauge text { fill: #e6e9ef; font: 600 16px system-ui, sans-serif; text-anchor: middle; }
.gauge .label { color: #9aa4b2; }
.detail { margin-bottom: 16px; }
.detail h2 { margin: 0 0 4px; font-size: 14px; font-weight: 600; color: #9aa4b2; }
.detail svg { width: 100%; height: auto; display: block; background: #151a23; border-radius: 6px; }
.detail text { fill: #9aa4b2; font: 10px system-ui, sans-serif; }
.zoom { display: flex; gap: 6px; margin-top: 6px; }
.zoom button { background: #151a23; color: #9aa4b2; border: 1px solid #2b3442; border-radius: 4px; padding: 3px 10px; font: inherit; cursor: pointer; }
.zoom button.active { background: #4fc3f7; color: #10131a; border-color: #4fc3f7; }
table { width: 100%; border-collapse: collapse; margin-bottom: 16px; }
th, td { padding: 4px 8px; text-align: left; border-bottom: 1px solid #1e2430; font-variant-numeric: tabular-nums; }
th { color: #9aa4b2; font-weight: 600; }
.strip { display: flex; flex-wrap: wrap; gap: 2px; }
.cell { width: 22px; height: 22px; border-radius: 3px; font-size: 10px; line-height: 22px; text-align: center; }
</style>
</head>
<body>
<header>
  <h1>pingnoo-renew</h1>
  <span class="meta" id="host"></span>
  <span class="meta" id="status"></span>
  <span class="meta" id="interval"></span>
</header>
<div class="gauges">
  <div class="gauge"><svg id="gauge_loss" viewBox="0 0 120 120"></svg><span class="label">Perdita %</span></div>
  <div class="gauge"><svg id="gauge_rtt" viewBox="0 0 120 120"></svg><span class="label">RTT medio ms</span></div>
  <div class="gauge"><svg id="gauge_jit" viewBox="0 0 120 120"></svg><span class="label">Jitter ms</span></div>
</div>
<div class="detail">
  <h2 id="detail-title">Dettaglio</h2>
  <svg id="detail" viewBox="0 0 600 200">
    <g id="detail-axes"></g>
    <g id="detail-draw"></g>
  </svg>
  <div class="zoom" id="detail-zoom" data-default="200">
    <button data-ms="400">400 ms</button>
    <button data-ms="200" class="active">200 ms</button>
    <button data-ms="100">100 ms</button>
  </div>
  <div class="zoom" id="detail-mode" data-default="wavy">
    <button data-mode="wavy" class="active">Ondulata</button>
    <button data-mode="corners">Spigoli</button>
  </div>
</div>
<table>
  <thead><tr><th>TTL</th><th>Host</th><th>Indirizzo</th><th>Perdita</th><th>Ultimo</th><th>Min</th><th>Medio</th><th>Max</th><th>Jitter</th></tr></thead>
  <tbody id="hops"></tbody>
</table>
<div class="strip" id="strip"></div>
<script>
const $ = id => document.getElementById(id);
const NS = 'http://www.w3.org/2000/svg';
const num = v => (v < 0 ? '-' : v.toFixed(2));
const GAUGES = [
  { id: 'loss', key: 'loss_pct', max: 10, unit: ' %', bands: [[0, 1, '#3ba55d'], [1, 5, '#b58900'], [5, 10, '#c62828']] },
  { id: 'rtt', key: 'rtt_avg_ms', max: 200, unit: ' ms', bands: [[0, 30, '#3ba55d'], [30, 100, '#b58900'], [100, 200, '#c62828']] },
  { id: 'jit', key: 'jitter_ms', max: 60, unit: ' ms', bands: [[0, 10, '#3ba55d'], [10, 30, '#b58900'], [30, 60, '#c62828']] },
];
const CX = 60, CY = 60, R = 46, SWEEP = 270, START = 135;
function pt(f, r) {
  const a = (START + f * SWEEP) * Math.PI / 180;
  return [CX + r * Math.cos(a), CY + r * Math.sin(a)];
}
function arc(f0, f1) {
  const [x0, y0] = pt(f0, R), [x1, y1] = pt(f1, R);
  const large = (f1 - f0) * SWEEP > 180 ? 1 : 0;
  return 'M ' + x0.toFixed(2) + ' ' + y0.toFixed(2) + ' A ' + R + ' ' + R + ' 0 ' + large + ' 1 ' + x1.toFixed(2) + ' ' + y1.toFixed(2);
}
function add(svg, tag, attrs) {
  const e = document.createElementNS(NS, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  svg.appendChild(e);
  return e;
}
function initGauges() {
  for (const g of GAUGES) {
    const svg = $('gauge_' + g.id);
    add(svg, 'path', { d: arc(0, 1), fill: 'none', stroke: '#1e2430', 'stroke-width': 8, 'stroke-linecap': 'round' });
    for (const [a, b, col] of g.bands) {
      add(svg, 'path', { d: arc(a / g.max, b / g.max), fill: 'none', stroke: col, 'stroke-width': 8 });
    }
    const [x2, y2] = pt(0, R - 10);
    add(svg, 'line', { id: 'n_' + g.id, x1: CX, y1: CY, x2, y2, stroke: '#e6e9ef', 'stroke-width': 2.5, 'stroke-linecap': 'round' });
    add(svg, 'circle', { cx: CX, cy: CY, r: 3, fill: '#e6e9ef' });
    add(svg, 'text', { id: 'v_' + g.id, x: CX, y: CY - 10 });
  }
}
function setGauge(g, v) {
  const txt = $('v_' + g.id);
  const needle = $('n_' + g.id);
  if (v < 0) {
    txt.textContent = '-';
    return;
  }
  txt.textContent = v.toFixed(1) + g.unit;
  const f = Math.max(0, Math.min(1, v / g.max));
  const [x2, y2] = pt(f, R - 10);
  needle.setAttribute('x2', x2.toFixed(2));
  needle.setAttribute('y2', y2.toFixed(2));
}
function cellColor(v) {
  if (v < 0) return '#4b5563';
  if (v < 30) return '#2e7d32';
  if (v < 100) return '#b58900';
  return '#c62828';
}
let ymax = 200;
let lineMode = 'wavy';
let lastSnap = null;
function setZoom(ms) {
  ymax = ms;
  for (const b of document.querySelectorAll('#detail-zoom button')) {
    b.classList.toggle('active', Number(b.dataset.ms) === ms);
  }
  if (lastSnap) renderDetail(lastSnap);
}
for (const b of document.querySelectorAll('#detail-zoom button')) {
  b.addEventListener('click', () => setZoom(Number(b.dataset.ms)));
}
function setMode(mode) {
  lineMode = mode;
  for (const b of document.querySelectorAll('#detail-mode button')) {
    b.classList.toggle('active', b.dataset.mode === mode);
  }
  if (lastSnap) renderDetail(lastSnap);
}
for (const b of document.querySelectorAll('#detail-mode button')) {
  b.addEventListener('click', () => setMode(b.dataset.mode));
}
function catmull(p0, p1, p2, p3, t) {
  const t2 = t * t, t3 = t2 * t;
  const sp = (a, b, c, d) => 0.5 * (2 * b + (-a + c) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (-a + 3 * b - 3 * c + d) * t3);
  return [sp(p0[0], p1[0], p2[0], p3[0]), sp(p0[1], p1[1], p2[1], p3[1])];
}
function polylineD(segs) {
  let d = '';
  for (const pts of segs) {
    if (!pts.length) continue;
    if (lineMode === 'wavy' && pts.length >= 2) {
      let mn = Infinity, mx = -Infinity;
      for (const p of pts) { mn = Math.min(mn, p[1]); mx = Math.max(mx, p[1]); }
      d += 'M' + pts[0][0].toFixed(1) + ' ' + pts[0][1].toFixed(1) + ' ';
      for (let i = 0; i < pts.length - 1; i++) {
        const p0 = pts[Math.max(0, i - 1)], p1 = pts[i], p2 = pts[i + 1], p3 = pts[Math.min(pts.length - 1, i + 2)];
        for (let s = 1; s <= 4; s++) {
          const q = catmull(p0, p1, p2, p3, s / 4);
          const x = Math.max(Math.min(p1[0], p2[0]), Math.min(Math.max(p1[0], p2[0]), q[0]));
          const y = Math.max(mn, Math.min(mx, q[1]));
          d += 'L' + x.toFixed(1) + ' ' + y.toFixed(1) + ' ';
        }
      }
    } else {
      d += pts.map((p, i) => (i ? 'L' : 'M') + p[0].toFixed(1) + ' ' + p[1].toFixed(1)).join(' ') + ' ';
    }
  }
  return d;
}
function renderAxes() {
  const L = 44, T = 12, pw = 544, ph = 162;
  const ax = $('detail-axes');
  ax.textContent = '';
  const lines = 10;
  for (let i = 0; i <= lines; i++) {
    const y = T + ph - (i / lines) * ph;
    add(ax, 'line', { x1: L, y1: y, x2: L + pw, y2: y, stroke: i === 0 ? '#2b3442' : '#1e2430', 'stroke-width': 1 });
    const t = add(ax, 'text', { x: 38, y: y + 3, 'text-anchor': 'end', 'font-size': 8 });
    t.textContent = String(i * ymax / lines);
  }
  add(ax, 'line', { x1: L, y1: T, x2: L, y2: T + ph, stroke: '#2b3442', 'stroke-width': 1 });
  const ms = add(ax, 'text', { x: 4, y: 10 });
  ms.textContent = 'ms';
  const s = add(ax, 'text', { x: L + pw - 10, y: 192 });
  s.textContent = 's';
}
function renderDetail(s) {
  $('detail-title').textContent = s.selected ? 'Dettaglio · ' + s.selected : 'Dettaglio';
  renderAxes();
  const g = $('detail-draw');
  g.textContent = '';
  const smp = (s.samples || []).filter(p => typeof p.t === 'number' && isFinite(p.t));
  if (!smp.length) return;
  const L = 44, T = 12, pw = 544, ph = 162;
  const t0 = smp[0].t, t1 = smp[smp.length - 1].t, span = (t1 - t0) || 1;
  const X = t => L + (t - t0) / span * pw;
  // shortcut: RTT above ymax clamped to top of the axis; zoom changes ymax.
  const Y = v => T + ph - Math.max(0, Math.min(ymax, v)) / ymax * ph;
  const segs = [];
  let cur = null;
  for (const p of smp) {
    if (p.rtt_ms < 0) { cur = null; continue; }
    if (!cur) { cur = []; segs.push(cur); }
    cur.push([X(p.t), Y(p.rtt_ms)]);
  }
  const d = polylineD(segs);
  if (d) {
    const e = document.createElementNS(NS, 'path');
    e.setAttribute('d', d);
    e.setAttribute('fill', 'none');
    e.setAttribute('stroke', '#4fc3f7');
    e.setAttribute('stroke-width', 1.5);
    g.appendChild(e);
  }
  for (const p of smp) {
    if (p.rtt_ms >= 0) continue;
    const x = X(p.t), y = T + ph;
    const c = document.createElementNS(NS, 'path');
    c.setAttribute('d', 'M' + (x - 3) + ' ' + (y - 3) + 'l6 6m0 -6l-6 6');
    c.setAttribute('stroke', '#e53935');
    c.setAttribute('stroke-width', 1.5);
    g.appendChild(c);
  }
}
function render(s) {
  lastSnap = s;
  $('host').textContent = s.host || '';
  $('status').textContent = s.status || '';
  $('interval').textContent = s.interval || '';
  for (const g of GAUGES) setGauge(g, s[g.key]);
  renderDetail(s);
  const tbody = $('hops');
  tbody.textContent = '';
  const strip = $('strip');
  strip.textContent = '';
  for (const h of s.hops) {
    const tr = document.createElement('tr');
    for (const val of [h.ttl, h.hostname || '-', h.addr || '-', num(h.loss_pct), num(h.last_ms), num(h.min_ms), num(h.avg_ms), num(h.max_ms), num(h.jitter_ms)]) {
      const td = document.createElement('td');
      td.textContent = String(val);
      tr.appendChild(td);
    }
    tbody.appendChild(tr);
    const c = document.createElement('div');
    c.className = 'cell';
    c.style.background = cellColor(h.last_ms);
    c.title = 'TTL ' + h.ttl + ': ' + num(h.last_ms) + ' ms';
    c.textContent = h.ttl;
    strip.appendChild(c);
  }
}
async function poll() {
  try {
    const r = await fetch('/data.json', { cache: 'no-store' });
    if (r.ok) render(await r.json());
  } catch (_) {}
}
initGauges();
renderAxes();
poll();
setInterval(poll, 1000);
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn sample_snapshot() -> Snapshot {
        Snapshot {
            host: "example.test".into(),
            running: true,
            interval: "1s".into(),
            status: "attivo".into(),
            theme: "dark",
            hops: vec![HopRow {
                ttl: 1,
                addr: "192.168.1.1".into(),
                hostname: "gw".into(),
                loss_pct: 0.0,
                last_ms: 12.5,
                min_ms: 10.0,
                avg_ms: 11.0,
                max_ms: 20.0,
                jitter_ms: 1.5,
            }],
            loss_pct: 0.0,
            rtt_avg_ms: 11.0,
            jitter_ms: 1.5,
            samples: vec![
                SampleRow { t: 1.0, rtt_ms: 10.5 },
                SampleRow { t: 2.0, rtt_ms: -1.0 },
            ],
            selected: "ttl=1 · 192.168.1.1".into(),
        }
    }

    #[test]
    fn snapshot_serializes_to_json() {
        let json = serde_json::to_string(&sample_snapshot()).unwrap();
        for key in [
            "host", "running", "interval", "status", "theme", "hops", "loss_pct",
            "rtt_avg_ms", "jitter_ms", "ttl", "addr", "hostname", "last_ms",
            "min_ms", "avg_ms", "max_ms",
        ] {
            assert!(json.contains(&format!("\"{key}\"")), "missing {key} in {json}");
        }
    }

    #[test]
    fn snapshot_serializes_samples() {
        let json = serde_json::to_string(&sample_snapshot()).unwrap();
        for key in ["\"samples\"", "\"rtt_ms\":-1.0", "\"selected\":\"ttl=1 · 192.168.1.1\""] {
            assert!(json.contains(key), "missing {key} in {json}");
        }
        assert_eq!(sample_snapshot().samples.len(), 2);
    }

    #[test]
    fn page_contains_gauge_and_detail_svg() {
        assert!(PAGE.contains("<svg"), "no <svg in PAGE");
        for id in [
            "gauge_loss", "gauge_rtt", "gauge_jit", "detail", "detail-draw", "detail-title",
        ] {
            assert!(PAGE.contains(&format!("id=\"{id}\"")), "missing id {id}");
        }
    }

    #[test]
    fn page_contains_zoom_buttons_and_default() {
        for label in [">400 ms</button>", ">200 ms</button>", ">100 ms</button>"] {
            assert!(PAGE.contains(label), "missing zoom button {label}");
        }
        assert!(PAGE.contains("data-default=\"200\""), "missing default 200");
        assert!(PAGE.contains("let ymax = 200;"), "missing ymax default");
    }

    #[test]
    fn page_contains_line_mode_toggle() {
        for label in [">Ondulata</button>", ">Spigoli</button>"] {
            assert!(PAGE.contains(label), "missing line mode button {label}");
        }
        assert!(PAGE.contains("let lineMode = 'wavy';"), "missing wavy default");
    }

    #[test]
    fn lan_ip_returns_ipv4_when_available() {
        let ip = WebServer::lan_ip();
        if let Some(ip) = ip {
            assert!(!ip.is_loopback(), "got loopback {ip}");
        }
        // If the host has any non-loopback IPv4 interface, lan_ip must find it.
        let has_net = unsafe {
            let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
            if libc::getifaddrs(&mut ifap) != 0 {
                false
            } else {
                let mut found = false;
                let mut cur = ifap;
                while !cur.is_null() {
                    let ifa = &*cur;
                    if !ifa.ifa_addr.is_null()
                        && (*ifa.ifa_addr).sa_family == libc::AF_INET as u16
                    {
                        let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        let v4 = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                        if !v4.is_loopback() {
                            found = true;
                            break;
                        }
                    }
                    cur = ifa.ifa_next;
                }
                libc::freeifaddrs(ifap);
                found
            }
        };
        if has_net {
            assert!(ip.is_some(), "expected Some lan ip");
        }
    }

    #[test]
    fn stop_returns_despite_silent_client() {
        let srv = WebServer::start(0).expect("start");
        let addr = srv.addr();
        let silent = TcpStream::connect(addr).expect("connect silent");
        thread::sleep(Duration::from_millis(100));
        let t0 = std::time::Instant::now();
        srv.stop();
        let elapsed = t0.elapsed();
        assert!(
            elapsed < Duration::from_secs(3),
            "stop took {:?}",
            elapsed
        );
        drop(silent);
        let rebound = TcpListener::bind(("0.0.0.0", addr.port()));
        assert!(rebound.is_ok(), "port {} still busy: {:?}", addr.port(), rebound.err());
    }

    #[test]
    fn server_serves_updated_snapshot() {
        let srv = WebServer::start(0).expect("start");
        let addr = srv.addr();
        srv.update(sample_snapshot());
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream
            .write_all(b"GET /data.json HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        srv.stop();
        assert!(resp.contains("200 OK"), "{resp}");
        assert!(resp.contains("application/json"), "{resp}");
        for key in ["\"host\":\"example.test\"", "\"last_ms\":12.5", "\"ttl\":1", "\"loss_pct\":0.0"] {
            assert!(resp.contains(key), "missing {key} in {resp}");
        }
    }
}
