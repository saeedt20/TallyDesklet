//! GTK application lifecycle, command forwarding and opt-in notifications.

use crate::{
    alerts::{self, Engine, Metric},
    config::{Autostart, Config, ConfigStore, Window},
    metrics::Collector,
    presentation::Locale,
    ui::{self, card::Card, settings::Settings},
};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    rc::Rc,
    time::Duration,
};

mod panel;

const APP_ID: &str = "org.tallydesklet.Widget";
const HELP: &str = "TallyDesklet — a compact desktop system monitor\n\nUsage: tallydesklet [--settings | --reset-position | --quit | --version | --panel-meter]";

pub fn run(args: Vec<String>) -> u8 {
    match args.get(1).map(String::as_str) {
        Some("--version") if args.len() == 2 => {
            println!("TallyDesklet {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        Some("--help" | "-h") if args.len() == 2 => {
            println!("{HELP}");
            return 0;
        }
        Some("--panel-meter") if args.len() == 2 => {
            println!("{}", panel::read());
            return 0;
        }
        Some("--settings" | "--reset-position" | "--quit") if args.len() == 2 => (),
        None => (),
        _ => {
            eprintln!("{HELP}");
            return 2;
        }
    }

    if gtk::init().is_err() {
        eprintln!("TallyDesklet needs a graphical session (X11 recommended).");
        return 1;
    }
    gtk::Window::set_default_icon_name("tallydesklet");
    glib::set_prgname(Some("tallydesklet"));
    glib::set_application_name("TallyDesklet");

    let application =
        gtk::Application::new(Some(APP_ID), gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    let state: Rc<RefCell<Option<Rc<App>>>> = Rc::new(RefCell::new(None));
    let running = state.clone();
    application.connect_command_line(move |application, command| {
        let arguments = command.arguments();
        let option = arguments
            .get(1)
            .and_then(|arg| arg.to_str())
            .unwrap_or_default();
        if option == "--quit" {
            application.quit();
            return 0;
        }

        let existing = running.borrow().clone();
        let was_running = existing.is_some();
        let app = match existing.map_or_else(|| App::start(application), Ok) {
            Ok(app) => app,
            Err(error) => {
                eprintln!("TallyDesklet: {error}");
                return 1;
            }
        };
        if !was_running {
            running.replace(Some(app.clone()));
        }
        if option == "--reset-position" {
            app.reset_position();
        } else if option == "--settings" || was_running {
            app.open_settings();
        }
        0
    });
    application.connect_shutdown(move |_| {
        if let Some(app) = state.borrow_mut().take() {
            app.stop();
        }
    });

    let signals = [libc::SIGINT, libc::SIGTERM].map(|signal| {
        let app = application.downgrade();
        glib::unix_signal_add_local(signal, move || {
            if let Some(app) = app.upgrade() {
                app.quit();
            }
            glib::ControlFlow::Continue
        })
    });
    let result = application.run_with_args(&args).value();
    signals.into_iter().for_each(glib::SourceId::remove);
    result as u8
}

pub(crate) struct App {
    pub application: gtk::Application,
    pub config: RefCell<Config>,
    pub card: Card,
    pub autostart: Autostart,
    pub notice: RefCell<Option<String>>,
    settings: RefCell<Option<Rc<Settings>>>,
    preview: RefCell<Option<Config>>,
    store: ConfigStore,
    collector: RefCell<Option<Collector>>,
    polling: Cell<Option<glib::SourceId>>,
    panel: Cell<Option<gio::RegistrationId>>,
    engine: RefCell<Engine>,
    notifications: RefCell<HashMap<Metric, glib::JoinHandle<()>>>,
}

impl App {
    fn start(application: &gtk::Application) -> io::Result<Rc<Self>> {
        let store = ConfigStore::user();
        let (config, notice) = store.load().map_err(|error| {
            io::Error::new(error.kind(), format!("Cannot read preferences: {error}"))
        })?;
        let collector = Collector::start(config.clone())?;
        let app = Self::new(application, config, store, notice);
        app.collector.replace(Some(collector));
        if let Some(bus) = application.dbus_connection() {
            match panel::export(&bus, &app) {
                Ok(id) => app.panel.set(Some(id)),
                Err(error) => eprintln!("TallyDesklet panel meter: {error}"),
            }
        }
        let weak = Rc::downgrade(&app);
        app.polling.set(Some(glib::timeout_add_local(
            Duration::from_millis(200),
            move || {
                let Some(app) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                app.poll();
                glib::ControlFlow::Continue
            },
        )));
        if gtk::gdk::Display::default()
            .is_some_and(|display| display.type_().name().contains("Wayland"))
        {
            eprintln!("Wayland: positioning, stacking, and workspace hints may not be supported.");
        }
        Ok(app)
    }

    fn new(
        application: &gtk::Application,
        config: Config,
        store: ConfigStore,
        notice: Option<String>,
    ) -> Rc<Self> {
        ui::register_fonts();
        gtk::Widget::set_default_direction(ui::widget_direction(Locale::from(&config).rtl));
        let app = Rc::new(Self {
            application: application.clone(),
            config: RefCell::new(config),
            card: Card::new(application),
            autostart: Autostart::user(),
            notice: RefCell::new(notice),
            settings: RefCell::new(None),
            preview: RefCell::new(None),
            store,
            collector: RefCell::new(None),
            polling: Cell::new(None),
            panel: Cell::new(None),
            engine: RefCell::default(),
            notifications: RefCell::default(),
        });
        app.card.connect(&app);
        app.card.apply(&app.config.borrow());
        app.card.window.show_all();
        let weak = Rc::downgrade(&app);
        glib::idle_add_local_once(move || {
            if let Some(app) = weak.upgrade() {
                app.card.reposition(&app.preview_config());
            }
        });
        app
    }

    pub fn preview_config(&self) -> Config {
        let mut config = self.config.borrow().clone();
        if let Some(draft) = self.preview.borrow().as_ref() {
            config.appearance.clone_from(&draft.appearance);
            config.display.clone_from(&draft.display);
        }
        config
    }

    pub fn preview(&self, draft: Option<Config>) {
        self.preview.replace(draft);
        let config = self.preview_config();
        gtk::Widget::set_default_direction(ui::widget_direction(Locale::from(&config).rtl));
        self.card.apply(&config);
    }

    pub fn open_settings(self: &Rc<Self>) {
        let existing = self.settings.borrow().clone();
        let settings = existing.unwrap_or_else(|| {
            let editor = Settings::new(self);
            self.settings.replace(Some(editor.clone()));
            editor
        });
        settings.dialog.present();
    }

    pub fn close_settings(&self) {
        self.settings.borrow_mut().take();
        self.preview(None);
    }

    pub fn sync_settings(&self) {
        if let Some(settings) = self.settings.borrow().as_ref() {
            settings.sync_window(&self.config.borrow().window);
        }
    }

    pub fn update_window(&self, update: impl FnOnce(&mut Window)) {
        let mut next = self.config.borrow().clone();
        update(&mut next.window);
        if let Err(error) = self.store.save(&next) {
            let locale = Locale::from(&next);
            self.status(&format!(
                "{} · {error}",
                locale.text("Preferences could not be saved")
            ));
        }
        self.config.replace(next);
    }

    pub fn reset_position(&self) {
        self.card.stop_saving();
        self.update_window(|window| {
            window.position = None;
            window.monitor = "primary".into();
        });
        self.card.reposition(&self.preview_config());
    }

    pub fn apply(&self, mut config: Config, autostart_enabled: bool) -> io::Result<()> {
        let previous = self.config.borrow();
        config.window.position = previous.window.position;
        config.window.monitor.clone_from(&previous.window.monitor);
        let startup_changed = autostart_enabled != self.autostart.enabled();
        let backup = if startup_changed {
            let backup = self.autostart.snapshot()?;
            self.autostart.set(autostart_enabled)?;
            Some(backup)
        } else {
            None
        };

        if let Err(error) = self.store.save(&config) {
            if let Some(backup) = backup {
                self.autostart.restore(&backup)?;
            }
            return Err(error);
        }
        self.engine
            .borrow_mut()
            .reset(&previous.alerts, &config.alerts);
        let changed = config.sampling != previous.sampling
            || config.network != previous.network
            || config.disk != previous.disk
            || config.usage != previous.usage;
        drop(previous);
        self.config.replace(config.clone());
        self.preview(None);
        if changed {
            if let Some(collector) = self.collector.borrow_mut().as_mut() {
                collector.configure(config);
            }
        }
        Ok(())
    }

    fn poll(self: &Rc<Self>) {
        let sample = self.collector.borrow().as_ref().and_then(Collector::take);
        if let Some(sample) = sample {
            let warnings = self
                .engine
                .borrow_mut()
                .evaluate(&sample, &self.config.borrow().alerts);
            self.card.update(sample, &self.preview_config());
            for (metric, percent) in warnings {
                self.notify(metric, percent);
            }
        }
    }

    fn notify(self: &Rc<Self>, metric: Metric, percent: u8) {
        if self.notifications.borrow().contains_key(&metric)
            || !metric.enabled(&self.config.borrow().alerts)
        {
            return;
        }
        let weak = Rc::downgrade(self);
        let send = glib::MainContext::default().spawn_local(async move {
            const SERVICE: &str = "org.freedesktop.Notifications";
            let bus = gio::bus_get_future(gio::BusType::Session).await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            let enabled = metric.enabled(&app.config.borrow().alerts);
            if !enabled {
                app.notifications.borrow_mut().remove(&metric);
                return;
            }
            let result = match bus {
                Ok(bus) => {
                    let locale = Locale::from(&*app.config.borrow());
                    let args = alerts::payload(locale, metric, percent);
                    bus.call_future(
                        Some(SERVICE),
                        "/org/freedesktop/Notifications",
                        SERVICE,
                        "Notify",
                        Some(&args),
                        Some(glib::VariantTy::new("(u)").unwrap()),
                        gio::DBusCallFlags::NONE,
                        3000,
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            app.notifications.borrow_mut().remove(&metric);
            if result.is_err() {
                app.status(Locale::from(&*app.config.borrow()).text("Notifications unavailable"));
            }
        });
        self.notifications.borrow_mut().insert(metric, send);
    }

    fn status(&self, notice: &str) {
        self.notice.replace(Some(notice.into()));
        if let Some(settings) = self.settings.borrow().as_ref() {
            settings.status(notice);
        }
    }

    fn stop(&self) {
        if let (Some(bus), Some(id)) = (self.application.dbus_connection(), self.panel.take()) {
            let _ = bus.unregister_object(id);
        }
        if let Some(source) = self.polling.take() {
            source.remove();
        }
        for (_, task) in self.notifications.borrow_mut().drain() {
            task.abort();
        }
        if let Some(mut collector) = self.collector.borrow_mut().take() {
            collector.stop();
        }
        self.card.flush_position(self);
        let settings = self.settings.borrow().clone();
        if let Some(settings) = settings {
            settings.destroy();
        }
    }
}

#[cfg(feature = "previews")]
mod previews;
#[cfg(feature = "previews")]
pub use previews::render_examples;

#[cfg(test)]
mod tests;
