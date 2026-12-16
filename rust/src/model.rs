//! Ping results, per-hop statistics and interval parsing.

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::time::{Duration, SystemTime};

/// Outcome of a single probe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResultCode {
    Ok,
    NoReply,
    TimeExceeded,
}

/// One probe of one hop.
#[derive(Clone, PartialEq, Debug)]
pub struct PingResult {
    pub sample: u64,
    pub code: ResultCode,
    pub addr: Ipv4Addr,
    pub request_time: SystemTime,
    pub rtt: f64,
    pub ttl: u16,
    /// Seconds since the engine worker started, taken when the result is emitted.
    pub t: f64,
}

/// A point of the hop's RTT history; `t` is seconds since engine start.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sample {
    pub t: f64,
    pub rtt: Option<f64>,
}

/// History length per hop: one hour at one probe per second.
pub const MAX_SAMPLES: usize = 3600;

/// Running statistics for one TTL. `-1.0` means "no value yet".
#[derive(Clone, Debug)]
pub struct HopData {
    pub ttl: u16,
    pub addr: Option<Ipv4Addr>,
    pub hostname: Option<String>,
    /// Incremented on every `record`, to let the UI cache expensive rows.
    pub version: u64,
    pub samples: VecDeque<Sample>,
    pub replies: u64,
    pub timeouts: u64,
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub last: f64,
    pub jitter: f64,
    sum: f64,
    prev: Option<f64>,
}

impl HopData {
    pub fn new(ttl: u16, addr: Option<Ipv4Addr>) -> Self {
        Self {
            ttl,
            addr,
            hostname: None,
            version: 0,
            samples: VecDeque::new(),
            replies: 0,
            timeouts: 0,
            min: -1.0,
            max: -1.0,
            avg: -1.0,
            last: -1.0,
            jitter: -1.0,
            sum: 0.0,
            prev: None,
        }
    }

    pub fn record(&mut self, t: f64, rtt: Option<f64>) {
        self.version += 1;
        if let Some(rtt) = rtt {
            self.replies += 1;
            self.sum += rtt;
            self.avg = self.sum / self.replies as f64;
            self.min = if self.min < 0.0 {
                rtt
            } else {
                self.min.min(rtt)
            };
            self.max = if self.max < 0.0 {
                rtt
            } else {
                self.max.max(rtt)
            };
            self.last = rtt;
            self.jitter = match self.prev {
                Some(prev) => (rtt - prev).abs(),
                None => -1.0,
            };
            self.prev = Some(rtt);
        } else {
            self.timeouts += 1;
        }

        self.samples.push_back(Sample { t, rtt });
        if self.samples.len() > MAX_SAMPLES {
            self.samples.pop_front();
        }
    }

    pub fn set_hostname(&mut self, name: String) {
        self.hostname = Some(name);
    }

    pub fn packet_loss(&self) -> f64 {
        let total = self.replies.saturating_add(self.timeouts);
        if total == 0 {
            return -1.0;
        }
        self.timeouts as f64 / total as f64 * 100.0
    }
}

/// Parses `<number><unit>` with unit `ms`, `s`, `m` or `h`; no unit means
/// seconds. Rejects zero, negative and unknown units.
pub fn parse_interval(text: &str) -> Result<Duration, String> {
    let (number, scale) = [("ms", 1e-3), ("s", 1.0), ("m", 60.0), ("h", 3600.0)]
        .iter()
        .find_map(|(unit, scale)| text.strip_suffix(unit).map(|n| (n, *scale)))
        .unwrap_or((text, 1.0));

    let value: f64 = number
        .trim()
        .parse()
        .map_err(|_| format!("invalid interval: {text}"))?;
    if !value.is_finite() || value <= 0.0 {
        return Err(format!("interval must be positive: {text}"));
    }
    let duration = Duration::try_from_secs_f64(value * scale)
        .map_err(|_| format!("interval too large: {text}"))?;
    // Outside this range the engine either overflows `Instant` or floods the network.
    if !(Duration::from_millis(1)..=Duration::from_secs(86_400)).contains(&duration) {
        return Err(format!("interval must be between 1ms and 86400s: {text}"));
    }
    Ok(duration)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn rejects_intervals_the_engine_cannot_handle() {
        for bad in ["5e15h", "1e-300h", "0.5ms", "90000s"] {
            assert!(parse_interval(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_intervals_too_large() {
        for bad in ["1e20", "1e18h", "1e300m", "1e308h"] {
            assert!(parse_interval(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn record_bumps_version() {
        let mut hop = HopData::new(1, None);
        for i in 0..3 {
            hop.record(i as f64, Some(0.010));
        }
        assert_eq!(hop.version, 3);
    }

    #[test]
    fn hostname_is_optional() {
        let mut hop = HopData::new(1, None);
        assert!(hop.hostname.is_none());
        hop.set_hostname("a".into());
        assert_eq!(hop.hostname.as_deref(), Some("a"));
    }

    #[test]
    fn packet_loss_survives_extreme_counters() {
        let mut hop = HopData::new(1, None);
        hop.replies = u64::MAX;
        hop.timeouts = 5;
        let loss = hop.packet_loss();
        assert!(loss.is_finite() && loss >= 0.0, "{loss}");
    }

    #[test]
    fn packet_loss_uses_counters_not_samples() {
        let mut hop = HopData::new(1, None);
        hop.replies = 3;
        hop.timeouts = 1;
        assert!(
            (hop.packet_loss() - 25.0).abs() < 1e-9,
            "{}",
            hop.packet_loss()
        );
    }
}
