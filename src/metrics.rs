//! Linux sampling runs on a worker thread. GTK only receives the latest result.

use crate::{
    config::Config,
    network::{self, Rate, RateSampler, Status},
    usage::{UsageStore, UsageTotals, UsageTracker},
};
use chrono::Local;
use std::{
    ffi::CString,
    fs, io,
    mem::MaybeUninit,
    os::unix::ffi::OsStrExt,
    path::Path,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capacity {
    pub used: u64,
    pub total: u64,
    pub available: u64,
}

impl Capacity {
    pub fn fraction(self) -> f64 {
        if self.total == 0 {
            0.
        } else {
            (self.used as f64 / self.total as f64).clamp(0., 1.)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cpu {
    total: u64,
    idle: u64,
}

pub fn parse_cpu(data: &str) -> Option<Cpu> {
    let mut fields = data.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    // Linux includes guest ticks in user/nice. The first eight fields are
    // sufficient to count every tick exactly once.
    let fields: Vec<u64> = fields
        .take(8)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let idle = fields
        .get(3)?
        .checked_add(fields.get(4).copied().unwrap_or_default())?;
    let total = fields.into_iter().try_fold(0u64, u64::checked_add)?;
    Some(Cpu { total, idle })
}

impl Cpu {
    pub fn percent(self, previous: Self) -> Option<f64> {
        let elapsed = self.total.checked_sub(previous.total)?;
        if elapsed == 0 {
            return None;
        }
        let idle = self.idle.saturating_sub(previous.idle);
        Some(100. * elapsed.saturating_sub(idle) as f64 / elapsed as f64)
    }
}

pub fn parse_memory(data: &str) -> Option<Capacity> {
    let find = |key: &str| {
        data.lines().find_map(|line| {
            let (name, values) = line.split_once(':')?;
            if name != key {
                return None;
            }
            let mut values = values.split_whitespace();
            let amount = values.next()?.parse::<u64>().ok()?;
            (values.next()? == "kB")
                .then_some(amount)?
                .checked_mul(1024)
        })
    };
    let total = find("MemTotal")?;
    let available = find("MemAvailable")?.min(total);
    Some(Capacity {
        used: total - available,
        total,
        available,
    })
}

pub fn filesystem(path: &Path) -> Option<Capacity> {
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut data = MaybeUninit::<libc::statvfs>::uninit();
    // The pathname is NUL-terminated. statvfs initializes the buffer on success.
    let data = unsafe {
        if libc::statvfs(name.as_ptr(), data.as_mut_ptr()) != 0 {
            return None;
        }
        data.assume_init()
    };
    let size = data.f_frsize as u128;
    let bytes = |blocks: u128| u64::try_from(blocks.checked_mul(size)?).ok();
    let total = data.f_blocks as u128;
    let occupied = total.saturating_sub(data.f_bfree as u128);
    Some(Capacity {
        used: bytes(occupied)?,
        total: bytes(total)?,
        available: bytes(data.f_bavail as u128)?,
    })
}

pub fn monotonic_time() -> f64 {
    let mut time = MaybeUninit::<libc::timespec>::uninit();
    for clock in [libc::CLOCK_BOOTTIME, libc::CLOCK_MONOTONIC] {
        // clock_gettime initializes time on success and accepts these Linux clock IDs.
        if unsafe { libc::clock_gettime(clock, time.as_mut_ptr()) } == 0 {
            let time = unsafe { time.assume_init() };
            return time.tv_sec as f64 + time.tv_nsec as f64 / 1_000_000_000.;
        }
    }
    0.
}

#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub time: f64,
    pub cpu: Option<f64>,
    pub ram: Option<Capacity>,
    pub disk: Option<Capacity>,
    pub network: Rate,
    pub interfaces: Vec<String>,
    pub generation: u64,
    pub usage: UsageTotals,
}

enum Command {
    Configure(Box<Config>, u64),
    Stop,
}

pub struct Collector {
    tx: mpsc::Sender<Command>,
    latest: Arc<Mutex<Option<Sample>>>,
    done: mpsc::Receiver<()>,
    handle: Option<thread::JoinHandle<()>>,
    pub generation: u64,
}

impl Collector {
    pub fn start(config: Config) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (finish, done) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let results = latest.clone();
        let handle = thread::Builder::new()
            .name("tallydesklet-sampler".into())
            .spawn(move || {
                Worker::new(config).run(rx, &results);
                let _ = finish.send(());
            })?;
        Ok(Self {
            tx,
            latest,
            done,
            handle: Some(handle),
            generation: 0,
        })
    }

    pub fn configure(&mut self, config: Config) {
        self.generation += 1;
        let _ = self
            .tx
            .send(Command::Configure(Box::new(config), self.generation));
    }

    pub fn take(&self) -> Option<Sample> {
        self.latest
            .lock()
            .ok()?
            .take()
            .filter(|sample| sample.generation == self.generation)
    }

    pub fn stop(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = self.tx.send(Command::Stop);
            if self.done.recv_timeout(Duration::from_millis(2500))
                != Err(mpsc::RecvTimeoutError::Timeout)
            {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Worker {
    config: Config,
    generation: u64,
    last: Option<f64>,
    cpu: Option<Cpu>,
    disk_at: f64,
    disk: Option<Capacity>,
    routes_at: f64,
    routes: Option<Vec<String>>,
    rates: RateSampler,
    store: UsageStore,
    usage: Option<UsageTracker>,
    notice: Option<String>,
    saved_revision: Option<u64>,
    save_error: Option<String>,
    saved_at: f64,
}

impl Worker {
    fn new(config: Config) -> Self {
        let store = UsageStore::user();
        let (usage, notice) = match store.load(Local::now().date_naive()) {
            Ok((usage, notice)) => (Some(usage), notice),
            Err(error) => (
                None,
                Some(format!("Usage history could not be read: {error}")),
            ),
        };
        Self {
            config,
            generation: 0,
            last: None,
            cpu: None,
            disk_at: f64::NEG_INFINITY,
            disk: None,
            routes_at: f64::NEG_INFINITY,
            routes: None,
            rates: RateSampler::default(),
            store,
            usage,
            notice,
            saved_revision: None,
            save_error: None,
            saved_at: f64::NEG_INFINITY,
        }
    }

    fn run(mut self, commands: mpsc::Receiver<Command>, latest: &Mutex<Option<Sample>>) {
        loop {
            let started = monotonic_time();
            let sample = self.collect(started);
            if let Ok(mut recent) = latest.lock() {
                *recent = Some(sample);
            }

            let interval = Duration::from_secs_f64(self.config.sampling.interval_seconds);
            let elapsed = Duration::from_secs_f64((monotonic_time() - started).max(0.));
            let wait = interval
                .saturating_sub(elapsed)
                .max(Duration::from_millis(100));
            let first = commands.recv_timeout(wait);
            let mut pending = None;
            let mut stop = matches!(first, Err(mpsc::RecvTimeoutError::Disconnected));
            for command in first.into_iter().chain(commands.try_iter()) {
                match command {
                    Command::Stop => stop = true,
                    Command::Configure(config, generation) => pending = Some((config, generation)),
                }
            }
            if stop {
                break;
            }
            if let Some((config, generation)) = pending {
                self.config = *config;
                self.generation = generation;
                self.disk_at = f64::NEG_INFINITY;
                self.routes_at = f64::NEG_INFINITY;
                self.rates = RateSampler::default();
            }
        }
        self.checkpoint();
        if let Some(error) = &self.save_error {
            eprintln!("TallyDesklet: {error}");
        }
    }

    fn collect(&mut self, now: f64) -> Sample {
        let warm = self
            .last
            .is_none_or(|last| now <= last || now - last > network::MAX_GAP);
        self.last = Some(now);
        let current = fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|data| parse_cpu(&data));
        let cpu = if warm {
            None
        } else {
            current
                .zip(self.cpu)
                .and_then(|(current, previous)| current.percent(previous))
        };
        self.cpu = current;
        let ram = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|data| parse_memory(&data));
        if now - self.disk_at >= 10. {
            self.disk = filesystem(Path::new(&self.config.disk.path));
            self.disk_at = now;
        }
        if now - self.routes_at >= 5. || warm {
            self.routes = if self.config.network.interface == "auto" {
                network::route_candidates()
            } else {
                None
            };
            self.routes_at = now;
        }
        let snapshot = network::counters();
        let network_at = monotonic_time();
        let (interface, status, counters, interfaces) = match &snapshot {
            Ok(snapshot) => {
                let devices = network::devices(snapshot);
                let (interface, status) = network::choose_interface(
                    self.routes.as_deref(),
                    &devices,
                    &self.config.network.interface,
                );
                (
                    interface,
                    status,
                    interface.and_then(|name| snapshot.get(name).copied()),
                    devices.into_keys().collect(),
                )
            }
            Err(_) => (None, Status::Unavailable, None, Vec::new()),
        };
        let network = self.rates.sample(network_at, interface, counters, status);
        let today = Local::now().date_naive();
        if let Some(usage) = self.usage.as_mut() {
            usage.observe(network_at, today, interface, counters);
        }
        if network_at - self.saved_at >= 60. {
            self.checkpoint();
            self.saved_at = network_at;
        }
        let notice = self.save_error.clone().or_else(|| self.notice.clone());
        let usage = if let Some(usage) = &self.usage {
            usage.totals(today, notice, self.config.usage.week_start)
        } else {
            UsageTotals {
                notice,
                ..UsageTotals::default()
            }
        };
        Sample {
            time: now,
            cpu,
            ram,
            disk: self.disk,
            network,
            interfaces,
            generation: self.generation,
            usage,
        }
    }

    fn checkpoint(&mut self) {
        if let Some(usage) = &self.usage {
            if self.saved_revision != Some(usage.revision) {
                match self.store.save(usage) {
                    Ok(()) => {
                        self.saved_revision = Some(usage.revision);
                        self.save_error = None;
                    }
                    Err(error) => {
                        self.save_error = Some(format!("Usage totals could not be saved: {error}"))
                    }
                }
            }
        }
    }
}
