//! Settings, private XDG files and compatibility with Mint Meter.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub display: Display,
    pub usage: Usage,
    pub alerts: Alerts,
    pub sampling: Sampling,
    pub network: Network,
    pub disk: Disk,
    pub window: Window,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Appearance {
    pub theme: String,
    pub background_opacity: f64,
    pub scale: f64,
    pub accent_color: String,
    pub custom_accent: bool,
    pub units: String,
    pub compact: bool,
    pub reduced_motion: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Display {
    pub language: String,
    pub digits: String,
    pub cpu: bool,
    pub ram: bool,
    pub disk: bool,
    pub network: bool,
    pub usage: bool,
    #[serde(default)]
    pub panel_meter: bool,
}

impl Display {
    pub fn any_visible(&self) -> bool {
        self.cpu || self.ram || self.disk || self.network || self.usage
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub week_start: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Alerts {
    pub enabled: bool,
    pub ram: bool,
    pub disk: bool,
    pub ram_percent: i64,
    pub disk_percent: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sampling {
    pub interval_seconds: f64,
    pub history_seconds: u32,
    pub disk_interval_seconds: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Network {
    pub interface: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Disk {
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Window {
    pub monitor: String,
    pub anchor: String,
    pub margin: i64,
    pub position: Option<[i32; 2]>,
    pub locked: bool,
    pub always_on_top: bool,
    pub all_workspaces: bool,
}

const DEFAULTS: &str = include_str!("../data/defaults.json");

impl Default for Config {
    fn default() -> Self {
        serde_json::from_str(DEFAULTS).expect("bundled preferences")
    }
}

impl Config {
    pub fn validate(values: Value) -> Self {
        let mut defaults: Value = serde_json::from_str(DEFAULTS).expect("bundled preferences");
        for (section, fields) in defaults.as_object_mut().unwrap() {
            let (Some(fields), Some(saved)) = (fields.as_object_mut(), values[section].as_object())
            else {
                continue;
            };
            for (key, field) in fields {
                let Some(value) = saved.get(key) else {
                    continue;
                };
                if field.is_boolean() && value.is_boolean()
                    || field.is_string() && value.as_str().is_some_and(|text| !text.contains('\0'))
                    || field.is_f64() && value.is_number()
                    || field.is_i64() && value.is_i64()
                {
                    *field = value.clone();
                }
            }
        }
        // Fixed sampling constants are part of the legacy on-disk schema.
        defaults["sampling"]["history_seconds"] = Value::from(60);
        defaults["sampling"]["disk_interval_seconds"] = Value::from(10);
        let mut cfg: Self = serde_json::from_value(defaults).expect("valid field types");
        let a = &mut cfg.appearance;
        a.background_opacity = a.background_opacity.clamp(0.35, 1.);
        a.scale = a.scale.clamp(0.75, 2.);
        normalize_choice(
            &mut a.theme,
            &[
                "ember", "mint", "ocean", "lilac", "paper", "silver", "dark", "light",
            ],
        );
        normalize_choice(&mut a.units, &["decimal", "binary"]);
        let saved = &values["appearance"];
        if saved.get("accent_color").is_some() && saved.get("custom_accent").is_none() {
            a.custom_accent = true;
        }
        if !is_color(&a.accent_color) {
            a.accent_color = "#FF985C".into();
        }
        normalize_choice(&mut cfg.display.language, &["en", "fa"]);
        normalize_choice(&mut cfg.display.digits, &["auto", "latin", "persian"]);
        if !cfg.display.any_visible() {
            cfg.display.cpu = true;
        }
        if ![0, 5, 6].contains(&cfg.usage.week_start) {
            cfg.usage.week_start = 6;
        }
        cfg.alerts.ram_percent = cfg.alerts.ram_percent.clamp(50, 99);
        cfg.alerts.disk_percent = cfg.alerts.disk_percent.clamp(50, 99);
        if ![0.5, 1., 2., 5.].contains(&cfg.sampling.interval_seconds) {
            cfg.sampling.interval_seconds = 1.;
        }
        cfg.window.anchor = "top-right".into();
        cfg.window.margin = cfg.window.margin.clamp(0, 200);
        cfg.window.position =
            serde_json::from_value::<[i32; 2]>(values["window"]["position"].clone())
                .ok()
                .filter(|pos| pos.iter().all(|n| (-99999..=99999).contains(n)));
        if !Path::new(&cfg.disk.path).is_absolute() {
            cfg.disk.path = "/".into();
        }
        if cfg.network.interface.is_empty() || cfg.network.interface.chars().count() > 128 {
            cfg.network.interface = "auto".into();
        }
        cfg
    }
}

fn normalize_choice(value: &mut String, options: &[&str]) {
    if !options.contains(&value.as_str()) {
        *value = options[0].into();
    }
}

fn is_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn xdg_path(key: &str, fallback: &str) -> PathBuf {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| gtk::glib::home_dir().join(fallback))
}

pub fn config_home() -> PathBuf {
    xdg_path("XDG_CONFIG_HOME", ".config")
}

pub fn state_home() -> PathBuf {
    xdg_path("XDG_STATE_HOME", ".local/state")
}

pub struct ConfigStore {
    path: PathBuf,
    legacy: Option<PathBuf>,
}

impl ConfigStore {
    pub fn at(path: PathBuf, legacy: Option<PathBuf>) -> Self {
        Self { path, legacy }
    }

    pub fn user() -> Self {
        let home = config_home();
        Self::at(
            home.join("tallydesklet/config.json"),
            Some(home.join("mint-meter/config.json")),
        )
    }

    pub fn load(&self) -> io::Result<(Config, Option<String>)> {
        import_legacy(&self.path, self.legacy.as_deref())?;
        let Some(bytes) = read_optional(&self.path)? else {
            return Ok((Config::default(), None));
        };
        if let Ok(raw) = serde_json::from_slice::<Value>(&bytes) {
            if raw.is_object()
                && raw
                    .get("schema_version")
                    .is_none_or(|version| version.as_u64() == Some(1))
            {
                return Ok((Config::validate(raw), None));
            }
        }
        let name = preserve_bad(&self.path, "config")?;
        Ok((
            Config::default(),
            Some(format!(
                "Invalid preferences preserved as {name}; defaults loaded."
            )),
        ))
    }

    pub fn save(&self, config: &Config) -> io::Result<()> {
        write_json(&self.path, config)
    }
}

pub(crate) fn preserve_bad(path: &Path, name: &str) -> io::Result<String> {
    let time = SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_nanos();
    let name = format!("{name}.broken-{time}.json");
    fs::rename(path, path.with_file_name(&name))?;
    Ok(name)
}

pub(crate) fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn import_legacy(path: &Path, legacy: Option<&Path>) -> io::Result<()> {
    let Some(legacy) = legacy else {
        return Ok(());
    };
    if path.try_exists()? {
        return Ok(());
    }
    if let Some(bytes) = read_optional(legacy)? {
        let temporary = write_temp(path, &bytes)?;
        match temporary.persist_noclobber(path) {
            Ok(_) => (),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.error),
        }
    }
    Ok(())
}

fn write_temp(path: &Path, content: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing parent"))?;
    fs::create_dir_all(directory)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".tallydesklet-")
        .tempfile_in(directory)?;
    temp.write_all(content)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn atomic_write(path: &Path, content: &[u8]) -> io::Result<()> {
    write_temp(path, content)?
        .persist(path)
        .map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    atomic_write(path, &bytes)
}

pub const INSTALLED: &str = "/usr/bin/tallydesklet";

pub struct Autostart {
    entry: PathBuf,
    legacy: PathBuf,
    executable: PathBuf,
}

impl Autostart {
    pub fn at(folder: &Path, executable: PathBuf) -> Self {
        Self {
            entry: folder.join("tallydesklet.desktop"),
            legacy: folder.join("mint-meter.desktop"),
            executable,
        }
    }

    pub fn user() -> Self {
        Self::at(&config_home().join("autostart"), PathBuf::from(INSTALLED))
    }

    pub fn available(&self) -> bool {
        self.executable.is_file()
    }

    pub fn enabled(&self) -> bool {
        let Ok(snapshot) = self.snapshot() else {
            return false;
        };
        let Some(bytes) = snapshot[0].as_ref().or(snapshot[1].as_ref()) else {
            return false;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return false;
        };
        let mut inside_entry = false;
        let mut has_exec = false;
        let mut hidden = false;
        let mut enabled = true;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside_entry = line == "[Desktop Entry]";
            } else if inside_entry {
                if let Some((key, value)) = line.split_once('=') {
                    match key.trim().to_ascii_lowercase().as_str() {
                        "exec" => has_exec = !value.trim().is_empty(),
                        "hidden" => hidden = parse_bool(value).unwrap_or(true),
                        "x-gnome-autostart-enabled" => enabled = parse_bool(value).unwrap_or(false),
                        _ => (),
                    }
                }
            }
        }
        has_exec && !hidden && enabled
    }

    pub fn snapshot(&self) -> io::Result<[Option<Vec<u8>>; 2]> {
        Ok([read_optional(&self.entry)?, read_optional(&self.legacy)?])
    }

    pub fn restore(&self, files: &[Option<Vec<u8>>; 2]) -> io::Result<()> {
        let current = self.snapshot()?;
        for ((path, old), now) in [&self.entry, &self.legacy]
            .into_iter()
            .zip(files)
            .zip(current)
        {
            if *old != now {
                if let Some(old) = old {
                    atomic_write(path, old)?;
                } else {
                    remove_optional(path)?;
                }
            }
        }
        Ok(())
    }

    pub fn set(&self, enabled: bool) -> io::Result<()> {
        let before = self.snapshot()?;
        let applied = if enabled {
            if !self.available() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "Install the .deb first to enable login startup."));
            }
            let mut executable = String::new();
            for ch in self.executable.to_string_lossy().chars() {
                match ch {
                    '%' => executable.push_str("%%"),
                    // Desktop Entry unescapes before Exec's argument grammar does.
                    '\\' => executable.push_str("\\\\\\\\"),
                    '"' | '$' | '`' => {
                        executable.push_str("\\\\");
                        executable.push(ch);
                    }
                    _ => executable.push(ch),
                }
            }
            let text = format!("[Desktop Entry]\nType=Application\nName=TallyDesklet\nName[fa]=تالی‌دسکلت\nExec=\"{executable}\"\nIcon=tallydesklet\nTerminal=false\nHidden=false\n");
            atomic_write(&self.entry, text.as_bytes())
        } else {
            remove_optional(&self.entry)
        }.and_then(|()| remove_optional(&self.legacy));
        if let Err(error) = applied {
            self.restore(&before)?;
            return Err(error);
        }
        Ok(())
    }
}

fn remove_optional(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}
