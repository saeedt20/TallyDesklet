//! Seven calendar-day buckets in the existing XDG usage format.

use crate::{
    config::{self, import_legacy, preserve_bad, read_optional, write_json},
    network::{Counters, Point},
};
use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, path::PathBuf};

#[derive(Clone, Debug, Default)]
pub struct UsageTotals {
    pub daily: Option<u128>,
    pub weekly: Option<u128>,
    pub started_on: Option<NaiveDate>,
    pub notice: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UsageDocument {
    pub schema_version: u32,
    #[serde(with = "calendar_date")]
    pub started_on: NaiveDate,
    pub days: BTreeMap<String, u128>,
}

mod calendar_date {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(day: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&day.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDate, D::Error> {
        super::canonical_day(&String::deserialize(d)?)
            .ok_or_else(|| serde::de::Error::custom("Invalid ISO date"))
    }
}

fn canonical_day(text: &str) -> Option<NaiveDate> {
    let day: NaiveDate = text.parse().ok()?;
    (text.len() == 10 && day.to_string() == text).then_some(day)
}

pub struct UsageTracker {
    document: UsageDocument,
    previous: Option<Point>,
    pub revision: u64,
}

impl UsageTracker {
    pub fn new(today: NaiveDate) -> Self {
        Self::from_document(
            today,
            UsageDocument {
                schema_version: 1,
                started_on: today,
                days: BTreeMap::new(),
            },
        )
    }

    fn from_document(today: NaiveDate, document: UsageDocument) -> Self {
        let mut tracker = Self {
            document,
            previous: None,
            revision: 0,
        };
        tracker.advance(today);
        tracker
    }

    pub fn document(&self) -> &UsageDocument {
        &self.document
    }

    fn advance(&mut self, today: NaiveDate) {
        let days = &mut self.document.days;
        let latest = days
            .last_key_value()
            .and_then(|(key, _)| canonical_day(key))
            .map_or(today, |day| today.max(day));
        let first = latest
            .checked_sub_days(Days::new(6))
            .unwrap_or(NaiveDate::MIN);
        let first_key = first.to_string();
        let old_len = days.len();
        days.retain(|key, _| key >= &first_key);
        let mut changed = old_len != days.len();
        if today >= first {
            if let std::collections::btree_map::Entry::Vacant(slot) = days.entry(today.to_string())
            {
                slot.insert(0);
                changed = true;
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    pub fn observe(
        &mut self,
        now: f64,
        today: NaiveDate,
        interface: Option<&str>,
        counters: Option<Counters>,
    ) {
        self.advance(today);
        let total = self.document.days.get_mut(&today.to_string());
        if let (Some(total), Some(interface), Some(counters)) = (total, interface, counters) {
            let point = Point::new(now, interface, counters);
            if let Some((_, down, up)) = self
                .previous
                .as_ref()
                .and_then(|previous| point.delta(previous))
            {
                let delta = u128::from(down) + u128::from(up);
                if delta > 0 {
                    *total = total.saturating_add(delta);
                    self.revision += 1;
                }
            }
            self.previous = Some(point);
        } else {
            self.previous = None;
        }
    }

    pub fn totals(&self, today: NaiveDate, notice: Option<String>, week_start: i64) -> UsageTotals {
        let offset =
            (i64::from(today.weekday().num_days_from_monday()) - week_start).rem_euclid(7) as u64;
        let first = today
            .checked_sub_days(Days::new(offset))
            .unwrap_or(NaiveDate::MIN)
            .to_string();
        let day = today.to_string();
        let weekly = self
            .document
            .days
            .range(first..=day.clone())
            .fold(0u128, |sum, (_, &count)| sum.saturating_add(count));
        let daily = self.document.days.get(&day).copied();
        let notice = notice.or_else(|| {
            daily
                .is_none()
                .then(|| "Local date precedes retained usage history; tracking paused.".into())
        });
        UsageTotals {
            daily: Some(daily.unwrap_or_default()),
            weekly: Some(weekly),
            started_on: Some(self.document.started_on),
            notice,
        }
    }
}

pub struct UsageStore {
    path: PathBuf,
    legacy: Option<PathBuf>,
}

impl UsageStore {
    pub fn at(path: PathBuf, legacy: Option<PathBuf>) -> Self {
        Self { path, legacy }
    }

    pub fn user() -> Self {
        let home = config::state_home();
        Self::at(
            home.join("tallydesklet/usage.json"),
            Some(home.join("mint-meter/usage.json")),
        )
    }

    pub fn load(&self, today: NaiveDate) -> io::Result<(UsageTracker, Option<String>)> {
        import_legacy(&self.path, self.legacy.as_deref())?;
        let Some(bytes) = read_optional(&self.path)? else {
            return Ok((UsageTracker::new(today), None));
        };
        if let Ok(document) = serde_json::from_slice::<UsageDocument>(&bytes) {
            if document.schema_version == 1
                && document.days.len() <= 7
                && document.days.keys().all(|key| canonical_day(key).is_some())
            {
                return Ok((UsageTracker::from_document(today, document), None));
            }
        }
        let name = preserve_bad(&self.path, "usage")?;
        Ok((
            UsageTracker::new(today),
            Some(format!(
                "Invalid usage history preserved as {name}; tracking restarted."
            )),
        ))
    }

    pub fn save(&self, tracker: &UsageTracker) -> io::Result<()> {
        write_json(&self.path, tracker.document())
    }
}
