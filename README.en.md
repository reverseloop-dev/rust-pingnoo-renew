<h1 align="center">The REAL speed of your connection is the speed of its slowest point</h1>

<p align="center"><em>Check every hop along the path with pingnoo-renew to find the bottleneck and understand what to do about it.</em></p>

<p align="center"><img src="docs/logo.svg" width="720" alt="pingnoo-renew"></p>

<p align="center">
  <img src="https://img.shields.io/badge/license-GPLv3-blue.svg" alt="GPLv3 license">
  <img src="https://img.shields.io/badge/Rust-2021-orange.svg" alt="Rust 2021">
  <img src="https://img.shields.io/badge/Linux-only-2e8b57.svg" alt="Linux only">
  <img src="https://img.shields.io/badge/AppImage-x86__64-8a2be2.svg" alt="AppImage x86_64">
</p>

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="36" alt="Rustyard"></a><br>
  <strong>pingnoo-renew is in the <a href="https://rustyard.store/apps/pingnoo-renew/">Rustyard Software Center</a></strong>: install it from there to keep it always up to date.
</p>

Changes and fixed bugs: [CHANGELOG.md](CHANGELOG.md)

[Italiano](README.md) · **English**

## What it is

A fork of [pingnoo](https://github.com/nedrysoft/pingnoo) by Nedrysoft, rewritten from scratch in Rust.
It traces the route to a host and then keeps pinging every hop that answers.
Loss, RTT and jitter build up hop by hop in a table, in coloured lanes and in gauges.

## Gallery

| Dark (default) | Yellow |
|---|---|
| <img src="docs/screenshots/main-dark.png" alt="full window, dark theme"> | <img src="docs/screenshots/main-yellow.png" alt="full window, yellow theme"> |

*The same window in both themes: the command bar on top, then the session tabs and the hop table, the charts below, the timeline at the bottom; the lowest band holds the gauges on the left and the detail line on the right. The theme switches from the sun/moon button in the top right.*

## Why this project exists

This project rises from the ashes of [pingnoo](https://github.com/nedrysoft/pingnoo), Nedrysoft's network analyser that is no longer maintained. It is not a simple fork, but an attempt to bring it back to life and adapt it to modern everyday use.

Until now I had always built my tools from scratch, but I missed Pingnoo: on many occasions — even on my home connection — it let me see at a glance where the bottleneck was and understand whether a slowdown started from:

* **Local networks or Wi-Fi:** latency or instability inside the network, before traffic even reaches the internet.
* **Provider line (ISP):** congestion or variation along the first hops towards the outside network.
* **Intermediate path or remote server:** slowdowns on specific nodes along the route or on the final destination.
* **Active VPNs or encrypted tunnels:** traffic flows smoothly to the first node, but latency spikes or bandwidth drops when it enters the VPN server, or it stalls only on certain services because of MTU or VPN concentrator saturation.
* **Switch, cables and network ports (including 100 Mbps links or loops):** a damaged cable, a faulty port or degraded negotiation on a switch can cause micro-loss or jitter between two devices on the same LAN, even when Wi-Fi or the external fibre look fine.
* **Double NAT, firewall or overloaded home router:** the connection to the internet works intermittently, but latency grows right at the local router hop when there are too many simultaneous connections, NAT rules or a second router/modem in cascade.
* **Wi-Fi roaming or radio interference:** while you move around the house or office, the device stays attached to a distant access point or a crowded channel: you immediately see latency spikes and packet loss on the wireless last mile before even reaching the gateway.
* **Asymmetric routing or congested peering:** the outbound path to a server or cloud service looks fast, but the return goes through a different, congested path, or a single AS shows loss only towards specific destinations.
* **Slow or unreachable DNS:** pages or apps take seconds to start even when the network connection has low latency, a sign that the bottleneck is name resolution and not packet transport.

When I saw that the original project had stalled, I decided to pick it up again with a twofold goal: **give it new features** and a more modern interface. Since I was at it, I recompiled it entirely in **Rust** to aim for high performance, responsiveness and a code base that is simpler to maintain over time.

I hope you like it. As usual, if you have advice, reports or fixes, open a pull request or write to 4lbis@linuxmail.com

<p align="center">
  <picture>
    <source srcset="https://raw.githubusercontent.com/reverseloop-dev/rust-pingnoo-renew/main/docs/video/pingnoo-renew-demo.webp" type="image/webp">
    <img src="docs/video/pingnoo-renew-demo.gif" alt="pingnoo-renew demo video (loop)" width="640">
  </picture>
</p>

*One minute tour of the app, looping: window and themes, hop table, Logstalgia panel, RTT and jitter lanes, bars, detail line with zoom, gauges, HTTP/DNS/MTU probes, chart export, PNG and offline HTML, web dashboard, settings and AppImage. Where the browser supports animated WebP it loads the light version (5.0 MB); otherwise the GIF (5.4 MB). The 1280×720 25 fps MP4 version is at [docs/video/pingnoo-renew-demo.mp4](docs/video/pingnoo-renew-demo.mp4).*

## The window, section by section

The five sections can be collapsed with a grey arrow to the right of the title, all open on start-up; a single scroll bar runs down the left side of the window.

### Command bar

<img src="docs/screenshots/menu.png" alt="command bar">

*The command bar. On the left the name and the Host and Intervallo fields (Enter in either field starts the session). Then:*

- **1** Start/Pause
- **2** Mask: toggles host masking
- **3** Export
- **4** Settings
- **5** the `Web: OFFLINE/ONLINE` button for the web dashboard
- **6** the `Esporta grafici` button
- **7** the `written by reverseloop-dev` signature
- **8** the current theme name and the sun/moon toggle

*The status line runs under the bar.*

### Session tabs

<img src="docs/screenshots/tabs.png" alt="session tabs">

*Several sessions side by side:*

- **1** the active tab, with its `×` close button inside the tab
- **2** the second session tab
- **3** the `+` that opens a new session

### Hop table

<img src="docs/screenshots/hops.png" alt="hop table">

*One row per TTL with address, hostname, loss, last/min/mean/max RTT and jitter: RTT and jitter in milliseconds, loss in percent.*

- **1** the selected row, tinted across its full width with an accent bar on the left
- **2** the target row in alarm, with a red tint and a red bar
- **3** the jitter column

The `Cerca` (Search) field filters the rows by TTL, address or hostname.

### Logstalgia-style panel ([logstalgia.io](https://logstalgia.io/) and [github.com/acaudwell/Logstalgia](https://github.com/acaudwell/Logstalgia))

<img src="docs/screenshots/pong.png" alt="Logstalgia panel next to the table">

*To the right of the table, the traffic in Logstalgia style: "il mio host" (my host) sits on the left and every IP has its own paddle; the `Tutti gli hop` switch shows all paddles, otherwise only the selected hop's.*

- **1** the balls are the ping probes: one ball per real probe, flight time is clamped to 300–5000 ms for legibility
- **2** green/yellow/red colour based on latency
- **3** a lost packet is grey and dissolves, leaving a smoke trail
- **4** on impact the struck paddle flashes for 3 s and a shockwave starts

*The log strip at the top lists probes as `seq N · X ms` (or `seq N · perso`).*

### RTT lanes

| Dark | Yellow |
|---|---|
| <img src="docs/screenshots/lanes-dark.png" alt="RTT lanes, dark theme"> | <img src="docs/screenshots/lanes-yellow.png" alt="RTT lanes, yellow theme"> |

*One lane per hop, one sample per column:*

- **1** green = low RTT
- **2** yellow = medium RTT
- **3** red = spike above the high threshold
- **4** the smaller cross of a lost packet

*The time axis runs under the lanes from `-600 s` to `0 s`.*

Hovering over a lane shows a tooltip with minimum and maximum in ms, the time and the UTC clock; a click on the lane selects the hop.

RTT is the time a packet takes to reach a hop and come back, measured in milliseconds.

### Threshold legend

<img src="docs/screenshots/legend.png" alt="threshold legend">

*The legend repeats the limits in use:*

- **1** green under 30 ms
- **2** yellow under 100 ms
- **3** red from 100 ms up
- **4** the cross for lost packets

*The same thresholds are edited in Settings.*

### Jitter lanes

<img src="docs/screenshots/jitter-lanes.png" alt="jitter lanes">

*Like the RTT lanes, but for the variation between samples:*

- **1** a cell of high jitter
- **2** a cell of low jitter
- **3** the block's legend with the jitter thresholds, 10 ms and 30 ms

Jitter is the variation between one RTT and the next: the higher it is, the more unstable the connection.

### RTT bars per hop

<img src="docs/screenshots/bars.png" alt="RTT bars per hop">

*Distribution at a glance:*

- **1** the bar spans min to max
- **2** the marker indicates the mean value on the min-max bar

A click on the bar selects the hop.

### Detail line

| Wavy | Corners |
|---|---|
| <img src="docs/screenshots/detail-wavy.png" alt="wavy detail line"> | <img src="docs/screenshots/detail-corners.png" alt="cornered detail line"> |

*The same hop drawn two ways:*

- **1** the legend above the chart
- **2** the y axis in milliseconds, from 0 to the zoom's full scale (1000/400/200/100 ms, default 100)
- **3** the x axis `◀ Secondi ▶` limited to the window, never below zero
- **4** the red crosses of timeouts

*The 1000/400/200/100 ms zoom buttons (1000 ms comes first) and the mouse wheel change the scale, down to grids of 10 ms; the vertical grid has 10 constant rows and, under the chart, the line `1 quadratino = … ms/s` says how much one square is worth. The arrow points at the same spike, rounded in the wavy version and broken into straight segments in the cornered one. The style is picked from the Ondulata/Spigoli selector next to the detail line.*

<img src="docs/screenshots/detail-pair.png" alt="both detail line renderings side by side">

*Both renderings side by side, from the same instant:*

- **1** wavy
- **2** corners

*With the same spike in the same place.*

<img src="docs/screenshots/detail-zoom.png" alt="detail line zoom">

*Zoom at 100 ms (the default) with the 1000/400/200/100 buttons: the vertical grid with a constant number of rows, the x axis `◀ Secondi ▶`, the red crosses of timeouts and the line `1 quadratino = … ms/s`.*

### Gauges

| Loss | Mean RTT | Jitter |
|---|---|---|
| <img src="docs/screenshots/gauge-loss.png" alt="loss gauge"> | <img src="docs/screenshots/gauge-rtt.png" alt="RTT gauge"> | <img src="docs/screenshots/gauge-jitter.png" alt="jitter gauge"> |

*One gauge per metric:*

- **1** green band
- **2** yellow band
- **3** red band
- **4** the tick that marks the value, with the number in the middle
- **5** the label with unit
- **6** min and max at the sides of the scale

*The three bands are always visible, the part beyond the value is dimmed and there is no blue arc. The gauges summarise the destination hop (the last hop with an address).*

<img src="docs/screenshots/gauges-yellow.png" alt="all three gauges, yellow theme">

*The three gauges side by side in the light theme, in the order they appear: loss, mean RTT and jitter with the same green/yellow/red bands.*

<img src="docs/screenshots/gauges-good.png" alt="all three gauges in the green band">

*The three gauges with every value in the green band:*

- **1** loss
- **2** mean RTT
- **3** jitter

*Each with its value tick inside the green band.*

### HTTP/HTTPS, DNS and MTU probes

<img src="docs/screenshots/sonde.png" alt="HTTP, DNS and MTU probes in the gauge row and detail line">

*The extra probes in the lower band:*

- **1** `HTTP (ms)`, `DNS (ms)` and `MTU (B)` gauges in a second row, with the probe name in small text underneath (`example.com`, `google.it`, `percorso`)
- **2** the detail line with three series: light blue RTT, violet HTTP, orange DNS
- **3** automatic zoom: 1000 ms when the host is a domain, 100 ms when it is an IP

*Settings → Sonde: the HTTP/HTTPS URL field (empty = probe off, e.g. `https://example.com/`; HEAD request with GET fallback, 5 s timeout) and the `Sonda DNS` checkbox, enabled by default (A query for the session host name against the system resolver, first IPv4 nameserver; skipped when the Host field is an IP). The MTU probe (PMTUD over UDP with DF, unprivileged) is always on: it measures the path MTU in bytes, 1280–1500 scale with reversed bands (red below 1380, yellow 1380–1480, green from 1480). Probes start after discovery, at the session interval, and are saved in the session file. In the app and the live web dashboard the three lines are coloured and solid; in print files (PNG and offline HTML) colours are darker and line styles differ: RTT solid, HTTP dashed, DNS dotted, with a legend.*

<img src="docs/screenshots/sonde-impostazioni.png" alt="Sonde section in Settings">

*The Settings window, Sonde section:*

- **1** the HTTP/HTTPS probe URL field
- **2** the DNS probe checkbox (A query for the session host)

### Timeline and mini-map

<img src="docs/screenshots/timeline.png" alt="timeline and mini-map">

- **1** the slider moves a 600 s window along the whole recorded session, the ◀/▶ buttons shift it by 300 s
- **2** the mini-map shows the whole session and the active window
- **3** the Live button jumps back to real time

*A click on the mini-map jumps to that point.*

### Route discovery

<img src="docs/screenshots/discovery.png" alt="route discovery in progress">

*During discovery the table fills one hop at a time:*

- **1** the progress bar, a thin strip under the text that does not cover the caption

*When it ends, every hop that answers becomes a ping target and the charts start moving.*

### When something goes wrong

<img src="docs/screenshots/error-state.png" alt="session in error after a failed resolution">

*A failed resolution:*

- **1** the session flagged as an error
- **2** the message in the status line

*The window stays open and the host can be fixed.*

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="28" alt="Rustyard"></a><br>
  <strong>pingnoo-renew is in the <a href="https://rustyard.store/apps/pingnoo-renew/">Rustyard Software Center</a></strong>: automatic updates.
</p>

## Masking hosts

<img src="docs/screenshots/masking.png" alt="table with masking on">

*With masking on:*

- **1** public IPs replaced by `***`
- **2** hostnames masked
- **3** private addresses still visible

Two rules combine: a list of user-supplied regular expressions and automatic detection of public IPs (anything that is not private, loopback, link-local, CGNAT or `0.0.0.0/8`). Masking covers the table, the charts, the report, the CSV, the clipboard and the web dashboard.

<img src="docs/screenshots/settings.png" alt="settings window">

*The Settings window:*

- **1** the Interface scale slider (default 1.25, from 1.0 to 2.0)
- **2** the thresholds

*Theme, interval and masking live in the same window.*

<img src="docs/screenshots/settings-invalid.png" alt="settings with an invalid regex">

*With an invalid regex:*

- **1** the regex field
- **2** the list of discarded regexes, which reports them instead of applying them

## Report, export and saved sessions

<img src="docs/screenshots/export.png" alt="export panel">

*The Export panel: CSV report, copy of the text report to the clipboard, save the session as JSON and reload a saved session. A reloaded session opens read-only, but the timeline and charts stay navigable.*

## Web dashboard

<img src="docs/screenshots/web.png" alt="web dashboard">

*The `Web: OFFLINE/ONLINE` button next to Settings turns on the dashboard: it listens on all interfaces (`0.0.0.0:8080`, a free port if occupied), with no password, reachable at `http://<ip>:<port>`; it is meant for the LAN but stays exposed beyond it if the host has public IPs.*

- **1** the hop table
- **2** the round gauges in real time, with the HTTP/DNS/MTU second row when the probes are active
- **3** the detail line with the same controls as the app: 1000/400/200/100 ms (default 100), Ondulata/Spigoli, plus the extra HTTP (violet) and DNS (orange) lines, solid and coloured in the live view; at the bottom the strip of TTL cells

*The `Scarica HTML` link in the header downloads a snapshot of the current moment that looks like the dashboard and opens offline (no network), as a file named `pingnoo-snapshot-reverseloop_dev.html`: where the browser allows it asks where to save, otherwise it uses the browser download.*

*Caution: do not expose it to the internet unprotected, because anyone who can reach the port sees the session data.*

<img src="docs/screenshots/web-offline.png" alt="offline HTML snapshot, print ready">

*The HTML snapshot downloaded with `Scarica HTML`: white background and dark text, meant for printing on white paper; gauges (including the HTTP/DNS/MTU second row with the probe name), the detail line with the three lines distinguished in print (RTT solid, HTTP dashed, DNS dotted, darker colours) and its legend, the 1000/400/200/100 buttons (default 100) and the table stay readable.*

## Chart export (PNG)

<img src="docs/screenshots/esporta-grafici.png" alt="Esporta grafici window">

*The Esporta grafici window:*

- **1** the chart checkboxes (RTT lanes, jitter lanes, RTT bars, detail line, gauges, timeline)
- **2** the two time-range sliders, start and end, each with its UTC date and time
- **3** the starting folder
- **4** `Salva PNG`, which opens the save dialog to choose where to save and the file name (default `pingnoo-grafici-reverseloop_dev.png`)

<img src="docs/screenshots/export-png.png" alt="exported PNG, a single white file">

*The exported PNG: a single `pingnoo-grafici-reverseloop_dev.png` file with all selected charts stacked vertically, the same time range on every chart, white background and dark text for printing on paper. The PNG includes the extra HTTP/DNS/MTU gauges with the probe name and, in the detail line, the three lines distinguished for print (RTT solid, HTTP dashed, DNS dotted, darker colours) with a legend. Every chart carries the header `il mio host -> <target>` and the interval `dal <date and time> al <date and time> UTC`.*

## Command line

<img src="docs/screenshots/cli.png" alt="command line output">

*The two headless modes: `--traceroute <host>` lists the hops with TTL, address and reply code, with `--max-hops` and `--timeout-ms`; `--ping <host>` measures a single hop and prints its timings, with `--ttl`, `--count` and `--interval-ms` available. The `--exit-after <seconds>` flag closes the GUI by itself.*

```bash
pingnoo-renew --traceroute example.com --max-hops 20
pingnoo-renew --ping example.com --count 10 --interval-ms 500
```

## AppImage

<img src="docs/screenshots/appimage.png" alt="AppImage in CLI mode">

*The AppImage in CLI mode: `--traceroute` and `--ping` run from the package, which bundles the binary and the desktop entry and runs on a recent Linux distribution without installing anything.*

## Technical notes

<details>
<summary>Build from source</summary>

You need a Rust toolchain with the 2021 edition and the runtime libraries listed under [Linux requirements](#linux-requirements).

```bash
cd rust && cargo build --release
```

The binary is `rust/target/release/pingnoo-renew`. Run it without arguments for the GUI; `--ping` and `--traceroute` run headless. Direct dependencies are few: `eframe` 0.38 with the `glow` backend, `egui_plot` 0.39, `libc`, `regex`, `serde` and `serde_json`, plus `ureq` 2 (rustls) for the HTTP/HTTPS probe, `rfd` 0.18 for the save dialog and `png` 0.18 for export.

</details>

<details>
<summary>Test</summary>

```bash
cd rust && cargo test
cd rust && cargo clippy --all-targets -- -D warnings
```

Unit tests cover the engine, settings, masking, reports and the chart buckets with simulated probes. `rust/tests/loopback.rs` opens a real ICMP socket on loopback and skips itself when no socket is available: a green suite does not prove that ICMP works on your machine.

</details>

<details>
<summary>Packaging the AppImage</summary>

```bash
bash rust/packaging/appimage.sh
```

The script rebuilds the release binary, fills a fresh AppDir with binary, `.desktop` file and icon, and packs it with a pinned `appimagetool` whose checksum is verified on every run. The tool is downloaded on the first run, so it needs network access once. The result is `pingnoo-renew-x86_64.AppImage` in the repository root.

</details>

<details>
<summary>How the ping socket works</summary>

Every probe is an ICMP echo request sent through an unprivileged ping socket: `socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)`. The kernel assigns the echo identifier and delivers only the replies for that socket, so no privileges are needed. `IP_RECVERR` is enabled on the socket too.

Discovery sends echo requests with TTL 1, 2, 3, … setting `IP_TTL` before each one. The router that drives the TTL to zero answers `TimeExceeded`; on a ping socket that answer does not arrive as a normal packet but as an entry in the error queue, and it still names the router that sent it. Time is measured when the reply is read, so a `TimeExceeded` from an intermediate router carries real timing just like the target's `EchoReply`.

Hops that never answer stay in the table with no address. Once discovery ends, each hop address becomes a ping target and the engine probes them in rotation at the configured interval.

</details>

<details>
<summary>CSV and session file format</summary>

The CSV has a fixed header and one row per hop, with missing values left empty:

```text
ttl,address,hostname,loss_pct,last_ms,min_ms,avg_ms,max_ms,jitter_ms
```

The session file is JSON: host, interval, `started_epoch`, and per hop TTL, address, hostname, reply and timeout counts, min/max/mean/last/jitter plus the sample series `(seconds, optional rtt)`. The session file is **not** masked: masking applies to the table, the charts, the report, the CSV, the clipboard and the web dashboard, not to the raw data on disk.

</details>

<details>
<summary>Saved settings</summary>

Preferences live in `~/.config/pingnoo-renew/settings.json` (or under `$XDG_CONFIG_HOME`), as readable JSON. They hold the theme, the interface scale (default 1.25, limited to 1.0–2.0), the interval, the six RTT, jitter and loss thresholds, the alert threshold, the masking switch, the public-IP flag, the regex list, the HTTP probe URL (`http_probe_url`, empty = off) and the DNS probe (`dns_probe`, enabled by default). Missing fields in an old file fall back to their defaults, so an upgrade never breaks the file.

</details>

<details>
<summary>Performance and smoothness choices</summary>

Each hop keeps 3600 samples, the timeline window is 600 seconds, and the lanes are drawn from buckets: samples are reduced to the number of columns actually visible before drawing, so the drawing depends on the visible columns; recomputing the buckets stays bounded by the 3600-sample cap per hop. Reverse DNS, saving and loading run on worker threads: almost all I/O is on worker threads; saving the settings on exit and copying to the clipboard happen on the UI thread. Theme and gauge animations are short and non-blocking.

</details>

<details>
<summary>Known limits</summary>

- Linux only: Windows and macOS are not supported.
- No IPv6: the ICMP socket is v4 only.
- No plugins, no map, no GeoIP.
- This rewrite is not a complete replacement for the original pingnoo.
- The session file is not masked (see above).
- The interface is Italian only; this is its English README translation, not an in-app language.

</details>

## Linux requirements

- An unprivileged ping socket: `net.ipv4.ping_group_range` must cover your user.

  ```bash
  sudo sysctl -w net.ipv4.ping_group_range="0 2147483647"
  ```

  Without it, in the GUI the session goes into an error state with the message and the attempt stops; in the CLI the program exits with code 2. There is no raw-socket fallback.
- The runtime libraries `libX11.so.6`, `libGL.so.1`, `libEGL.so.1`, `libwayland-client.so.0` and `libxkbcommon.so.0`.
- A Rust toolchain (2021 edition) only if you build from source.
- Timestamps come from the system clock: precision is what the kernel and the network allow, in the tenths-of-a-millisecond range. This is not hardware instrumentation.

## Coming soon

- AppImage only: no native Windows application; on Windows use WSL. This choice keeps the focus on a single package so it is easier to keep up to date.
- Alpine Linux port (in progress).
- Likely Android port (APK).
- Plugins
- Map and GeoIP
- Interface language: Italian and English, selectable in the settings

## License

pingnoo-renew is released under the [GNU General Public License v3.0](LICENSE), the same license as the original pingnoo. Distributed as-is, with no warranty.

## Credits

This unofficial version starts from [pingnoo](https://github.com/nedrysoft/pingnoo) and is not affiliated with or endorsed by the original project. Thanks to Nedrysoft and Adrian Carpenter, who created and maintained pingnoo, and to everyone who contributed to it: the rewrite starts from that work and from those ideas about what a traceroute analyser should show.

## Bug reports

To report bugs: [4lbis@linuxmail.com](mailto:4lbis@linuxmail.com)

IRC channel: **#tuxlab.site** • **Libera.Chat**

<p align="center">
  <img src="docs/icon.png" alt="pingnoo-renew" width="180">
</p>

If you like the project, give it a star on GitHub: [reverseloop-dev/rust-pingnoo-renew](https://github.com/reverseloop-dev/rust-pingnoo-renew).

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="40" alt="Rustyard"></a><br>
  <strong>pingnoo-renew is in the <a href="https://rustyard.store/apps/pingnoo-renew/">Rustyard Software Center</a></strong>: keep it up to date from there.
</p>
