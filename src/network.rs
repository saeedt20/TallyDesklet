//! Account for one routed interface using the kernel's byte counters.

use serde::Deserialize;
use std::{collections::BTreeMap, fs, io, path::Path, process::Command};

pub const MAX_GAP: f64 = 15.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counters {
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Ready,
    Offline,
    Unavailable,
    #[default]
    Warming,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Offline => "Offline",
            Self::Unavailable => "Unavailable",
            Self::Warming => "Warming up",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Rate {
    pub interface: Option<String>,
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub status: Status,
}

pub(crate) struct Point {
    pub time: f64,
    pub interface: String,
    pub counters: Counters,
}

impl Point {
    pub fn new(time: f64, interface: &str, counters: Counters) -> Self {
        Self {
            time,
            interface: interface.into(),
            counters,
        }
    }

    pub fn delta(&self, previous: &Self) -> Option<(f64, u64, u64)> {
        let elapsed = self.time - previous.time;
        if self.interface != previous.interface
            || !elapsed.is_finite()
            || elapsed <= 0.
            || elapsed > MAX_GAP
        {
            return None;
        }
        Some((
            elapsed,
            self.counters
                .received
                .checked_sub(previous.counters.received)?,
            self.counters.sent.checked_sub(previous.counters.sent)?,
        ))
    }
}

#[derive(Default)]
pub struct RateSampler(Option<Point>);

impl RateSampler {
    pub fn sample(
        &mut self,
        now: f64,
        interface: Option<&str>,
        counters: Option<Counters>,
        status: Status,
    ) -> Rate {
        let mut rate = Rate {
            interface: interface.map(String::from),
            ..Rate::default()
        };
        match (interface, counters) {
            (Some(interface), Some(counters)) => {
                let point = Point::new(now, interface, counters);
                if let Some((elapsed, down, up)) =
                    self.0.as_ref().and_then(|previous| point.delta(previous))
                {
                    rate.down = Some(down as f64 / elapsed);
                    rate.up = Some(up as f64 / elapsed);
                    rate.status = Status::Ready;
                }
                self.0 = Some(point);
            }
            _ => {
                self.0 = None;
                rate.status = if interface.is_some() {
                    Status::Unavailable
                } else {
                    status
                };
            }
        }
        rate
    }
}

#[derive(Deserialize)]
struct Route {
    dev: Option<String>,
}

pub fn route_candidates() -> Option<Vec<String>> {
    let mut routes = Vec::new();
    let mut succeeded = false;
    for (family, address) in [("-4", "1.1.1.1"), ("-6", "2606:4700:4700::1111")] {
        // Route lookup consults kernel policy and sends no packets. Keep the
        // child bounded so a stalled lookup cannot block the worker forever.
        let output = Command::new("/usr/bin/timeout")
            .args([
                "--kill-after=0.1s",
                "1s",
                "/usr/sbin/ip",
                "-j",
                family,
                "route",
                "get",
                address,
            ])
            .env("LC_ALL", "C")
            .output();
        if let Ok(output) = output {
            if output.status.success() {
                if let Ok(entries) = serde_json::from_slice::<Vec<Route>>(&output.stdout) {
                    succeeded = true;
                    for dev in entries.into_iter().filter_map(|row| row.dev) {
                        if !routes.contains(&dev) {
                            routes.push(dev);
                        }
                    }
                }
            } else if String::from_utf8_lossy(&output.stderr)
                .to_ascii_lowercase()
                .contains("unreachable")
            {
                succeeded = true;
            }
        }
    }
    succeeded.then_some(routes)
}

pub fn choose_interface<'a>(
    routes: Option<&'a [String]>,
    devices: &BTreeMap<String, bool>,
    selected: &'a str,
) -> (Option<&'a str>, Status) {
    if selected != "auto" {
        return match devices.get(selected) {
            Some(true) => (Some(selected), Status::Ready),
            Some(false) => (None, Status::Offline),
            None => (None, Status::Unavailable),
        };
    }
    match routes {
        None => (None, Status::Unavailable),
        Some(routes) => routes
            .iter()
            .find(|name| name.as_str() != "lo" && devices.get(*name) == Some(&true))
            .map_or((None, Status::Offline), |name| {
                (Some(name.as_str()), Status::Ready)
            }),
    }
}

pub fn parse_counters(text: &str) -> BTreeMap<String, Counters> {
    text.lines()
        .filter_map(|line| {
            let (name, values) = line.split_once(':')?;
            let mut values = values.split_whitespace();
            let received = values.next()?.parse().ok()?;
            let sent = values.nth(7)?.parse().ok()?;
            Some((name.trim().into(), Counters { received, sent }))
        })
        .collect()
}

pub(crate) fn counters() -> io::Result<BTreeMap<String, Counters>> {
    fs::read_to_string("/proc/net/dev").map(|data| parse_counters(&data))
}

pub(crate) fn devices(counters: &BTreeMap<String, Counters>) -> BTreeMap<String, bool> {
    counters
        .keys()
        .map(|name| {
            let dir = Path::new("/sys/class/net").join(name);
            let up = fs::read_to_string(dir.join("flags"))
                .ok()
                .as_deref()
                .and_then(|text| u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok())
                .is_some_and(|flags| flags & libc::IFF_UP as u32 != 0);
            // Linux reports "unknown" on some running virtual and tunnel devices.
            let running = fs::read_to_string(dir.join("operstate"))
                .is_ok_and(|text| matches!(text.trim(), "up" | "unknown"));
            (name.clone(), up && running)
        })
        .collect()
}
