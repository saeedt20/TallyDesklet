//! Formatting, translations, themes, placement and bounded graph history.

use crate::config::Config;
use std::{
    collections::{HashMap, VecDeque},
    sync::LazyLock,
};

static PERSIAN: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/strings.json")).expect("bundled translations")
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    pub rtl: bool,
    persian: bool,
}

impl From<&Config> for Locale {
    fn from(config: &Config) -> Self {
        let rtl = config.display.language == "fa";
        let persian =
            config.display.digits == "persian" || (config.display.digits == "auto" && rtl);
        Self { rtl, persian }
    }
}

impl Locale {
    pub fn text(self, value: &str) -> &str {
        if self.rtl {
            PERSIAN.get(value).map(String::as_str).unwrap_or(value)
        } else {
            value
        }
    }

    pub fn number(self, value: impl ToString) -> String {
        value
            .to_string()
            .chars()
            .map(|c| match (self.persian, c) {
                (true, '0'..='9') => char::from_u32(c as u32 - '0' as u32 + '۰' as u32).unwrap(),
                (false, '۰'..='۹') => char::from_u32(c as u32 - '۰' as u32 + '0' as u32).unwrap(),
                (true, '.') => '٫',
                (true, '%') => '٪',
                (false, '٫') => '.',
                (false, '٪') => '%',
                _ => c,
            })
            .collect()
    }
}

const SI: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
const IEC: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];

fn unit(value: f64, binary: bool) -> (f64, &'static str) {
    let (base, units) = if binary { (1024., IEC) } else { (1000., SI) };
    let mut divisor = 1.;
    let mut index = 0;
    while index + 1 < units.len() && value / divisor >= base {
        index += 1;
        divisor *= base;
    }
    (divisor, units[index])
}

pub fn quantity(value: Option<f64>, binary: bool, rate: bool) -> String {
    let Some(value) = value.filter(|value| value.is_finite()) else {
        return "—".into();
    };
    let value = value.max(0.);
    let (divisor, unit) = unit(value, binary);
    let amount = value / divisor;
    let precision = usize::from(divisor != 1. && amount < 100.);
    format!(
        "{amount:.precision$} {unit}{}",
        if rate { "/s" } else { "" }
    )
}

pub fn capacity(used: u64, total: u64, binary: bool) -> String {
    let (divisor, unit) = unit(total as f64, binary);
    format!(
        "{:.1} / {:.1} {unit}",
        used as f64 / divisor,
        total as f64 / divisor
    )
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub background: &'static str,
    pub panel: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub line: &'static str,
    pub accent: &'static str,
    pub secondary: &'static str,
    pub light: bool,
}

pub const THEMES: [Theme; 6] = [
    Theme {
        id: "ember",
        name: "Ember",
        description: "Charcoal & warm orange",
        background: "#191D21",
        panel: "#23282E",
        text: "#F5F2EE",
        muted: "#B9BEC5",
        line: "#59616B",
        accent: "#FF985C",
        secondary: "#D0B199",
        light: false,
    },
    Theme {
        id: "mint",
        name: "Mint",
        description: "Quiet mint green",
        background: "#17231F",
        panel: "#21332B",
        text: "#F0F7F3",
        muted: "#B4C8BE",
        line: "#526D60",
        accent: "#73DDB0",
        secondary: "#A4CEDB",
        light: false,
    },
    Theme {
        id: "ocean",
        name: "Ocean",
        description: "Deep blue & cyan",
        background: "#152333",
        panel: "#203247",
        text: "#EEF5FC",
        muted: "#ACC1D5",
        line: "#4A657D",
        accent: "#62CEE4",
        secondary: "#A9B9FD",
        light: false,
    },
    Theme {
        id: "lilac",
        name: "Lilac",
        description: "Soft violet",
        background: "#241F2D",
        panel: "#332B40",
        text: "#F5F0FB",
        muted: "#C5B9D3",
        line: "#70607E",
        accent: "#C5A5FA",
        secondary: "#E5B7D2",
        light: false,
    },
    Theme {
        id: "paper",
        name: "Paper",
        description: "Warm white & amber",
        background: "#F8F4ED",
        panel: "#EEE8DE",
        text: "#292720",
        muted: "#655F55",
        line: "#BFB5A6",
        accent: "#A64912",
        secondary: "#686050",
        light: true,
    },
    Theme {
        id: "silver",
        name: "Silver",
        description: "Cool gray & blue",
        background: "#EFF2F6",
        panel: "#E1E7EE",
        text: "#222C39",
        muted: "#526172",
        line: "#ABB7C5",
        accent: "#245FB7",
        secondary: "#67508D",
        light: true,
    },
];

pub fn theme(id: &str) -> Theme {
    let id = match id {
        "dark" => "mint",
        "light" => "paper",
        id => id,
    };
    THEMES
        .into_iter()
        .find(|theme| theme.id == id)
        .unwrap_or(THEMES[0])
}

pub fn rgb(color: &str) -> [f64; 3] {
    [1, 3, 5].map(|i| f64::from(u8::from_str_radix(&color[i..i + 2], 16).unwrap()) / 255.)
}

pub fn hex(channels: [f64; 3]) -> String {
    let [r, g, b] = channels.map(|channel| (channel * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn luminance(color: &str) -> f64 {
    rgb(color)
        .into_iter()
        .zip([0.2126, 0.7152, 0.0722])
        .map(|(value, weight)| {
            weight
                * if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
        })
        .sum()
}

pub fn contrast(first: &str, second: &str) -> f64 {
    let (a, b) = (luminance(first), luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub struct Palette {
    pub theme: Theme,
    pub accent: String,
    pub warning: &'static str,
}

impl From<&Config> for Palette {
    fn from(cfg: &Config) -> Self {
        let theme = theme(&cfg.appearance.theme);
        let mut accent = theme.accent.to_owned();
        if cfg.appearance.custom_accent {
            let initial = rgb(&cfg.appearance.accent_color);
            let target = if luminance(theme.background) > 0.4 {
                0.
            } else {
                1.
            };
            for step in 0..=100 {
                let blend = f64::from(step) / 100.;
                accent = hex(initial.map(|channel| channel + (target - channel) * blend));
                if contrast(&accent, theme.background) >= 4.5 {
                    break;
                }
            }
        }
        let warning = if theme.light { "#A92C38" } else { "#FF7E87" };
        Self {
            theme,
            accent,
            warning,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Section {
    Cpu,
    Ram,
    Disk,
    Network,
    Usage,
}

impl Section {
    pub const ALL: [Self; 5] = [Self::Cpu, Self::Ram, Self::Disk, Self::Network, Self::Usage];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Ram => "Memory",
            Self::Disk => "System disk",
            Self::Network => "Network",
            Self::Usage => "Today / This week",
        }
    }

    pub fn visible(self, cfg: &Config) -> bool {
        match self {
            Self::Cpu => cfg.display.cpu,
            Self::Ram => cfg.display.ram,
            Self::Disk => cfg.display.disk,
            Self::Network => cfg.display.network,
            Self::Usage => cfg.display.usage,
        }
    }

    pub fn set_visible(self, cfg: &mut Config, visible: bool) {
        let field = match self {
            Self::Cpu => &mut cfg.display.cpu,
            Self::Ram => &mut cfg.display.ram,
            Self::Disk => &mut cfg.display.disk,
            Self::Network => &mut cfg.display.network,
            Self::Usage => &mut cfg.display.usage,
        };
        *field = visible;
    }

    pub fn height(self, compact: bool) -> i32 {
        match (self, compact) {
            (Self::Cpu, true) => 64,
            (Self::Cpu, false) => 82,
            (Self::Ram | Self::Disk, true) => 45,
            (Self::Ram | Self::Disk, false) => 57,
            (Self::Network, true) => 85,
            (Self::Network, false) => 109,
            (Self::Usage, true) => 47,
            (Self::Usage, false) => 69,
        }
    }
}

pub fn geometry(cfg: &Config) -> [i32; 2] {
    let compact = cfg.appearance.compact;
    let width = if compact { 320 } else { 340 };
    let height = 56
        + Section::ALL
            .into_iter()
            .filter(|section| section.visible(cfg))
            .map(|section| section.height(compact))
            .sum::<i32>();
    [width, height]
}

pub fn place(
    [x, y, width, height]: [i32; 4],
    [w, h]: [i32; 2],
    position: Option<[i32; 2]>,
    margin: i32,
) -> [i32; 2] {
    let [px, py] = position.unwrap_or([x + width - w - margin, y + margin]);
    [
        px.clamp(x, x + (width - w).max(0)),
        py.clamp(y, y + (height - h).max(0)),
    ]
}

#[derive(Default)]
pub struct History(pub VecDeque<(f64, Option<f64>)>);

impl History {
    pub fn append(&mut self, now: f64, value: Option<f64>) {
        self.0.push_back((now, value));
        while self.0.front().is_some_and(|(time, _)| *time < now - 60.) || self.0.len() > 256 {
            self.0.pop_front();
        }
    }
}

pub struct GraphScale(pub f64);

impl Default for GraphScale {
    fn default() -> Self {
        Self(1000.)
    }
}

impl GraphScale {
    pub fn update(&mut self, peak: f64, elapsed: f64) {
        let target = (peak * 1.15).max(1000.);
        self.0 = target.max(self.0 * 0.9_f64.powf(elapsed.max(0.)));
    }
}
