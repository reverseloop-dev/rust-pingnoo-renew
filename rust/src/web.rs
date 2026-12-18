//! Minimal LAN web dashboard: serves the current snapshot as HTML and JSON.

use crate::i18n::Lang;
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
    #[serde(default)]
    pub lang: Lang,
    pub hops: Vec<HopRow>,
    pub loss_pct: f64,
    pub rtt_avg_ms: f64,
    pub jitter_ms: f64,
    pub samples: Vec<SampleRow>,
    pub selected: String,
    #[serde(default)]
    pub extras: Vec<ExtraSeriesRow>,
    #[serde(default)]
    pub path_mtu: Option<u16>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            host: String::new(),
            running: false,
            interval: String::new(),
            status: String::new(),
            theme: "dark",
            lang: Lang::It,
            hops: Vec::new(),
            loss_pct: -1.0,
            rtt_avg_ms: -1.0,
            jitter_ms: -1.0,
            samples: Vec::new(),
            selected: String::new(),
            extras: Vec::new(),
            path_mtu: None,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct ExtraSeriesRow {
    pub kind: String,
    pub label: String,
    pub target: String,
    pub value_ms: f64,
    pub samples: Vec<SampleRow>,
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
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut out = stream;
    let snap_lang = snap.lock().unwrap_or_else(|e| e.into_inner()).lang;
    let (status, ctype, body, extra) = match path.as_str() {
        "/" => (
            "200 OK",
            "text/html; charset=utf-8",
            localized_page(snap_lang),
            "",
        ),
        "/snapshot.html" => {
            let json = serde_json::to_string(&*snap.lock().unwrap_or_else(|e| e.into_inner()))
                .unwrap_or_else(|_| "{}".to_string());
            (
                "200 OK",
                "text/html; charset=utf-8",
                offline_page_lang(&json, snap_lang),
                "Content-Disposition: attachment; filename=\"pingnoo-snapshot-reverseloop_dev.html\"\r\n",
            )
        }
        "/data.json" => {
            let json = serde_json::to_string(&*snap.lock().unwrap_or_else(|e| e.into_inner()))
                .unwrap_or_else(|_| "{}".to_string());
            ("200 OK", "application/json", json, "")
        }
        _ => (
            "404 Not Found",
            "text/plain; charset=utf-8",
            "404 Not Found".to_string(),
            "",
        ),
    };
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    out.flush()
}

/// Dashboard HTML nella lingua scelta; `PAGE` resta la versione italiana.
fn localized_page(lang: Lang) -> String {
    if lang.is_it() {
        return PAGE.to_string();
    }
    PAGE.replace("<html lang=\"it\">", "<html lang=\"en\">")
        .replace("Scarica HTML", "Download HTML")
        .replace("Perdita", "Loss")
        .replace("RTT medio ms", "Mean RTT ms")
        .replace("Dettaglio", "Detail")
        .replace("Indirizzo", "Address")
        .replace("Ultimo", "Last")
        .replace("Medio", "Avg")
        .replace("Ondulata", "Wavy")
        .replace("Spigoli", "Corners")
        .replace("'percorso'", "'path'")
}

/// Standalone copy of the dashboard with the snapshot embedded; works from file://.
pub fn offline_page(json: &str) -> String {
    offline_page_lang(json, Lang::It)
}

/// Come [`offline_page`], nella lingua indicata.
pub fn offline_page_lang(json: &str, lang: Lang) -> String {
    let escaped = json.replace('<', "\\u003c");
    localized_page(lang).replacen("<script>\nconst $ = id =>", &format!("<script>const SNAPSHOT = {escaped};</script>\n<script>\nconst $ = id =>"), 1)
        .replacen("poll();\nsetInterval(poll, 1000);", "render(SNAPSHOT);", 1)
        .replacen("const PRINT_MODE = false;", "const PRINT_MODE = true;", 1)
        .replacen("</head>", "<style>\nbody { background: #fff; color: #111; }\n.meta { color: #555; }\n.gauge .label { color: #555; }\n.gauge text { fill: #111; }\n.gauge svg line { stroke: #111; }\n.gauge svg circle { fill: #111; }\n.gauge svg path[stroke=\"#1e2430\"] { stroke: #ddd; }\n.detail h2 { color: #555; }\n.detail svg { background: #fff; }\n.detail text { fill: #555; }\n.detail svg line { stroke: #ddd; }\n.detail svg path[stroke=\"#4fc3f7\"] { stroke: #1565c0; }\n.legend { color:#555; } .gauge .target { color:#555; }\n.zoom button { background: #fff; color: #333; border-color: #ccc; }\n.zoom button.active { background: #1565c0; color: #fff; border-color: #1565c0; }\nth, td { border-bottom-color: #ddd; }\nth { color: #333; }\n</style>\n</head>", 1)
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
.gauge .target { color:#9aa4b2; font-size:11px; }
.legend { display:flex; gap:12px; flex-wrap:wrap; align-items:center; margin:4px 0; font-size:11px; color:#9aa4b2; } .legend .li { display:inline-flex; align-items:center; gap:4px; } .legend .sw { display:inline-block; width:24px; height:0; border-top:2px solid currentColor; } .legend .sw.dash { border-top-style:dashed; } .legend .sw.dot { border-top-style:dotted; }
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
  <a class="meta" id="snapshot-link" href="/snapshot.html" download="pingnoo-snapshot-reverseloop_dev.html">Scarica HTML</a>
</header>
<div class="gauges">
  <div class="gauge"><svg id="gauge_loss" viewBox="0 0 120 120"></svg><span class="label">Perdita %</span></div>
  <div class="gauge"><svg id="gauge_rtt" viewBox="0 0 120 120"></svg><span class="label">RTT medio ms</span></div>
  <div class="gauge"><svg id="gauge_jit" viewBox="0 0 120 120"></svg><span class="label">Jitter ms</span></div>
</div>
<div class="gauges" id="gauges-extra"></div>
<div class="detail">
  <h2 id="detail-title">Dettaglio</h2>
  <div class="legend" id="detail-legend"></div>
  <svg id="detail" viewBox="0 0 600 200">
    <g id="detail-axes"></g>
    <g id="detail-draw"></g>
  </svg>
  <div class="zoom" id="detail-zoom" data-default="100">
    <button data-ms="1000">1000 ms</button>
    <button data-ms="400">400 ms</button>
    <button data-ms="200">200 ms</button>
    <button data-ms="100" class="active">100 ms</button>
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
const PRINT_MODE = false;
const LINE = { rtt: PRINT_MODE ? '#1565c0' : '#4fc3f7', http: PRINT_MODE ? '#6D28D9' : '#A78BFA', dns: PRINT_MODE ? '#C2410C' : '#FB923C' };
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
let ymax = 100;
let zoomUser = false;
let lineMode = 'wavy';
let lastSnap = null;
function autoZoom(host) {
  if (zoomUser) return;
  const ip = /^\d+\.\d+\.\d+\.\d+$/.test(host || '');
  ymax = ip ? 100 : 1000;
  for (const b of document.querySelectorAll('#detail-zoom button')) {
    b.classList.toggle('active', Number(b.dataset.ms) === ymax);
  }
}
function setZoom(ms) {
  ymax = ms;
  for (const b of document.querySelectorAll('#detail-zoom button')) {
    b.classList.toggle('active', Number(b.dataset.ms) === ms);
  }
  if (lastSnap) renderDetail(lastSnap);
}
for (const b of document.querySelectorAll('#detail-zoom button')) {
  b.addEventListener('click', () => { zoomUser = true; setZoom(Number(b.dataset.ms)); });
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
  const lg = $('detail-legend');
  lg.textContent = '';
  const legItem = (color, cls, text) => {
    const li = document.createElement('span');
    li.className = 'li';
    li.style.color = color;
    const sw = document.createElement('span');
    sw.className = 'sw' + (cls ? ' ' + cls : '');
    li.appendChild(sw);
    li.appendChild(document.createTextNode(text));
    lg.appendChild(li);
  };
  const extras = s.extras || [];
  legItem(LINE.rtt, '', 'RTT');
  if (extras.some(e => e.kind === 'http')) legItem(LINE.http, PRINT_MODE ? 'dash' : '', 'HTTP');
  if (extras.some(e => e.kind === 'dns')) legItem(LINE.dns, PRINT_MODE ? 'dot' : '', 'DNS');
  legItem('#e53935', '', 'Timeout');
  const smp = (s.samples || []).filter(p => typeof p.t === 'number' && isFinite(p.t));
  const allTs = smp.map(p => p.t);
  for (const ex of extras) for (const p of (ex.samples || [])) if (typeof p.t === 'number' && isFinite(p.t)) allTs.push(p.t);
  if (!allTs.length) return;
  const t0 = Math.min(...allTs), t1 = Math.max(...allTs);
  renderAxes();
  const g = $('detail-draw');
  g.textContent = '';
  const L = 44, T = 12, pw = 544, ph = 162;
  const span = (t1 - t0) || 1;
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
    e.setAttribute('stroke', LINE.rtt);
    e.setAttribute('stroke-width', 1.5);
    g.appendChild(e);
  }
  for (const ex of (s.extras || [])) {
    const esegs = [];
    let ecur = null;
    for (const p of (ex.samples || [])) {
      if (typeof p.t !== 'number' || !isFinite(p.t) || !(p.rtt_ms >= 0)) { ecur = null; continue; }
      if (!ecur) { ecur = []; esegs.push(ecur); }
      ecur.push([X(p.t), Y(p.rtt_ms)]);
    }
    const ed = polylineD(esegs);
    if (!ed) continue;
    const e = document.createElementNS(NS, 'path');
    e.setAttribute('d', ed);
    e.setAttribute('fill', 'none');
    e.setAttribute('stroke', ex.kind === 'dns' ? LINE.dns : LINE.http);
    e.setAttribute('stroke-width', 1.5);
    if (PRINT_MODE) e.setAttribute('stroke-dasharray', ex.kind === 'dns' ? '1 4' : '6 4');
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
function renderExtraGauges(s) {
  const box = $('gauges-extra');
  box.textContent = '';
  const gauge = (label, target, text, f, bands) => {
    const div = document.createElement('div');
    div.className = 'gauge';
    const svg = document.createElementNS(NS, 'svg');
    svg.setAttribute('viewBox', '0 0 120 120');
    div.appendChild(svg);
    const lb = document.createElement('span');
    lb.className = 'label';
    lb.textContent = label;
    div.appendChild(lb);
    if (target) {
      const tg = document.createElement('span');
      tg.className = 'target';
      tg.textContent = target;
      div.appendChild(tg);
    }
    box.appendChild(div);
    add(svg, 'path', { d: arc(0, 1), fill: 'none', stroke: '#1e2430', 'stroke-width': 8, 'stroke-linecap': 'round' });
    const cl = v => Math.max(0, Math.min(1, v));
    for (const [a, b, col] of bands) {
      const f0 = cl(a), f1 = cl(b);
      if (f1 <= f0) continue;
      add(svg, 'path', { d: arc(f0, f1), fill: 'none', stroke: col, 'stroke-width': 8 });
    }
    const [x2, y2] = pt(cl(f), R - 10);
    add(svg, 'line', { x1: CX, y1: CY, x2: x2.toFixed(2), y2: y2.toFixed(2), stroke: '#e6e9ef', 'stroke-width': 2.5, 'stroke-linecap': 'round' });
    add(svg, 'circle', { cx: CX, cy: CY, r: 3, fill: '#e6e9ef' });
    const t = add(svg, 'text', { x: CX, y: CY - 10 });
    t.textContent = text;
  };
  for (const ex of (s.extras || [])) {
    const v = ex.value_ms;
    const max = Math.max(200, Math.ceil(Math.max(0, v) * 1.5 / 10) * 10);
    gauge(ex.label + ' (ms)', ex.target, v < 0 ? '-' : v.toFixed(1) + ' ms', Math.max(0, v) / max,
      [[0, 30 / max, '#3ba55d'], [30 / max, Math.min(100, max) / max, '#b58900'], [100 / max, 1, '#c62828']]);
  }
  if (s.path_mtu != null) {
    const v = s.path_mtu, mn = 1280, mx = 1500;
    gauge('MTU (B)', 'percorso', v.toFixed(0) + ' B', (v - mn) / (mx - mn),
      [[0, (1380 - mn) / (mx - mn), '#c62828'], [(1380 - mn) / (mx - mn), (1480 - mn) / (mx - mn), '#b58900'], [(1480 - mn) / (mx - mn), 1, '#3ba55d']]);
  }
}
function render(s) {
  lastSnap = s;
  $('host').textContent = s.host || '';
  $('status').textContent = s.status || '';
  $('interval').textContent = s.interval || '';
  for (const g of GAUGES) setGauge(g, s[g.key]);
  renderExtraGauges(s);
  autoZoom(s.host);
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
async function saveSnapshot(ev) {
  if (typeof SNAPSHOT !== 'undefined') return; // offline: comportamento predefinito del link
  if (!window.showSaveFilePicker) return; // fallback: download classico del link
  ev.preventDefault();
  const name = 'pingnoo-snapshot-reverseloop_dev.html';
  try {
    const res = await fetch('/snapshot.html', { cache: 'no-store' });
    if (!res.ok) throw new Error('fetch');
    const blob = await res.blob();
    const handle = await window.showSaveFilePicker({
      suggestedName: name,
      types: [{ description: 'HTML', accept: { 'text/html': ['.html'] } }],
    });
    const writable = await handle.createWritable();
    await writable.write(blob);
    await writable.close();
  } catch (e) {
    if (e && e.name === 'AbortError') return; // annullato dall'utente
    const a = document.createElement('a');
    a.href = '/snapshot.html';
    a.download = name;
    a.click();
  }
}
const snapLink = document.getElementById('snapshot-link');
if (snapLink) snapLink.addEventListener('click', saveSnapshot);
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
            lang: Lang::It,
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
                SampleRow {
                    t: 1.0,
                    rtt_ms: 10.5,
                },
                SampleRow {
                    t: 2.0,
                    rtt_ms: -1.0,
                },
            ],
            selected: "ttl=1 · 192.168.1.1".into(),
            extras: Vec::new(),
            path_mtu: None,
        }
    }

    #[test]
    fn snapshot_serializes_to_json() {
        let json = serde_json::to_string(&sample_snapshot()).unwrap();
        for key in [
            "host",
            "running",
            "interval",
            "status",
            "theme",
            "hops",
            "loss_pct",
            "rtt_avg_ms",
            "jitter_ms",
            "ttl",
            "addr",
            "hostname",
            "last_ms",
            "min_ms",
            "avg_ms",
            "max_ms",
        ] {
            assert!(
                json.contains(&format!("\"{key}\"")),
                "missing {key} in {json}"
            );
        }
    }

    #[test]
    fn snapshot_serializes_samples() {
        let json = serde_json::to_string(&sample_snapshot()).unwrap();
        for key in [
            "\"samples\"",
            "\"rtt_ms\":-1.0",
            "\"selected\":\"ttl=1 · 192.168.1.1\"",
        ] {
            assert!(json.contains(key), "missing {key} in {json}");
        }
        assert_eq!(sample_snapshot().samples.len(), 2);
    }

    #[test]
    fn page_contains_gauge_and_detail_svg() {
        assert!(PAGE.contains("<svg"), "no <svg in PAGE");
        for id in [
            "gauge_loss",
            "gauge_rtt",
            "gauge_jit",
            "detail",
            "detail-draw",
            "detail-title",
        ] {
            assert!(PAGE.contains(&format!("id=\"{id}\"")), "missing id {id}");
        }
    }

    #[test]
    fn page_contains_zoom_buttons_and_default() {
        for label in [
            ">1000 ms</button>",
            ">400 ms</button>",
            ">200 ms</button>",
            ">100 ms</button>",
        ] {
            assert!(PAGE.contains(label), "missing zoom button {label}");
        }
        assert!(PAGE.contains("data-default=\"100\""), "missing default 100");
        assert!(PAGE.contains("let ymax = 100;"), "missing ymax default");
    }

    #[test]
    fn page_auto_zooms_domains_to_1000_until_user_clicks() {
        assert!(PAGE.contains("let zoomUser = false;"), "missing zoomUser");
        assert!(
            PAGE.contains("zoomUser = true;"),
            "click does not mark zoomUser"
        );
        assert!(
            PAGE.contains("ymax = ip ? 100 : 1000;"),
            "missing 1000 default for domains"
        );
        assert!(
            PAGE.contains("/^\\d+\\.\\d+\\.\\d+\\.\\d+$/"),
            "missing IPv4 detection"
        );
    }

    #[test]
    fn page_contains_line_mode_toggle() {
        for label in [">Ondulata</button>", ">Spigoli</button>"] {
            assert!(PAGE.contains(label), "missing line mode button {label}");
        }
        assert!(
            PAGE.contains("let lineMode = 'wavy';"),
            "missing wavy default"
        );
    }

    #[test]
    fn offline_page_embeds_snapshot_and_skips_poll() {
        let page = offline_page(r#"{"host":"example.test"}"#);
        assert!(page.contains("const SNAPSHOT = {"), "no SNAPSHOT const");
        assert!(
            page.contains(r#""host":"example.test""#),
            "snapshot json missing"
        );
        assert!(page.contains("render(SNAPSHOT)"), "no render(SNAPSHOT)");
        assert!(
            !page.contains("setInterval(poll"),
            "poll still scheduled offline"
        );
    }

    #[test]
    fn offline_page_escapes_script_tag() {
        let page = offline_page(r#"{"host":"</script><script>"}"#);
        assert!(
            !page.contains("</script><script>"),
            "script tag not escaped"
        );
        assert!(page.contains(r"\u003c/script>"), "escaped tag missing");
    }

    #[test]
    fn offline_page_is_light_for_print() {
        let page = offline_page("{}");
        assert!(page.contains("background: #fff"), "no light override");
        assert!(
            page.find("background: #fff").unwrap() > page.find("</style>").unwrap(),
            "override must come after original style"
        );
        assert!(
            !PAGE.contains("background: #fff"),
            "live page must stay dark"
        );
    }

    #[test]
    fn page_has_extra_gauges_and_legend() {
        for needle in [
            "id=\"gauges-extra\"",
            "id=\"detail-legend\"",
            "renderExtraGauges",
            "PRINT_MODE = false",
            "stroke-dasharray",
        ] {
            assert!(PAGE.contains(needle), "missing {needle} in PAGE");
        }
    }

    #[test]
    fn page_detail_view_includes_extra_samples_in_time_range() {
        assert!(PAGE.contains("ex.samples"), "detail ignores extra samples");
        assert!(
            PAGE.contains("const t0 = Math.min(...allTs), t1 = Math.max(...allTs);"),
            "detail time range does not span hop and extra samples"
        );
    }

    #[test]
    fn offline_page_uses_print_mode_and_dashes() {
        let page = offline_page("{}");
        assert!(page.contains("PRINT_MODE = true"), "no print mode");
        assert!(
            !page.contains("PRINT_MODE = false"),
            "print mode not replaced"
        );
        assert!(page.contains("stroke-dasharray"), "no dasharray");
        assert!(
            page.contains(".legend { color:#555; }"),
            "no print legend color"
        );
    }

    #[test]
    fn english_page_and_offline_snapshot_use_english_labels() {
        let mut snap = sample_snapshot();
        snap.lang = Lang::En;
        let page = localized_page(snap.lang);
        for needle in [
            "Loss %",
            "Mean RTT ms",
            "Download HTML",
            ">Wavy</button>",
            ">Corners</button>",
            ">Detail</h2>",
            "<th>Address</th>",
            "<th>Loss</th>",
            "id=\"detail-title\"",
        ] {
            assert!(page.contains(needle), "missing English {needle}");
        }
        assert!(!page.contains("Perdita"), "Italian Perdita left in EN page");
        assert!(!page.contains("Ondulata"), "Italian mode left in EN page");
        assert!(
            !page.contains("Scarica HTML"),
            "Italian download left in EN page"
        );

        let html = offline_page_lang(r#"{"host":"example.test"}"#, Lang::En);
        assert!(html.contains("const SNAPSHOT ="), "no embedded snapshot");
        assert!(html.contains("Loss %"), "offline EN labels missing");
        assert!(html.contains("Download HTML"), "offline EN link missing");
        for italian in [
            "Perdita",
            "Dettaglio",
            "Indirizzo",
            "Ultimo",
            "Medio",
            "Ondulata",
            "Spigoli",
            "Scarica HTML",
            "'percorso'",
        ] {
            assert!(!html.contains(italian), "Italian {italian} left in EN HTML");
        }
        // Default helper stays Italian.
        assert!(offline_page("{}").contains("Perdita"));
    }

    #[test]
    fn server_serves_english_dashboard_and_snapshot() {
        let srv = WebServer::start(0).expect("start");
        let addr = srv.addr();
        let mut snap = sample_snapshot();
        snap.lang = Lang::En;
        srv.update(snap);
        for (path, needle) in [("/", "Loss %"), ("/snapshot.html", "Download HTML")] {
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream
                .write_all(
                    format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                        .as_bytes(),
                )
                .unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            assert!(resp.contains("200 OK"), "{resp}");
            assert!(resp.contains(needle), "{path} missing {needle}");
            assert!(!resp.contains("Perdita"), "{path} still Italian");
        }
        srv.stop();
    }

    #[test]
    fn page_has_download_link() {
        assert!(PAGE.contains("href=\"/snapshot.html\""), "no snapshot link");
        assert!(PAGE.contains("Scarica HTML"), "no link label");
        assert!(PAGE.contains("id=\"snapshot-link\""), "no snapshot link id");
    }

    #[test]
    fn page_prompts_where_to_save_snapshot() {
        assert!(PAGE.contains("showSaveFilePicker"), "no save picker");
        assert!(PAGE.contains("saveSnapshot"), "no save handler");
        assert!(PAGE.contains("id=\"snapshot-link\""), "no snapshot link id");
        let offline = offline_page("{}");
        assert!(
            offline.contains("showSaveFilePicker"),
            "offline lost picker"
        );
        assert!(offline.contains("typeof SNAPSHOT"), "offline guard missing");
    }

    #[test]
    fn server_serves_offline_snapshot() {
        let srv = WebServer::start(0).expect("start");
        let addr = srv.addr();
        srv.update(sample_snapshot());
        let mut stream = TcpStream::connect(addr).expect("connect");
        stream
            .write_all(
                b"GET /snapshot.html HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        srv.stop();
        assert!(resp.contains("200 OK"), "{resp}");
        assert!(
            resp.contains("Content-Disposition: attachment; filename=\"pingnoo-snapshot-reverseloop_dev.html\""),
            "{resp}"
        );
        assert!(
            resp.contains("const SNAPSHOT ="),
            "no SNAPSHOT const in {resp}"
        );
        assert!(
            resp.contains(r#""host":"example.test""#),
            "host missing in {resp}"
        );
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
                    if !ifa.ifa_addr.is_null() && (*ifa.ifa_addr).sa_family == libc::AF_INET as u16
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
        assert!(elapsed < Duration::from_secs(3), "stop took {:?}", elapsed);
        drop(silent);
        let rebound = TcpListener::bind(("0.0.0.0", addr.port()));
        assert!(
            rebound.is_ok(),
            "port {} still busy: {:?}",
            addr.port(),
            rebound.err()
        );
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
        for key in [
            "\"host\":\"example.test\"",
            "\"last_ms\":12.5",
            "\"ttl\":1",
            "\"loss_pct\":0.0",
        ] {
            assert!(resp.contains(key), "missing {key} in {resp}");
        }
    }
}
