use chrono::{Days, NaiveDate};
use serde_json::{json, Value};
use std::{fs, os::unix::fs::PermissionsExt};
use tallydesklet::{
    config::{Autostart, Config, ConfigStore},
    network::Counters,
    usage::{UsageStore, UsageTracker},
};

fn date(value: &str) -> NaiveDate {
    value.parse().unwrap()
}
fn bytes(received: u64, sent: u64) -> Option<Counters> {
    Some(Counters { received, sent })
}

#[test]
fn preferences_validate_independently_and_keep_legacy_theme_and_accent() {
    let cfg = Config::validate(json!({
        "appearance":{"theme":"dark","accent_color":"#002211","scale":3,"background_opacity":0.2},
        "display":{"language":"fa","digits":"latin","cpu":false,"ram":false,"disk":false,"network":false,"usage":false},
        "alerts":{"ram_percent":-900,"disk_percent":900,"enabled":"true"},
        "disk":{"path":"relative"},"network":{"interface":"enp 3"}
    }));
    assert_eq!(cfg.appearance.theme, "dark");
    assert_eq!(cfg.appearance.accent_color, "#002211");
    assert!(cfg.appearance.custom_accent);
    assert_eq!(
        (cfg.appearance.scale, cfg.appearance.background_opacity),
        (2., 0.35)
    );
    assert!(cfg.display.cpu);
    assert!(!cfg.display.panel_meter);
    assert_eq!(cfg.alerts.ram_percent, 50);
    assert_eq!(cfg.alerts.disk_percent, 99);
    assert!(!cfg.alerts.enabled);
    assert_eq!(cfg.disk.path, "/");
    assert_eq!(cfg.network.interface, "enp 3");
    assert_eq!(Config::validate(json!("malformed root")), Config::default());
}

#[test]
fn config_imports_mint_meter_once_saves_privately_and_recovers_invalid_input() {
    let temp = tempfile::tempdir().unwrap();
    let old = temp.path().join("mint-meter/config.json");
    let new = temp.path().join("tallydesklet/config.json");
    fs::create_dir(old.parent().unwrap()).unwrap();
    let contents =
        br#"{"appearance":{"theme":"light","scale":1.5},"window":{"position":[-600,20]}}"#;
    fs::write(&old, contents).unwrap();
    let store = ConfigStore::at(new.clone(), Some(old.clone()));
    let (mut cfg, notice) = store.load().unwrap();
    assert!(notice.is_none());
    assert_eq!(cfg.appearance.theme, "light");
    assert_eq!(cfg.window.position, Some([-600, 20]));
    assert_eq!(fs::read(&new).unwrap(), contents);
    assert_eq!(
        fs::metadata(&new).unwrap().permissions().mode() & 0o777,
        0o600
    );
    cfg.display.language = "fa".into();
    store.save(&cfg).unwrap();
    assert_eq!(store.load().unwrap().0, cfg);
    assert_eq!(fs::read(&old).unwrap(), contents);
    let malformed = b"{\x00 broken}";
    fs::write(&new, malformed).unwrap();
    let (cfg, notice) = store.load().unwrap();
    assert_eq!(cfg, Config::default());
    assert!(notice.unwrap().contains("preserved"));
    let backup = fs::read_dir(new.parent().unwrap())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read(backup).unwrap(), malformed);
    assert_eq!(fs::read(&old).unwrap(), contents);
}

#[test]
fn startup_choice_preserves_legacy_before_explicit_enable_and_can_rollback() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("autostart");
    fs::create_dir(&folder).unwrap();
    let previous = folder.join("mint-meter.desktop");
    let content = b"[Desktop Entry]\nExec=/usr/bin/mint-meter\n";
    fs::write(&previous, content).unwrap();
    let launcher = temp.path().join("tallydesklet");
    let startup = Autostart::at(&folder, launcher.clone());
    assert!(startup.enabled());
    let before = startup.snapshot().unwrap();
    assert!(startup.set(true).is_err());
    assert_eq!(startup.snapshot().unwrap(), before);
    fs::write(&launcher, "").unwrap();
    startup.set(true).unwrap();
    assert!(startup.enabled());
    assert!(!previous.exists());
    assert!(folder.join("tallydesklet.desktop").exists());
    startup.restore(&before).unwrap();
    assert_eq!(fs::read(&previous).unwrap(), content);
    startup.set(false).unwrap();
    assert!(!startup.enabled());
}

#[test]
fn usage_counts_both_directions_and_assigns_midnight_delta_to_later_day() {
    let saturday = date("2026-11-28");
    let sunday = saturday.succ_opt().unwrap();
    let monday = sunday.succ_opt().unwrap();
    let mut usage = UsageTracker::new(saturday);
    usage.observe(1., saturday, Some("eth0"), bytes(100, 10));
    usage.observe(2., saturday, Some("eth0"), bytes(150, 30));
    usage.observe(3., sunday, Some("eth0"), bytes(200, 40));
    assert_eq!(usage.totals(saturday, None, 6).daily, Some(70));
    assert_eq!(usage.totals(sunday, None, 6).daily, Some(60));
    assert_eq!(usage.totals(sunday, None, 6).weekly, Some(60));
    assert_eq!(usage.totals(sunday, None, 5).weekly, Some(130));
    usage.observe(4., monday, None, None);
    assert_eq!(usage.totals(monday, None, 6).weekly, Some(60));
    assert_eq!(usage.totals(monday, None, 0).weekly, Some(0));
}

#[test]
fn ambiguous_deltas_and_closed_app_traffic_are_excluded() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("state/usage.json");
    let store = UsageStore::at(path.clone(), None);
    let today = date("2026-11-30");
    let (mut usage, _) = store.load(today).unwrap();
    usage.observe(1., today, Some("eth0"), bytes(100, 30));
    usage.observe(2., today, Some("eth0"), bytes(120, 34));
    usage.observe(3., today, Some("eth0"), bytes(5, 3));
    usage.observe(30., today, Some("eth0"), bytes(1200, 90));
    usage.observe(31., today, Some("tun0"), bytes(100, 90));
    usage.observe(32., today, None, None);
    usage.observe(33., today, Some("tun0"), bytes(130, 110));
    usage.observe(33., today, Some("tun0"), bytes(140, 120));
    assert_eq!(usage.totals(today, None, 6).daily, Some(24));
    store.save(&usage).unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let (mut loaded, _) = store.load(today).unwrap();
    loaded.observe(100., today, Some("tun0"), bytes(70_000, 10_000));
    assert_eq!(loaded.totals(today, None, 6).daily, Some(24));
    loaded.observe(101., today, Some("tun0"), bytes(70_010, 10_010));
    assert_eq!(loaded.totals(today, None, 6).daily, Some(44));
}

#[test]
fn usage_retains_seven_days_and_clock_rollback_does_not_discard_newer_buckets() {
    let start = date("2026-10-05");
    let mut usage = UsageTracker::new(start);
    for i in 1..9 {
        let day = start + Days::new(i);
        usage.observe(i as f64, day, Some("tun0"), bytes(10 * i, 10));
    }
    let last = start + Days::new(8);
    assert_eq!(usage.document().days.len(), 7);
    let before = usage.document().days.clone();
    usage.observe(10., start, Some("tun0"), bytes(2000, 30));
    assert_eq!(usage.document().days, before);
    assert!(usage
        .totals(start, None, 6)
        .notice
        .unwrap()
        .contains("paused"));
    usage.observe(11., last, Some("tun0"), bytes(3000, 30));
    assert_eq!(usage.document().days, before);
    usage.observe(12., last, Some("tun0"), bytes(3010, 40));
    assert_eq!(usage.document().days.len(), 7);
    assert_eq!(usage.totals(last, None, 6).daily, Some(30));
}

#[test]
fn legacy_usage_schema_keeps_totals_and_corruption_gets_a_backup() {
    let temp = tempfile::tempdir().unwrap();
    let old = temp.path().join("mint-meter/usage.json");
    let new = temp.path().join("tallydesklet/usage.json");
    fs::create_dir(old.parent().unwrap()).unwrap();
    let today = date("2026-11-30");
    let original = json!({"schema_version":1,"started_on":"2026-11-20","days":{"2026-11-30":1250}});
    fs::write(&old, original.to_string()).unwrap();
    let store = UsageStore::at(new.clone(), Some(old.clone()));
    let (usage, notice) = store.load(today).unwrap();
    assert!(notice.is_none());
    assert_eq!(usage.totals(today, None, 6).daily, Some(1250));
    let saved: Value = serde_json::from_slice(&fs::read(&new).unwrap()).unwrap();
    assert_eq!(saved, original);
    fs::write(
        &new,
        r#"{"schema_version":1,"started_on":"2026-11-30","days":{"2026-11-30":-1}}"#,
    )
    .unwrap();
    let (fresh, notice) = store.load(today).unwrap();
    assert_eq!(fresh.totals(today, None, 6).daily, Some(0));
    assert!(notice.unwrap().contains("preserved"));
    assert!(!new.exists());
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&old).unwrap()).unwrap(),
        original
    );
}
