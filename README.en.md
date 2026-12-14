<h1 align="center">The REAL speed of your connection is the speed of its slowest point</h1>

<p align="center"><em>Check every hop along the path with pingnoo-renew to find the bottleneck and understand what to do about it.</em></p>

<p align="center"><img src="docs/logo.svg" width="720" alt="pingnoo-renew"></p>

<p align="center">
  <img src="https://img.shields.io/badge/license-GPLv3-blue.svg" alt="GPLv3 license">
  <img src="https://img.shields.io/badge/Rust-2021-orange.svg" alt="Rust 2021">
  <img src="https://img.shields.io/badge/Linux-only-2e8b57.svg" alt="Linux only">
  <img src="https://img.shields.io/badge/AppImage-x86__64-8a2be2.svg" alt="AppImage x86_64">
</p>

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

This project rises from the ashes of [pingnoo](https://github.com/nedrysoft/pingnoo), Nedrysoft's traceroute analyser that is no longer maintained. It is not just a fork: it is an attempt to bring it back to life.

Until now I have always built my tools from scratch. But I missed pingnoo: it helped me many times to find the bottleneck of a connection, even a home one, and when I saw the project had stalled I decided to pick it up again.

I missed this tool. It helped me many times to solve slowness problems: to tell whether the slowdown came from the Wi-Fi network, from the provider's line or from the remote server, and to see at a glance where the bottleneck was.

The goal was twofold: restart the project with new features and a more modern look. Since I was at it, with the help of AI I rewrote the whole thing in Rust, to make it faster and easier to maintain.

I hope you like it. As usual, if you have advice or fixes, open a pull request.

## The window, section by section

### Command bar

<img src="docs/screenshots/menu.png" alt="command bar">

*The command bar: on the left the name and the Host and Intervallo fields, then 1 Start/Pause, 2 Mask (toggles host masking), 3 Export, 4 Settings, 5 the `written by reverseloop-dev` signature, 6 the current theme name and the sun/moon toggle. The status line runs under the bar.*

### Session tabs

<img src="docs/screenshots/tabs.png" alt="session tabs">

*Several sessions side by side: 1 the active tab, with its `×` close button inside the tab, 2 the second session tab, 3 the `+` that opens a new session.*

### Hop table

<img src="docs/screenshots/hops.png" alt="hop table">

*One row per TTL with address, hostname, loss, last/min/mean/max RTT and jitter: RTT and jitter in milliseconds, loss in percent. 1 the selected row, tinted across its full width with an accent bar on the left, 2 the target row in alarm, with a red tint and a red bar, 3 the jitter column.*

### RTT lanes

| Dark | Yellow |
|---|---|
| <img src="docs/screenshots/lanes-dark.png" alt="RTT lanes, dark theme"> | <img src="docs/screenshots/lanes-yellow.png" alt="RTT lanes, yellow theme"> |

*One lane per hop, one sample per column: 1 green = low RTT, 2 yellow = medium RTT, 3 red = spike above the high threshold, 4 the smaller cross of a lost packet. The time axis runs under the lanes from `-600 s` to `0 s`.*

### Threshold legend

<img src="docs/screenshots/legend.png" alt="threshold legend">

*The legend repeats the limits in use: 1 green under 30 ms, 2 yellow under 100 ms, 3 red from 100 ms up, 4 the cross for lost packets. The same thresholds are edited in Settings.*

### Jitter lanes

<img src="docs/screenshots/jitter-lanes.png" alt="jitter lanes">

*Like the RTT lanes, but for the variation between samples: 1 a cell of high jitter, 2 a cell of low jitter, 3 the block's legend with the jitter thresholds, 10 ms and 30 ms.*

### RTT bars per hop

<img src="docs/screenshots/bars.png" alt="RTT bars per hop">

*Distribution at a glance: 1 the bar spans min to max, 2 the marker in the middle is the mean.*

### Detail line

| Wavy | Corners |
|---|---|
| <img src="docs/screenshots/detail-wavy.png" alt="wavy detail line"> | <img src="docs/screenshots/detail-corners.png" alt="cornered detail line"> |

*The same hop drawn two ways: 1 the legend above the chart, 2 the x axis limited to the window and labelled in `s`, 3 the y axis labelled in `ms`, 4 the red cross of a timeout. The arrow points at the same spike, rounded in the wavy version and broken into straight segments in the cornered one. The style is picked from the Ondulata/Spigoli selector next to the detail line.*

<img src="docs/screenshots/detail-pair.png" alt="both detail line renderings side by side">

*Both renderings side by side, from the same instant: 1 wavy, 2 corners, with the same spike in the same place.*

### Gauges

| Loss | Mean RTT | Jitter |
|---|---|---|
| <img src="docs/screenshots/gauge-loss.png" alt="loss gauge"> | <img src="docs/screenshots/gauge-rtt.png" alt="RTT gauge"> | <img src="docs/screenshots/gauge-jitter.png" alt="jitter gauge"> |

*One gauge per metric: 1 green band, 2 yellow band, 3 red band, 4 the tick that marks the value, with the number in the middle, 5 the label with unit, 6 min and max at the sides of the scale. The three bands are always visible, the part beyond the value is dimmed and there is no blue arc.*

<img src="docs/screenshots/gauges-yellow.png" alt="all three gauges, yellow theme">

*The three gauges side by side in the light theme, in the order they appear: loss, mean RTT and jitter with the same green/yellow/red bands.*

<img src="docs/screenshots/gauges-good.png" alt="all three gauges in the green band">

*The three gauges with every value in the green band: 1 loss, 2 mean RTT, 3 jitter, each with its value tick inside the green band.*

### Timeline and mini-map

<img src="docs/screenshots/timeline.png" alt="timeline and mini-map">

*1 the slider scrolls the last 600 seconds of the session, 2 the mini-map shows the whole session and the active window, 3 the Live button jumps back to real time; a click on the mini-map jumps to that point.*

### Route discovery

<img src="docs/screenshots/discovery.png" alt="route discovery in progress">

*During discovery the table fills one hop at a time: 1 the progress bar, a thin strip under the text that does not cover the caption; when it ends, every hop that answers becomes a ping target and the charts start moving.*

### When something goes wrong

<img src="docs/screenshots/error-state.png" alt="session in error after a failed resolution">

*A failed resolution: 1 the session flagged as an error, 2 the message in the status line. The window stays open and the host can be fixed.*

## Masking hosts

<img src="docs/screenshots/masking.png" alt="table with masking on">

*With masking on: 1 public IPs replaced by `***`, 2 hostnames masked, 3 private addresses still visible.*

Two rules combine: a list of user-supplied regular expressions and automatic detection of public IPs (anything that is not private, loopback, link-local, CGNAT or `0.0.0.0/8`). Masking covers the table, the charts, the report, the CSV and the clipboard.

<img src="docs/screenshots/settings.png" alt="settings window">

*The Settings window: 1 the Interface scale slider (default 1.25, from 1.0 to 2.0), 2 the thresholds; theme, interval and masking live in the same window.*

<img src="docs/screenshots/settings-invalid.png" alt="settings with an invalid regex">

*With an invalid regex: 1 the regex field, 2 the list of discarded regexes, which reports them instead of applying them.*

## Report, export and saved sessions

<img src="docs/screenshots/export.png" alt="export panel">

*The Export panel: CSV report, copy of the text report to the clipboard, save the session as JSON and reload a saved session; the path in the field is generic. A reloaded session opens read-only, but the timeline and charts stay navigable.*

## Command line

<img src="docs/screenshots/cli.png" alt="command line output">

*The two headless modes: `--traceroute <host>` lists the hops with TTL, address and reply code, with `--max-hops` and `--timeout-ms`; `--ping <host>` measures a single hop and prints its timings, with `--ttl`, `--count` and `--interval-ms` available. The `--exit-after <seconds>` flag closes the GUI by itself.*

```bash
pingnoo-renew --traceroute example.com --max-hops 20
pingnoo-renew --ping example.com --count 10 --interval-ms 500
```

## AppImage

<img src="docs/screenshots/appimage.png" alt="AppImage running">

*The AppImage running: the window opened from the package, which bundles the binary and the desktop entry and runs on a recent Linux distribution without installing anything, CLI included.*

## Technical notes

<details>
<summary>Build from source</summary>

You need a Rust toolchain with the 2021 edition and the runtime libraries listed under [Linux requirements](#linux-requirements).

```bash
cd rust && cargo build --release
```

The binary is `rust/target/release/pingnoo-renew`. Run it without arguments for the GUI; `--ping` and `--traceroute` run headless. Direct dependencies are few: `eframe` 0.38 with the `glow` backend, `egui_plot` 0.39, `libc`, plus `regex`, `serde` and `serde_json` added in this phase.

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

The session file is JSON: host, interval, `started_epoch`, and per hop TTL, address, hostname, reply and timeout counts, min/max/mean/last/jitter plus the sample series `(seconds, optional rtt)`. The session file is **not** masked: masking applies to the table, the charts, the report, the CSV and the clipboard, not to the raw data on disk.

</details>

<details>
<summary>Saved settings</summary>

Preferences live in `~/.config/pingnoo-renew/settings.json` (or under `$XDG_CONFIG_HOME`), as readable JSON. They hold the theme, the interface scale (default 1.25, limited to 1.0–2.0), the interval, the six RTT, jitter and loss thresholds, the alert threshold, the masking switch, the public-IP flag and the regex list. Missing fields in an old file fall back to their defaults, so an upgrade never breaks the file.

</details>

<details>
<summary>Performance and smoothness choices</summary>

Each hop keeps 3600 samples, the timeline window is 600 seconds, and the lanes are drawn from buckets: samples are reduced to the number of columns actually visible before drawing, so the drawing depends on the visible columns; recomputing the buckets stays bounded by the 3600-sample cap per hop. Reverse DNS, saving and loading run on worker threads: the UI thread does no I/O. Theme and gauge animations are short and non-blocking.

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

- Windows application
- Plugins
- Map and GeoIP
- Interface language: Italian and English, selectable in the settings

## License

pingnoo-renew is released under the [GNU General Public License v3.0](LICENSE), the same license as the original pingnoo. Distributed as-is, with no warranty.

## Credits

This unofficial version starts from [pingnoo](https://github.com/nedrysoft/pingnoo) and is not affiliated with or endorsed by the original project. Thanks to Nedrysoft and Adrian Carpenter, who created and maintained pingnoo, and to everyone who contributed to it: the rewrite starts from that work and from those ideas about what a traceroute analyser should show.
