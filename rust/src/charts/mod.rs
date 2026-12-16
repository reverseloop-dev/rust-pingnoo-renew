//! Grafici: bucketing dei campioni, soglie e scala cromatica comuni.

use std::collections::VecDeque;

use eframe::egui::Color32;

use crate::model::Sample;
use crate::settings::Settings;
use crate::theme::Palette;

pub mod bars;
pub mod detail;
pub mod gauge;
pub mod lanes;
pub mod minimap;
pub mod path3d;
pub mod pong;

/// Picco RTT di una colonna temporale; `lost` se contiene almeno un timeout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bucket {
    pub t: f64,
    pub min_ms: f64,
    pub max_ms: f64,
    pub lost: bool,
}

/// Soglie in ms e percentuale, derivate da `Settings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    pub rtt_warn: f64,
    pub rtt_bad: f64,
    pub jitter_warn: f64,
    pub jitter_bad: f64,
    pub loss_warn: f64,
    pub loss_bad: f64,
}

impl From<&Settings> for Thresholds {
    fn from(s: &Settings) -> Self {
        let defaults = Settings::default();
        let (rtt_warn, rtt_bad) = ordered_pair(
            s.rtt_warn_ms,
            s.rtt_bad_ms,
            defaults.rtt_warn_ms,
            defaults.rtt_bad_ms,
        );
        let (jitter_warn, jitter_bad) = ordered_pair(
            s.jitter_warn_ms,
            s.jitter_bad_ms,
            defaults.jitter_warn_ms,
            defaults.jitter_bad_ms,
        );
        let (loss_warn, loss_bad) = ordered_pair(
            s.loss_warn_pct,
            s.loss_bad_pct,
            defaults.loss_warn_pct,
            defaults.loss_bad_pct,
        );
        Self {
            rtt_warn,
            rtt_bad,
            jitter_warn,
            jitter_bad,
            loss_warn,
            loss_bad,
        }
    }
}

/// Scarta i valori non finiti o negativi e ordina `warn ≤ bad`.
fn ordered_pair(warn: f64, bad: f64, warn_default: f64, bad_default: f64) -> (f64, f64) {
    let valid_or = |value: f64, default: f64| {
        if value.is_finite() && value >= 0.0 {
            value
        } else {
            default
        }
    };
    let warn = valid_or(warn, warn_default);
    let bad = valid_or(bad, bad_default);
    (warn.min(bad), warn.max(bad))
}

/// Metrica mostrata dalle corsie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Rtt,
    Jitter,
}

/// Divide i campioni in `cols` colonne su `[t0, t1]`; `None` = colonna vuota.
pub fn bucketize(samples: &VecDeque<Sample>, t0: f64, t1: f64, cols: usize) -> Vec<Option<Bucket>> {
    bucketize_ms(
        samples.iter().map(|s| (s.t, s.rtt.map(|rtt| rtt * 1000.0))),
        t0,
        t1,
        cols,
    )
}

/// Bucketizza RTT o jitter; il jitter è già in ms.
pub fn bucketize_metric(
    samples: &VecDeque<Sample>,
    t0: f64,
    t1: f64,
    cols: usize,
    metric: Metric,
) -> Vec<Option<Bucket>> {
    match metric {
        Metric::Rtt => bucketize(samples, t0, t1, cols),
        Metric::Jitter => bucketize_ms(jitter_series(samples).into_iter(), t0, t1, cols),
    }
}

/// Jitter assoluto in ms per ogni campione dopo il primo; `None` ai timeout.
pub fn jitter_series(samples: &VecDeque<Sample>) -> Vec<(f64, Option<f64>)> {
    let mut out = Vec::with_capacity(samples.len().saturating_sub(1));
    let mut prev: Option<f64> = None;
    for (i, sample) in samples.iter().enumerate() {
        if i == 0 {
            prev = sample.rtt;
            continue;
        }
        let jitter = match (prev, sample.rtt) {
            (Some(a), Some(b)) => Some((b - a).abs() * 1000.0),
            _ => None,
        };
        out.push((sample.t, jitter));
        // Un timeout non azzera la catena: il precedente valido resta.
        if sample.rtt.is_some() {
            prev = sample.rtt;
        }
    }
    out
}

fn bucketize_ms(
    samples: impl Iterator<Item = (f64, Option<f64>)>,
    t0: f64,
    t1: f64,
    cols: usize,
) -> Vec<Option<Bucket>> {
    let mut out = vec![None; cols];
    if cols == 0 || t1 <= t0 || !t0.is_finite() || !t1.is_finite() {
        return out;
    }
    // (somma t, n, min ms, max ms, timeout).
    let mut acc = vec![(0.0, 0u32, f64::INFINITY, f64::NEG_INFINITY, false); cols];

    let span = t1 - t0;
    for (t, value_ms) in samples {
        if t < t0 || t > t1 {
            continue;
        }
        let idx = ((t - t0) / span * cols as f64).floor();
        let idx = idx.clamp(0.0, (cols - 1) as f64) as usize;
        let a = &mut acc[idx];
        a.0 += t;
        a.1 += 1;
        match value_ms {
            Some(value_ms) => {
                a.2 = a.2.min(value_ms);
                a.3 = a.3.max(value_ms);
            }
            None => a.4 = true,
        }
    }

    for (i, (sum_t, n, min, max, lost)) in acc.into_iter().enumerate() {
        if n == 0 {
            continue;
        }
        out[i] = Some(Bucket {
            t: sum_t / f64::from(n),
            min_ms: if min.is_finite() { min } else { -1.0 },
            max_ms: if max.is_finite() { max } else { -1.0 },
            lost,
        });
    }
    out
}

/// Verde sotto `warn`, giallo sotto `bad`, rosso oltre.
pub fn rtt_color(ms: f64, warn: f64, bad: f64, p: &Palette) -> Color32 {
    if ms < warn {
        p.ok
    } else if ms < bad {
        p.warn
    } else {
        p.bad
    }
}

/// Come `rtt_color`, per una percentuale.
pub fn pct_color(pct: f64, warn: f64, bad: f64, p: &Palette) -> Color32 {
    if pct < warn {
        p.ok
    } else if pct < bad {
        p.warn
    } else {
        p.bad
    }
}

/// Millisecondi con un decimale; `-` per i valori negativi (sentinella).
/// Il valore è già in millisecondi: chi ha i secondi deve moltiplicare per 1000.
pub fn fmt_ms(value: f64) -> String {
    if value < 0.0 {
        "-".to_owned()
    } else {
        format!("{value:.1}")
    }
}

/// Percentuale con un decimale; `-` per i valori negativi (sentinella).
/// Il valore è già in percentuale (0..=100).
pub fn fmt_pct(value: f64) -> String {
    if value < 0.0 {
        "-".to_owned()
    } else {
        format!("{value:.1}%")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::model::HopData;

    fn sample(t: f64, rtt: Option<f64>) -> Sample {
        Sample { t, rtt }
    }

    fn assert_jitter(entry: (f64, Option<f64>), t: f64, value: Option<f64>) {
        assert_eq!(entry.0, t);
        match (entry.1, value) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-9, "{a} != {b}"),
            (a, b) => assert_eq!(a, b),
        }
    }

    #[test]
    fn jitter_series_computes_absolute_deltas() {
        let mut samples = VecDeque::new();
        samples.push_back(sample(0.0, Some(0.010)));
        samples.push_back(sample(1.0, Some(0.020)));
        samples.push_back(sample(2.0, Some(0.015)));
        let jitter = jitter_series(&samples);
        assert_eq!(jitter.len(), 2);
        assert_jitter(jitter[0], 1.0, Some(10.0));
        assert_jitter(jitter[1], 2.0, Some(5.0));
    }

    #[test]
    fn jitter_series_breaks_on_timeout() {
        let mut samples = VecDeque::new();
        samples.push_back(sample(0.0, Some(0.010)));
        samples.push_back(sample(1.0, Some(0.020)));
        samples.push_back(sample(2.0, None));
        samples.push_back(sample(3.0, Some(0.015)));
        let jitter = jitter_series(&samples);
        assert_eq!(jitter.len(), 3);
        assert_jitter(jitter[0], 1.0, Some(10.0));
        assert_jitter(jitter[1], 2.0, None);
        assert_jitter(jitter[2], 3.0, Some(5.0));
    }

    #[test]
    fn bucketize_metric_rtt_matches_bucketize() {
        let mut samples = VecDeque::new();
        for i in 0..50 {
            samples.push_back(sample(
                f64::from(i) * 0.1,
                Some(0.010 + f64::from(i) * 0.001),
            ));
        }
        samples.push_back(sample(2.5, None));
        let rtt = bucketize(&samples, 0.0, 5.0, 12);
        let metric = bucketize_metric(&samples, 0.0, 5.0, 12, Metric::Rtt);
        assert_eq!(metric, rtt);
    }

    #[test]
    fn bucket_keeps_the_peak() {
        let mut samples = VecDeque::new();
        for i in 0..100 {
            samples.push_back(sample(f64::from(i) * 0.01, Some(0.010)));
        }
        samples.push_back(sample(0.5, Some(0.900)));
        let cols = bucketize(&samples, 0.0, 1.0, 10);
        let peak = cols[5].expect("bucket del picco");
        assert_eq!(peak.max_ms, 900.0);
        for (i, bucket) in cols.iter().enumerate().filter(|(i, _)| *i != 5) {
            let bucket = bucket.expect("colonna piena");
            assert_eq!(bucket.max_ms, 10.0, "colonna {i}");
        }
    }

    #[test]
    fn bucket_with_timeout_is_lost() {
        let mut samples = VecDeque::new();
        samples.push_back(sample(0.15, None));
        samples.push_back(sample(0.16, Some(0.020)));
        let cols = bucketize(&samples, 0.0, 1.0, 10);
        let b = cols[1].expect("bucket");
        assert!(b.lost);
        assert_eq!(b.max_ms, 20.0);
    }

    #[test]
    fn bucket_outside_window_is_dropped() {
        let mut samples = VecDeque::new();
        samples.push_back(sample(-1.0, Some(0.010)));
        samples.push_back(sample(5.0, Some(0.010)));
        let cols = bucketize(&samples, 0.0, 1.0, 10);
        assert!(cols.iter().all(Option::is_none));
    }

    #[test]
    fn bucketize_64x3600_is_bounded() {
        let hops: Vec<HopData> = (0..64)
            .map(|ttl| {
                let mut hop = HopData::new(ttl, None);
                for i in 0..3600 {
                    hop.record(f64::from(i), Some(0.010));
                }
                hop
            })
            .collect();
        let start = Instant::now();
        let total: usize = hops
            .iter()
            .map(|h| bucketize(&h.samples, 0.0, 3600.0, 200).len())
            .sum();
        assert_eq!(total, 64 * 200);
        assert!(start.elapsed().as_millis() < 250, "{:?}", start.elapsed());

        let start_jitter = Instant::now();
        let total_jitter: usize = hops
            .iter()
            .map(|h| bucketize_metric(&h.samples, 0.0, 3600.0, 200, Metric::Jitter).len())
            .sum();
        assert_eq!(total_jitter, 64 * 200);
        assert!(
            start_jitter.elapsed().as_millis() < 250,
            "{:?}",
            start_jitter.elapsed()
        );
    }

    #[test]
    fn scale_colors_follow_thresholds() {
        let p = Palette::dark();
        assert_eq!(rtt_color(10.0, 30.0, 100.0, &p), p.ok);
        assert_eq!(rtt_color(50.0, 30.0, 100.0, &p), p.warn);
        assert_eq!(rtt_color(150.0, 30.0, 100.0, &p), p.bad);
        assert_eq!(rtt_color(30.0, 30.0, 100.0, &p), p.warn);
        assert_eq!(rtt_color(100.0, 30.0, 100.0, &p), p.bad);
        assert_eq!(pct_color(1.0, 1.0, 5.0, &p), p.warn);
        assert_eq!(pct_color(5.0, 1.0, 5.0, &p), p.bad);
    }

    #[test]
    fn thresholds_order_and_sanitize_settings() {
        let inverted = Settings {
            rtt_warn_ms: 200.0,
            rtt_bad_ms: 50.0,
            ..Settings::default()
        };
        let th = Thresholds::from(&inverted);
        assert_eq!((th.rtt_warn, th.rtt_bad), (50.0, 200.0));

        let invalid = Settings {
            rtt_warn_ms: -1.0,
            rtt_bad_ms: f64::NAN,
            jitter_warn_ms: -5.0,
            jitter_bad_ms: f64::INFINITY,
            loss_warn_pct: f64::NAN,
            loss_bad_pct: -2.0,
            ..Settings::default()
        };
        let th = Thresholds::from(&invalid);
        assert_eq!((th.rtt_warn, th.rtt_bad), (30.0, 100.0));
        assert_eq!((th.jitter_warn, th.jitter_bad), (10.0, 30.0));
        assert_eq!((th.loss_warn, th.loss_bad), (1.0, 5.0));
    }
}
