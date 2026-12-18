//! Captures a screenshot of the real window, for the README.
//!
//! ```bash
//! cd rust
//! cargo run --release --example screenshot -- \
//!     --host 1.1.1.1 --selected 1 --wait 32 --size 1280x800 --out /tmp/shot.rgba
//! tail -n +2 /tmp/shot.rgba > /tmp/shot.raw
//! convert -size 1280x800 -depth 8 rgba:/tmp/shot.raw /tmp/shot.png
//! ```
//!
//! The output file starts with a `WxH` line, then the top-down RGBA bytes, so
//! `tail -n +2` drops the line: ImageMagick must see the pixels alone.
//!
//! The example exits 1 when egui never hands back the pixels or the file cannot
//! be written, so a failed capture fails the script that runs it.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use pingnoo_renew::charts::detail::LineMode;
use pingnoo_renew::theme::Theme;
use pingnoo_renew::ui::{App, Options, Section};

const USAGE: &str = "uso: screenshot [--host <host>] [--selected <n>] [--wait <secs>] [--size <WxH>] [--theme <dark|yellow>] [--scale <f32>] [--ppi <f32>] [--settings] [--mask] [--line <wavy|corners>] [--discovery <secs>] [--sessions <n>] [--export] [--png-window] [--timeline <secs>] [--settings-file <file>] [--collapse <hops|rtt|jitter|bars|gauges>] (ripetibile) [--export-path <percorso>] [--session-path <percorso>] [--png-dir <percorso>] [--export-png <dir>] [--snapshot-html <percorso>] --out <file>";

/// How long to wait for the pixels after asking egui for them before giving up.
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(10);

/// Upper bound for `--wait`: a capture that waits longer than an hour is a typo.
const MAX_WAIT: Duration = Duration::from_secs(3600);

/// Upper bound for `--sessions`: every session is a full traceroute, more would exhaust memory.
const MAX_SESSIONS: usize = 16;

struct Args {
    host: String,
    selected: usize,
    wait: Duration,
    size: (f32, f32),
    theme: Option<Theme>,
    out: PathBuf,
    settings: bool,
    mask: bool,
    line: Option<LineMode>,
    discovery: Option<u64>,
    sessions: usize,
    export: bool,
    png_window: bool,
    timeline: Option<f64>,
    settings_file: Option<PathBuf>,
    collapse: Vec<Section>,
    export_path: Option<String>,
    session_path: Option<String>,
    png_dir: Option<String>,
    scale: f32,
    ppi: f32,
    export_png: Option<PathBuf>,
    snapshot_html: Option<PathBuf>,
}

fn snapshot_html(path: &PathBuf) -> Result<(), String> {
    use pingnoo_renew::web::{ExtraSeriesRow, HopRow, SampleRow, Snapshot};
    let snapshot = Snapshot {
        host: "1.1.1.1".into(),
        running: true,
        interval: "1s".into(),
        status: "attivo".into(),
        theme: "dark",
        lang: pingnoo_renew::i18n::Lang::It,
        hops: vec![
            HopRow {
                ttl: 1,
                addr: "192.168.1.1".into(),
                hostname: "gateway".into(),
                loss_pct: 0.0,
                last_ms: 1.2,
                min_ms: 1.0,
                avg_ms: 1.3,
                max_ms: 2.0,
                jitter_ms: 0.2,
            },
            HopRow {
                ttl: 2,
                addr: "1.1.1.1".into(),
                hostname: "one.one.one.one".into(),
                loss_pct: 0.0,
                last_ms: 24.5,
                min_ms: 22.0,
                avg_ms: 24.5,
                max_ms: 31.0,
                jitter_ms: 1.8,
            },
        ],
        loss_pct: 0.0,
        rtt_avg_ms: 24.5,
        jitter_ms: 1.8,
        samples: [23.0, 24.0, 25.0, 24.5, -1.0]
            .into_iter()
            .enumerate()
            .map(|(i, rtt_ms)| SampleRow {
                t: i as f64,
                rtt_ms,
            })
            .collect(),
        selected: "ttl=2 · 1.1.1.1".into(),
        extras: vec![
            ExtraSeriesRow {
                kind: "http".into(),
                label: "HTTP".into(),
                target: "example.com".into(),
                value_ms: 42.0,
                samples: [40.0, 44.0, 41.5, -1.0, 43.0]
                    .into_iter()
                    .enumerate()
                    .map(|(i, rtt_ms)| SampleRow {
                        t: i as f64,
                        rtt_ms,
                    })
                    .collect(),
            },
            ExtraSeriesRow {
                kind: "dns".into(),
                label: "DNS".into(),
                target: "example.com".into(),
                value_ms: 12.5,
                samples: [12.0, 13.0, 12.5, 11.5, 12.8]
                    .into_iter()
                    .enumerate()
                    .map(|(i, rtt_ms)| SampleRow {
                        t: i as f64,
                        rtt_ms,
                    })
                    .collect(),
            },
        ],
        path_mtu: Some(1500),
    };
    let json = serde_json::to_string(&snapshot).map_err(|e| format!("serializza snapshot: {e}"))?;
    std::fs::write(path, pingnoo_renew::web::offline_page(&json))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> eframe::Result<()> {
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            std::process::exit(2);
        }
    };

    if let Some(path) = &args.snapshot_html {
        return match snapshot_html(path) {
            Ok(()) => {
                println!("snapshot html scritto");
                Ok(())
            }
            Err(e) => {
                eprintln!("screenshot: {e}");
                std::process::exit(1);
            }
        };
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(egui::vec2(args.size.0 * args.ppi, args.size.1 * args.ppi)),
        ..Default::default()
    };
    // A stalled compositor stops frames, so an in-frame deadline would never run.
    let done = Arc::new(AtomicBool::new(false));
    // `--wait` is capped, but the sum must never panic.
    let Some(deadline) = args.wait.checked_add(SCREENSHOT_TIMEOUT) else {
        eprintln!("screenshot: --wait troppo grande");
        std::process::exit(2);
    };
    {
        let done = Arc::clone(&done);
        std::thread::spawn(move || {
            std::thread::sleep(deadline);
            if !done.load(Ordering::SeqCst) {
                eprintln!("screenshot: nessun file scritto entro {deadline:?}, esco");
                std::process::exit(1);
            }
        });
    }
    let capture = Capture {
        inner: App::new(Options {
            host: Some(args.host),
            autostart: true,
            selected: args.selected,
            size: args.size,
            // The wrapper closes the window once the pixels are on disk.
            exit_after: None,
            theme: args.theme,
            settings: None,
            open_settings: args.settings,
            open_export: args.export,
            open_png_export: args.png_window,
            mask: args.mask,
            line_mode: args.line,
            sessions: args.sessions,
            timeline_back: args.timeline,
            discovery_after: args.discovery.map(Duration::from_secs),
            settings_file: args.settings_file,
            collapse: args.collapse,
            export_path: args.export_path,
            session_path: args.session_path,
            png_dir: args.png_dir,
            ui_scale: args.scale,
            ppi: args.ppi,
        }),
        wait: args.wait,
        out: args.out,
        opened: None,
        asked: false,
        done,
        shot: Arc::new(Mutex::new(None)),
        export_png: args.export_png,
        export_started: false,
        export_finished: false,
    };
    eframe::run_native(
        "pingnoo-renew",
        native_options,
        Box::new(|_cc| Ok(Box::new(capture))),
    )
}

/// Wraps the real app and asks egui for its pixels once the run has settled.
struct Capture {
    inner: App,
    wait: Duration,
    out: PathBuf,
    /// First frame's instant: the wait is measured from here, not from `main`.
    opened: Option<Instant>,
    asked: bool,
    /// Set once the pixels are on disk, so the watchdog thread stays quiet.
    done: Arc<AtomicBool>,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    export_png: Option<PathBuf>,
    export_started: bool,
    export_finished: bool,
}

impl eframe::App for Capture {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.inner.ui(ui, frame);

        let opened = *self.opened.get_or_insert_with(Instant::now);
        if let Some(dir) = &self.export_png {
            if !self.export_started && opened.elapsed() >= self.wait {
                self.export_started = self.inner.start_png_export(dir.clone());
            }
            if self.export_started && !self.export_finished && !self.inner.png_export_running() {
                self.export_finished = true;
                self.done.store(true, Ordering::SeqCst);
                println!("export png completato");
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
            return;
        }
        if !self.asked && opened.elapsed() >= self.wait {
            self.asked = true;
            let shot = Arc::clone(&self.shot);
            let ctx = ui.ctx().clone();
            // The callback runs after this frame is painted; the next frame finds the image.
            ui.ctx().request_screenshot(move |image| {
                *shot.lock().unwrap() = Some(image);
                ctx.request_repaint();
            });
        }

        let image = self.shot.lock().unwrap().take();
        if let Some(image) = image {
            match write_rgba(&self.out, &image) {
                Ok(size) => {
                    self.done.store(true, Ordering::SeqCst);
                    println!("{size}");
                }
                Err(e) => {
                    eprintln!("screenshot: {}: {e}", self.out.display());
                    std::process::exit(1);
                }
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }

        ui.ctx().request_repaint();
    }
}

/// Writes `WxH\n` followed by the top-down RGBA pixels.
fn write_rgba(path: &PathBuf, image: &egui::ColorImage) -> io::Result<String> {
    let [w, h] = image.resolution();
    let mut bytes = Vec::with_capacity(w * h * 4);
    for pixel in image.pixels() {
        bytes.extend_from_slice(&pixel.to_array());
    }
    let mut file = File::create(path)?;
    writeln!(file, "{w}x{h}")?;
    file.write_all(&bytes)?;
    Ok(format!("{w}x{h}"))
}

fn parse_args(args: impl Iterator<Item = OsString>) -> Result<Args, String> {
    let mut parsed = Args {
        host: "1.1.1.1".to_string(),
        selected: 0,
        wait: Duration::from_secs(30),
        size: (1280.0, 800.0),
        theme: None,
        out: PathBuf::new(),
        settings: false,
        mask: false,
        line: None,
        discovery: None,
        sessions: 1,
        export: false,
        png_window: false,
        timeline: None,
        settings_file: None,
        collapse: Vec::new(),
        export_path: None,
        session_path: None,
        png_dir: None,
        scale: 1.25,
        ppi: 1.0,
        export_png: None,
        snapshot_html: None,
    };
    let mut args = args.map(|arg| arg.into_string());
    while let Some(arg) = args.next() {
        let arg = arg.map_err(|arg| format!("argomento non UTF-8: {}", arg.to_string_lossy()))?;
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("{arg}: manca il valore"))?
                .map_err(|v| format!("{arg}: valore non UTF-8: {}", v.to_string_lossy()))
        };
        match arg.as_str() {
            "--host" => parsed.host = value()?,
            "--selected" => {
                parsed.selected = value()?.parse().map_err(|e| format!("--selected: {e}"))?
            }
            "--wait" => {
                let secs: u64 = value()?.parse().map_err(|e| format!("--wait: {e}"))?;
                let wait = Duration::from_secs(secs);
                if wait > MAX_WAIT {
                    return Err(format!("--wait: massimo {} secondi", MAX_WAIT.as_secs()));
                }
                parsed.wait = wait;
            }
            "--size" => {
                let text = value()?;
                let (w, h) = text
                    .split_once('x')
                    .ok_or_else(|| format!("--size: atteso WxH, trovato {text}"))?;
                let w: f32 = w.parse().map_err(|e| format!("--size: {e}"))?;
                let h: f32 = h.parse().map_err(|e| format!("--size: {e}"))?;
                if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
                    return Err(format!(
                        "--size: dimensioni positive finite, trovato {text}"
                    ));
                }
                parsed.size = (w, h);
            }
            "--theme" => {
                parsed.theme = Some(match value()?.as_str() {
                    "dark" => Theme::Dark,
                    "yellow" => Theme::Yellow,
                    other => return Err(format!("--theme: atteso dark o yellow, trovato {other}")),
                })
            }
            "--out" => parsed.out = PathBuf::from(value()?),
            "--export-png" => parsed.export_png = Some(PathBuf::from(value()?)),
            "--snapshot-html" => parsed.snapshot_html = Some(PathBuf::from(value()?)),
            "--settings" => parsed.settings = true,
            "--mask" => parsed.mask = true,
            "--export" => parsed.export = true,
            "--png-window" => parsed.png_window = true,
            "--line" => {
                parsed.line = Some(match value()?.as_str() {
                    "wavy" => LineMode::Wavy,
                    "corners" => LineMode::Corners,
                    other => return Err(format!("--line: atteso wavy o corners, trovato {other}")),
                })
            }
            "--discovery" => {
                parsed.discovery = Some(value()?.parse().map_err(|e| format!("--discovery: {e}"))?)
            }
            "--sessions" => {
                let sessions: usize = value()?.parse().map_err(|e| format!("--sessions: {e}"))?;
                if sessions > MAX_SESSIONS {
                    return Err(format!("--sessions: massimo {MAX_SESSIONS}"));
                }
                parsed.sessions = sessions;
            }
            "--timeline" => {
                parsed.timeline = Some(value()?.parse().map_err(|e| format!("--timeline: {e}"))?)
            }
            "--settings-file" => parsed.settings_file = Some(PathBuf::from(value()?)),
            "--export-path" => parsed.export_path = Some(value()?),
            "--session-path" => parsed.session_path = Some(value()?),
            "--png-dir" => parsed.png_dir = Some(value()?),
            "--collapse" => parsed.collapse.push(match value()?.as_str() {
                "hops" => Section::Hops,
                "rtt" => Section::Rtt,
                "jitter" => Section::Jitter,
                "bars" => Section::Bars,
                "gauges" => Section::Gauges,
                other => {
                    return Err(format!(
                        "--collapse: atteso hops, rtt, jitter, bars o gauges, trovato {other}"
                    ))
                }
            }),
            "--scale" => {
                let scale: f32 = value()?.parse().map_err(|e| format!("--scale: {e}"))?;
                if !scale.is_finite() || scale <= 0.0 {
                    return Err("--scale: atteso un numero positivo finito".to_string());
                }
                parsed.scale = scale;
            }
            "--ppi" => {
                let ppi: f32 = value()?.parse().map_err(|e| format!("--ppi: {e}"))?;
                if !ppi.is_finite() || ppi <= 0.0 {
                    return Err("--ppi: atteso un numero positivo finito".to_string());
                }
                parsed.ppi = ppi;
            }
            other => return Err(format!("opzione sconosciuta: {other}")),
        }
    }
    if parsed.out.as_os_str().is_empty()
        && parsed.export_png.is_none()
        && parsed.snapshot_html.is_none()
    {
        return Err("--out: obbligatorio".to_string());
    }
    // Lo scatto della scoperta avviene all'istante richiesto, non dopo `--wait`.
    if let Some(secs) = parsed.discovery {
        parsed.wait = Duration::from_secs(secs);
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `parse_args` always needs `--out`.
    fn parse(args: &[&str]) -> Result<Args, String> {
        let mut all = vec![
            OsString::from("--out"),
            OsString::from("/tmp/opencode/shot.rgba"),
        ];
        all.extend(args.iter().map(OsString::from));
        parse_args(all.into_iter())
    }

    #[test]
    fn rejects_invalid_numbers() {
        let bad = [
            ["--ppi", "0"],
            ["--ppi", "NaN"],
            ["--ppi", "-1"],
            ["--scale", "0"],
            ["--scale", "inf"],
            ["--size", "0x0"],
            ["--size", "1280x-1"],
            ["--size", "NaNx800"],
            ["--wait", "999999999"],
            ["--sessions", "100"],
        ];
        for args in bad {
            assert!(parse(&args).is_err(), "{args:?} must be rejected");
        }
    }

    #[test]
    fn parses_repeated_collapse_options() {
        let args = parse(&["--collapse", "hops", "--collapse", "gauges"]).expect("valid");
        assert_eq!(args.collapse, [Section::Hops, Section::Gauges]);
        assert!(parse(&["--collapse", "nope"]).is_err());
    }

    #[test]
    fn parses_export_paths() {
        let args = parse(&[
            "--export-path",
            "/home/tuxlab/dot/site/",
            "--session-path",
            "/home/tuxlab/dot/site/",
        ])
        .expect("valid");
        assert_eq!(args.export_path.as_deref(), Some("/home/tuxlab/dot/site/"));
        assert_eq!(args.session_path.as_deref(), Some("/home/tuxlab/dot/site/"));
        assert!(parse(&[]).expect("valid").export_path.is_none());
    }

    #[test]
    fn export_png_makes_out_optional() {
        let args = parse_args(
            ["--export-png", "/tmp/opencode/png-export"]
                .into_iter()
                .map(OsString::from),
        )
        .expect("valid");
        assert_eq!(
            args.export_png.as_deref(),
            Some(std::path::Path::new("/tmp/opencode/png-export"))
        );
        assert!(args.out.as_os_str().is_empty());
        assert!(parse_args(std::iter::empty()).is_err());
    }

    #[test]
    fn snapshot_html_makes_out_optional() {
        let args = parse_args(
            ["--snapshot-html", "/tmp/opencode/snap.html"]
                .into_iter()
                .map(OsString::from),
        )
        .expect("valid");
        assert_eq!(
            args.snapshot_html.as_deref(),
            Some(std::path::Path::new("/tmp/opencode/snap.html"))
        );
        assert!(args.out.as_os_str().is_empty());
        assert!(parse_args(std::iter::empty()).is_err());
    }

    #[test]
    fn accepts_normal_values() {
        let args = parse(&[
            "--ppi",
            "2",
            "--scale",
            "1.0",
            "--size",
            "1280x800",
            "--wait",
            "32",
            "--sessions",
            "3",
        ])
        .expect("valid arguments");
        assert_eq!(args.ppi, 2.0);
        assert_eq!(args.scale, 1.0);
        assert_eq!(args.size, (1280.0, 800.0));
        assert_eq!(args.wait, Duration::from_secs(32));
        assert_eq!(args.sessions, 3);
    }
}
