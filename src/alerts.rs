//! Sustained memory and disk thresholds and local desktop notification payloads.

use crate::{config::Alerts, metrics::Sample, network::MAX_GAP, presentation::Locale};
use gtk::{glib, glib::variant::ToVariant};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Metric {
    Ram,
    Disk,
}

impl Metric {
    const ALL: [Self; 2] = [Self::Ram, Self::Disk];

    pub fn enabled(self, settings: &Alerts) -> bool {
        settings.enabled
            && match self {
                Self::Ram => settings.ram,
                Self::Disk => settings.disk,
            }
    }

    fn threshold(self, settings: &Alerts) -> f64 {
        (match self {
            Self::Ram => settings.ram_percent,
            Self::Disk => settings.disk_percent,
        }) as f64
            / 100.
    }

    fn title(self) -> &'static str {
        match self {
            Self::Ram => "High memory usage",
            Self::Disk => "Disk is getting full",
        }
    }
}

#[derive(Default)]
struct Threshold {
    above: Option<f64>,
    last_attempt: Option<f64>,
    latched: bool,
}

impl Threshold {
    fn clear(&mut self) {
        self.above = None;
        self.latched = false;
    }
}

#[derive(Default)]
pub struct Engine {
    states: [Threshold; 2],
    previous: Option<f64>,
}

impl Engine {
    pub fn reset(&mut self, before: &Alerts, after: &Alerts) {
        for (metric, state) in Metric::ALL.into_iter().zip(&mut self.states) {
            if before.enabled != after.enabled
                || metric.enabled(before) != metric.enabled(after)
                || metric.threshold(before) != metric.threshold(after)
            {
                state.clear();
            }
        }
    }

    pub fn evaluate(&mut self, sample: &Sample, config: &Alerts) -> Vec<(Metric, u8)> {
        let now = sample.time;
        let gap = self
            .previous
            .replace(now)
            .is_none_or(|previous| now <= previous || now - previous > MAX_GAP);
        let mut result = Vec::new();
        for (metric, state) in Metric::ALL.into_iter().zip(&mut self.states) {
            if !metric.enabled(config) {
                state.clear();
                continue;
            }
            let capacity = match metric {
                Metric::Ram => sample.ram,
                Metric::Disk => sample.disk,
            };
            let Some(fraction) = capacity.filter(|_| !gap).map(|reading| reading.fraction()) else {
                state.above = None;
                continue;
            };
            let threshold = metric.threshold(config);
            if fraction < threshold - 0.05 {
                state.clear();
            } else if fraction < threshold {
                state.above = None;
            } else if !state.latched {
                let first = *state.above.get_or_insert(now);
                if now - first >= 60. && state.last_attempt.is_none_or(|last| now - last >= 600.) {
                    state.last_attempt = Some(now);
                    state.latched = true;
                    result.push((metric, (fraction * 100.).round() as u8));
                }
            }
        }
        result
    }
}

pub fn payload(locale: Locale, metric: Metric, percent: u8) -> glib::Variant {
    let hints = HashMap::from([
        ("urgency", 1u8.to_variant()),
        ("desktop-entry", "tallydesklet".to_variant()),
    ]);
    (
        "TallyDesklet",
        0u32,
        "tallydesklet",
        locale.text(metric.title()),
        locale.number(format!("{percent}%")),
        Vec::<&str>::new(),
        hints,
        -1i32,
    )
        .to_variant()
}
