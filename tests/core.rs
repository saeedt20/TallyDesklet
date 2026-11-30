use std::{collections::BTreeMap, path::Path};
use tallydesklet::{
    alerts::{Engine, Metric},
    config::Config,
    metrics::{filesystem, parse_cpu, parse_memory, Capacity, Sample},
    network::{choose_interface, parse_counters, Counters, RateSampler, Status},
    presentation::{
        capacity, contrast, geometry, place, quantity, GraphScale, History, Locale, Palette, THEMES,
    },
};

#[test]
fn cpu_uses_aggregate_ticks_and_excludes_idle_iowait_and_duplicate_guest_ticks() {
    let previous = parse_cpu("cpu 100 20 20 800 20 0 0 0 50 5\ncpu0 10 0 1 20").unwrap();
    let current = parse_cpu("cpu 110 20 34 870 26 0 0 0 60 5").unwrap();
    assert_eq!(current.percent(previous), Some(24.));
    assert_eq!(current.percent(current), None);
    assert_eq!(previous.percent(current), None);
    assert!(parse_cpu("cpu0 0 1 2 3").is_none());
    assert!(parse_cpu("cpu missing").is_none());
}

#[test]
fn memory_uses_available_memory_for_both_amount_and_fraction() {
    let value =
        parse_memory("MemTotal: 102400 kB\nMemFree: 6400 kB\nMemAvailable: 76800 kB\n").unwrap();
    assert_eq!(
        value,
        Capacity {
            total: 104857600,
            available: 78643200,
            used: 26214400
        }
    );
    assert_eq!(value.fraction(), 0.25);
    assert!(parse_memory("MemTotal: 10240 kB\nMemFree: 5000 kB").is_none());
}

#[test]
fn disk_reads_occupied_capacity_and_available_space_independently() {
    let root = filesystem(Path::new("/")).unwrap();
    assert!(root.total > 0);
    assert!(root.used <= root.total);
    assert!(root.available <= root.total - root.used);
    assert_eq!(root.fraction(), root.used as f64 / root.total as f64);
    let dir = tempfile::tempdir().unwrap();
    assert!(filesystem(&dir.path().join("missing filesystem")).is_none());
}

#[test]
fn quantities_use_selected_units_and_capacity_uses_total_to_pick_the_unit() {
    assert_eq!(quantity(None, false, true), "—");
    assert_eq!(quantity(Some(0.), true, true), "0 B/s");
    assert_eq!(quantity(Some(1536.), true, false), "1.5 KiB");
    assert_eq!(quantity(Some(1_000_000.), false, true), "1.0 MB/s");
    assert_eq!(capacity(500_000, 1_000_000, false), "0.5 / 1.0 MB");
    assert_eq!(capacity(512, 1024, true), "0.5 / 1.0 KiB");
    assert!(quantity(Some(u64::MAX as f64), false, false).ends_with(" PB"));
}

#[test]
fn proc_network_counters_are_literal_and_vpn_auto_selection_uses_first_active_route() {
    let input = "Inter-| Receive | Transmit\n face |bytes packets|bytes packets\n\
                 eth0: 12 3 0 0 0 0 0 0 44 7 0 0 0 0 0 0\n\
                 tun0: 24 4 0 0 0 0 0 0 111 8 0 0 0 0 0 0\n";
    let counters = parse_counters(input);
    assert_eq!(
        counters["eth0"],
        Counters {
            received: 12,
            sent: 44
        }
    );
    assert_eq!(
        counters["tun0"],
        Counters {
            received: 24,
            sent: 111
        }
    );
    let devices = BTreeMap::from([
        ("lo".into(), true),
        ("eth0".into(), true),
        ("tun0".into(), true),
        ("down".into(), false),
    ]);
    let routes = vec!["down".into(), "lo".into(), "tun0".into(), "eth0".into()];
    assert_eq!(
        choose_interface(Some(&routes), &devices, "auto"),
        (Some("tun0"), Status::Ready)
    );
    assert_eq!(
        choose_interface(None, &devices, "auto"),
        (None, Status::Unavailable)
    );
    assert_eq!(
        choose_interface(Some(&[]), &devices, "auto"),
        (None, Status::Offline)
    );
    assert_eq!(
        choose_interface(Some(&routes), &devices, "eth0"),
        (Some("eth0"), Status::Ready)
    );
    assert_eq!(
        choose_interface(Some(&routes), &devices, "down"),
        (None, Status::Offline)
    );
    assert_eq!(
        choose_interface(Some(&routes), &devices, "not-present"),
        (None, Status::Unavailable)
    );
}

#[test]
fn rates_rebaseline_on_disconnect_reset_switch_and_suspend_gap() {
    let mut sampler = RateSampler::default();
    let bytes = |received, sent| Some(Counters { received, sent });
    let mut sample =
        |time, interface, counters| sampler.sample(time, interface, counters, Status::Offline);
    assert_eq!(
        sample(1., Some("eth0"), bytes(4, 50)).status,
        Status::Warming
    );
    let rate = sample(3., Some("eth0"), bytes(24, 70));
    assert_eq!(
        (rate.down, rate.up, rate.status),
        (Some(10.), Some(10.), Status::Ready)
    );
    assert_eq!(sample(4., Some("eth0"), bytes(24, 70)).down, Some(0.));
    assert_eq!(sample(4., Some("eth0"), bytes(28, 75)).down, None);
    assert_eq!(sample(6., Some("eth0"), bytes(2, 100)).down, None);
    assert_eq!(sample(7., Some("eth0"), None).status, Status::Unavailable);
    assert_eq!(sample(7.5, None, None).status, Status::Offline);
    assert_eq!(
        sample(8., Some("eth0"), bytes(50, 102)).status,
        Status::Warming
    );
    assert_eq!(
        sample(9., Some("tun0"), bytes(7000, 6000)).status,
        Status::Warming
    );
    assert_eq!(sample(25., Some("tun0"), bytes(7100, 8000)).down, None);
    assert_eq!(sample(26., Some("tun0"), bytes(7150, 8050)).down, Some(50.));
}

#[test]
fn history_eviction_uses_elapsed_time_and_network_scale_decays_gradually() {
    let mut history = History::default();
    for i in 0..400 {
        history.append(f64::from(i) * 0.5, Some(f64::from(i)));
    }
    assert_eq!(history.0.len(), 121);
    assert_eq!(history.0.front().unwrap().0, 139.5);
    for i in 400..700 {
        history.append(200. + f64::from(i - 400) / 100., None);
    }
    assert_eq!(history.0.len(), 256);
    history.append(300., None);
    assert_eq!(history.0.len(), 1);
    let mut scale = GraphScale::default();
    scale.update(20_000., 1.);
    assert!((scale.0 - 23_000.).abs() < 1e-6);
    scale.update(0., 1.);
    assert!((scale.0 - 20_700.).abs() < 1e-6);
    scale.update(0., 100.);
    assert_eq!(scale.0, 1000.);
}

#[test]
fn compact_geometry_tracks_visibility_and_position_supports_negative_monitors() {
    let mut cfg = Config::default();
    assert_eq!(geometry(&cfg), [340, 430]);
    cfg.appearance.compact = true;
    assert_eq!(geometry(&cfg), [320, 342]);
    cfg.display.disk = false;
    assert_eq!(geometry(&cfg), [320, 297]);
    assert_eq!(
        place([-1280, 24, 1280, 800], [340, 430], None, 24),
        [-364, 48]
    );
    assert_eq!(
        place([-1280, 24, 1280, 800], [340, 430], Some([100, -100]), 24),
        [-340, 24]
    );
    assert_eq!(
        place([13, 26, 200, 300], [340, 430], Some([999, 999]), 24),
        [13, 26]
    );
}

#[test]
fn curated_themes_and_custom_accent_keep_text_readable() {
    for theme in THEMES {
        assert!(contrast(theme.text, theme.background) >= 4.5);
        assert!(contrast(theme.accent, theme.background) >= 4.5);
        assert!(contrast(theme.secondary, theme.background) >= 4.5);
    }
    let mut cfg = Config::default();
    cfg.appearance.custom_accent = true;
    cfg.appearance.accent_color = "#191D21".into();
    let palette = Palette::from(&cfg);
    assert!(contrast(&palette.accent, palette.theme.background) >= 4.5);
    assert_eq!(cfg.appearance.accent_color, "#191D21");
}

#[test]
fn translated_labels_and_number_style_are_independent() {
    let mut cfg = Config::default();
    assert_eq!(Locale::from(&cfg).number("12.5%"), "12.5%");
    cfg.display.language = "fa".into();
    let locale = Locale::from(&cfg);
    assert!(locale.rtl);
    assert_eq!(locale.text("Memory"), "حافظهٔ رم");
    assert_eq!(locale.number("12.5%"), "۱۲٫۵٪");
    assert_eq!(locale.text("/media/drive 2 "), "/media/drive 2 ");
    cfg.display.digits = "latin".into();
    assert_eq!(Locale::from(&cfg).number("۱۲٫۵٪"), "12.5%");
    cfg.display.language = "en".into();
    cfg.display.digits = "persian".into();
    assert_eq!(Locale::from(&cfg).number("12.5%"), "۱۲٫۵٪");
}

fn reading(time: f64, used: u64) -> Sample {
    Sample {
        time,
        ram: Some(Capacity {
            used,
            total: 100,
            available: 100 - used,
        }),
        ..Sample::default()
    }
}

#[test]
fn alerts_are_opt_in_and_require_sustained_usage_with_hysteresis_and_cooldown() {
    let mut engine = Engine::default();
    let mut cfg = Config::default().alerts;
    assert!(engine.evaluate(&reading(-1., 99), &cfg).is_empty());
    cfg.enabled = true;
    for t in (0..60).step_by(10) {
        assert!(engine.evaluate(&reading(f64::from(t), 94), &cfg).is_empty());
    }
    assert_eq!(
        engine.evaluate(&reading(60., 94), &cfg),
        [(Metric::Ram, 94)]
    );
    assert!(engine.evaluate(&reading(65., 88), &cfg).is_empty());
    assert!(engine.evaluate(&reading(68., 84), &cfg).is_empty());
    for t in (70..200).step_by(10) {
        assert!(engine.evaluate(&reading(f64::from(t), 97), &cfg).is_empty());
    }
    for t in (200..660).step_by(10) {
        assert!(engine.evaluate(&reading(f64::from(t), 97), &cfg).is_empty());
    }
    assert_eq!(
        engine.evaluate(&reading(660., 97), &cfg),
        [(Metric::Ram, 97)]
    );
}

#[test]
fn alert_missing_samples_threshold_edits_and_resume_gaps_restart_the_window() {
    let mut engine = Engine::default();
    let initial = Config::default().alerts;
    let mut cfg = initial.clone();
    cfg.enabled = true;
    engine.reset(&initial, &cfg);
    for t in (0..50).step_by(10) {
        assert!(engine.evaluate(&reading(f64::from(t), 99), &cfg).is_empty());
    }
    assert!(engine
        .evaluate(
            &Sample {
                time: 50.,
                ..Sample::default()
            },
            &cfg
        )
        .is_empty());
    assert!(engine.evaluate(&reading(200., 99), &cfg).is_empty());
    let before = cfg.clone();
    cfg.ram_percent = 97;
    engine.reset(&before, &cfg);
    for t in (210..270).step_by(10) {
        assert!(engine.evaluate(&reading(f64::from(t), 99), &cfg).is_empty());
    }
    assert_eq!(
        engine.evaluate(&reading(270., 99), &cfg),
        [(Metric::Ram, 99)]
    );
}
