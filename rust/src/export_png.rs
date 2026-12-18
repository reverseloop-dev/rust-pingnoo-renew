//! PNG chart export helpers: chart selection, UTC timestamps and windowed stats.

use crate::i18n::Lang;
use crate::model::HopData;
use eframe::egui;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChartKind {
    Rtt,
    Jitter,
    Bars,
    Detail,
    Gauges,
    Timeline,
}

impl ChartKind {
    pub const ALL: [ChartKind; 6] = [
        ChartKind::Rtt,
        ChartKind::Jitter,
        ChartKind::Bars,
        ChartKind::Detail,
        ChartKind::Gauges,
        ChartKind::Timeline,
    ];

    pub fn label(self) -> &'static str {
        self.label_for(Lang::It)
    }

    pub fn label_for(self, lang: Lang) -> &'static str {
        match self {
            ChartKind::Rtt => lang.tr("Corsie RTT"),
            ChartKind::Jitter => lang.tr("Corsie jitter"),
            ChartKind::Bars => lang.tr("Barre RTT"),
            ChartKind::Detail => lang.tr("Linea di dettaglio"),
            ChartKind::Gauges => lang.tr("Gauge"),
            ChartKind::Timeline => lang.tr("Timeline"),
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            ChartKind::Rtt => "rtt.png",
            ChartKind::Jitter => "jitter.png",
            ChartKind::Bars => "barre.png",
            ChartKind::Detail => "dettaglio.png",
            ChartKind::Gauges => "gauge.png",
            ChartKind::Timeline => "timeline.png",
        }
    }
}

/// Formats `epoch_secs` as UTC `"YYYY-MM-DD HH:MM:SS"`.
pub fn format_utc(epoch_secs: u64) -> String {
    let days = epoch_secs / 86_400;
    let secs = epoch_secs % 86_400;
    // Civil-from-days (Howard Hinnant), shifted to March-based year.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + u64::from(m <= 2);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        m,
        d,
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// Per hop: `Some((min_s, avg_s, max_s))` over samples in `range` with an RTT.
pub fn windowed_bar_stats(hops: &[HopData], range: (f64, f64)) -> Vec<Option<(f64, f64, f64)>> {
    hops.iter()
        .map(|hop| {
            let mut count = 0u64;
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            let mut sum = 0.0;
            for s in &hop.samples {
                if s.t < range.0 || s.t >= range.1 {
                    continue;
                }
                let Some(rtt) = s.rtt else { continue };
                count += 1;
                min = min.min(rtt);
                max = max.max(rtt);
                sum += rtt;
            }
            (count > 0).then(|| (min, sum / count as f64, max))
        })
        .collect()
}

/// `(loss_pct, avg_ms, jitter_ms)` over samples in `range`.
pub fn windowed_gauge_stats(hop: &HopData, range: (f64, f64)) -> (f64, f64, f64) {
    let mut total = 0u64;
    let mut lost = 0u64;
    let mut count = 0u64;
    let mut sum = 0.0;
    let mut prev: Option<f64> = None;
    let mut jitter_sum = 0.0;
    let mut jitter_count = 0u64;
    for s in &hop.samples {
        if s.t < range.0 || s.t >= range.1 {
            continue;
        }
        total += 1;
        match s.rtt {
            Some(rtt) => {
                count += 1;
                sum += rtt;
                if let Some(p) = prev {
                    jitter_sum += (rtt - p).abs();
                    jitter_count += 1;
                }
                prev = Some(rtt);
            }
            None => lost += 1,
        }
    }
    let loss = if total == 0 {
        0.0
    } else {
        100.0 * lost as f64 / total as f64
    };
    let avg = if count == 0 {
        -1.0
    } else {
        sum / count as f64 * 1000.0
    };
    let jitter = if jitter_count == 0 {
        0.0
    } else {
        jitter_sum / jitter_count as f64 * 1000.0
    };
    (loss, avg, jitter)
}

/// Scrive `image` come PNG RGBA8 (8 bit per canale) su `path`.
pub fn write_png(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    let [width, height] = image.resolution();
    let mut encoder = png::Encoder::new(std::fs::File::create(path)?, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer
        .write_image_data(image.as_raw())
        .map_err(std::io::Error::other)?;
    writer.finish().map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_kind_labels_and_filenames_are_italian() {
        assert_eq!(ChartKind::ALL.len(), 6);
        let expected = [
            ("Corsie RTT", "rtt.png"),
            ("Corsie jitter", "jitter.png"),
            ("Barre RTT", "barre.png"),
            ("Linea di dettaglio", "dettaglio.png"),
            ("Gauge", "gauge.png"),
            ("Timeline", "timeline.png"),
        ];
        for (kind, (label, file)) in ChartKind::ALL.iter().zip(expected) {
            assert_eq!(kind.label(), label);
            assert_eq!(kind.file_name(), file);
        }
    }

    #[test]
    fn chart_kind_labels_follow_language() {
        assert_eq!(ChartKind::Rtt.label_for(Lang::En), "RTT lanes");
        assert_eq!(ChartKind::Bars.label_for(Lang::En), "RTT bars");
        assert_eq!(ChartKind::Detail.label_for(Lang::En), "Detail line");
        assert_eq!(ChartKind::Timeline.label_for(Lang::En), "Timeline");
        assert_eq!(ChartKind::Rtt.label_for(Lang::It), "Corsie RTT");
    }

    #[test]
    fn format_utc_renders_date_and_time() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00");
        assert_eq!(format_utc(1_767_225_600), "2026-01-01 00:00:00");
        assert_eq!(format_utc(1_767_225_600 + 3661), "2026-01-01 01:01:01");
    }

    #[test]
    fn windowed_bar_stats_empty_range_returns_none() {
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(0.1));
        let stats = windowed_bar_stats(&[hop], (10.0, 20.0));
        assert_eq!(stats, vec![None]);
    }

    #[test]
    fn windowed_gauge_stats_empty_hop_returns_sentinels() {
        let hop = HopData::new(1, None);
        assert_eq!(windowed_gauge_stats(&hop, (0.0, 10.0)), (0.0, -1.0, 0.0));
    }

    #[test]
    fn windowed_stats_respect_the_range() {
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(1.0));
        hop.record(1.0, Some(2.0));
        hop.record(2.0, Some(3.0));
        hop.record(3.0, Some(4.0));
        assert_eq!(
            windowed_bar_stats(std::slice::from_ref(&hop), (1.0, 3.0))[0],
            Some((2.0, 2.5, 3.0))
        );
    }

    #[test]
    fn windowed_gauge_stats_computes_loss_avg_jitter() {
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(0.1));
        hop.record(1.0, Some(0.2));
        hop.record(2.0, None);
        hop.record(3.0, Some(0.4));
        let (loss, avg_ms, jitter_ms) = windowed_gauge_stats(&hop, (0.0, 5.0));
        assert!((loss - 25.0).abs() < 1e-6, "{loss}");
        assert!((avg_ms - 700.0 / 3.0).abs() < 1e-6, "{avg_ms}");
        assert!((jitter_ms - 150.0).abs() < 1e-6, "{jitter_ms}");
    }

    #[test]
    fn png_roundtrip_writes_readable_file() {
        let mut pixels = vec![egui::Color32::BLACK; 12];
        pixels[0] = egui::Color32::from_rgb(255, 0, 0);
        let img = egui::ColorImage::new([4, 3], pixels);
        let path = std::env::temp_dir().join("opencode-test-png-roundtrip.png");
        write_png(&path, &img).unwrap();
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.width, 4);
        assert_eq!(info.height, 3);
        assert_eq!(&buf[0..4], &[255, 0, 0, 255]);
        assert_eq!(&buf[4..8], &[0, 0, 0, 255]);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn png_write_to_missing_dir_fails() {
        let img = egui::ColorImage::filled([4, 3], egui::Color32::BLACK);
        assert!(write_png(
            std::path::Path::new("/tmp/opencode/questa-cartella-non-esiste-xyz/out.png"),
            &img
        )
        .is_err());
    }
}
