//! Managed X11 desktop window and compact live readings.

use super::{
    icon, monitor_id, name,
    render::{self, CardData},
    style,
};
use crate::{
    app::App,
    config::Config,
    metrics::Sample,
    presentation::{capacity, geometry, place, quantity, GraphScale, History, Locale, Palette},
};
use gtk::{gdk, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

pub struct Card {
    pub window: gtk::ApplicationWindow,
    canvas: gtk::DrawingArea,
    fixed: gtk::Fixed,
    gear: gtk::Button,
    css: gtk::CssProvider,
    menu: RefCell<Option<gtk::Menu>>,
    drag: Cell<Option<Drag>>,
    save_timer: Cell<Option<glib::SourceId>>,
    data: RefCell<Readings>,
}

#[derive(Clone, Copy)]
struct Drag {
    pointer: (f64, f64),
    position: (i32, i32),
    moved: bool,
}

#[derive(Default)]
struct Readings {
    sample: Option<Sample>,
    cpu: History,
    down: History,
    up: History,
    maximum: GraphScale,
}

impl Card {
    pub fn new(application: &gtk::Application) -> Self {
        let window = gtk::ApplicationWindow::builder()
            .application(application)
            .title("TallyDesklet")
            .decorated(false)
            .resizable(false)
            .accept_focus(false)
            .focus_on_map(false)
            .skip_taskbar_hint(true)
            .skip_pager_hint(true)
            .build();
        window.set_app_paintable(true);
        style(&window, "tallydesklet");
        let css = gtk::CssProvider::new();
        if let Some(screen) = WidgetExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        let fixed = gtk::Fixed::new();
        fixed.set_direction(gtk::TextDirection::Ltr);
        let canvas = gtk::DrawingArea::new();
        canvas.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::POINTER_MOTION_MASK,
        );
        canvas.set_has_tooltip(true);
        name(&canvas, "TallyDesklet");
        fixed.put(&canvas, 0, 0);
        let gear = gtk::Button::new();
        style(&gear, "tallydesklet-gear");
        fixed.put(&gear, 0, 0);
        window.add(&fixed);
        Self {
            window,
            canvas,
            fixed,
            gear,
            css,
            menu: RefCell::new(None),
            drag: Cell::new(None),
            save_timer: Cell::new(None),
            data: RefCell::default(),
        }
    }

    pub fn connect(&self, app: &Rc<App>) {
        let weak = Rc::downgrade(app);
        self.canvas.connect_draw(move |_, cr| {
            if let Some(app) = weak.upgrade() {
                let card = &app.card;
                let data = card.data.borrow();
                let composited =
                    WidgetExt::screen(&card.window).is_some_and(|screen| screen.is_composited());
                render::draw(
                    cr,
                    &app.preview_config(),
                    CardData {
                        sample: data.sample.as_ref(),
                        cpu: &data.cpu,
                        down: &data.down,
                        up: &data.up,
                        maximum: data.maximum.0,
                    },
                    composited,
                );
            }
            glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(app);
        self.canvas
            .connect_query_tooltip(move |_, _, _, _, tooltip| {
                if let Some(app) = weak.upgrade() {
                    tooltip.set_text(Some(&app.card.summary(&app.preview_config())));
                    return true;
                }
                false
            });
        let weak = Rc::downgrade(app);
        self.gear.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.open_settings();
            }
        });
        let weak = Rc::downgrade(app);
        self.canvas.connect_button_press_event(move |_, event| {
            let Some(app) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let card = &app.card;
            match event.button() {
                3 => card.context_menu(&app, event),
                1 if event.event_type() == gdk::EventType::ButtonPress
                    && !app.config.borrow().window.locked
                    && event.position().1 < 55. * app.preview_config().appearance.scale =>
                {
                    card.drag.set(Some(Drag {
                        pointer: event.root(),
                        position: card.window.position(),
                        moved: false,
                    }));
                    card.canvas.grab_add();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(app);
        self.canvas.connect_motion_notify_event(move |_, event| {
            if let Some(app) = weak.upgrade() {
                let card = &app.card;
                if let Some(mut drag) = card.drag.get() {
                    let (x, y) = event.root();
                    let dx = (x - drag.pointer.0).round() as i32;
                    let dy = (y - drag.pointer.1).round() as i32;
                    if drag.moved || dx.abs().max(dy.abs()) >= 3 {
                        drag.moved = true;
                        card.drag.set(Some(drag));
                        card.window
                            .move_(drag.position.0 + dx, drag.position.1 + dy);
                    }
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(app);
        self.canvas.connect_button_release_event(move |_, event| {
            if let Some(app) = weak.upgrade() {
                if event.button() == 1 && app.card.finish_drag() {
                    app.card.schedule_save(&app);
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        let weak = Rc::downgrade(app);
        self.window.connect_delete_event(move |_, _| {
            if let Some(app) = weak.upgrade() {
                app.application.quit();
            }
            glib::Propagation::Stop
        });
        if let Some(screen) = WidgetExt::screen(&self.window) {
            for signal in ["monitors-changed", "size-changed"] {
                let weak = Rc::downgrade(app);
                screen.connect_local(signal, false, move |_| {
                    if let Some(app) = weak.upgrade() {
                        app.card.reposition(&app.preview_config());
                    }
                    None
                });
            }
            let canvas = self.canvas.downgrade();
            screen.connect_composited_changed(move |_| {
                if let Some(canvas) = canvas.upgrade() {
                    canvas.queue_draw();
                }
            });
        }
    }

    pub fn update(&self, sample: Sample, cfg: &Config) {
        let mut data = self.data.borrow_mut();
        let elapsed = data
            .sample
            .as_ref()
            .map_or(1., |prev| sample.time - prev.time);
        if data
            .sample
            .as_ref()
            .is_some_and(|prior| prior.network.interface != sample.network.interface)
        {
            data.down.0.clear();
            data.up.0.clear();
            data.maximum = GraphScale::default();
        }
        data.cpu.append(sample.time, sample.cpu);
        data.down.append(sample.time, sample.network.down);
        data.up.append(sample.time, sample.network.up);
        let peak = data
            .down
            .0
            .iter()
            .chain(&data.up.0)
            .filter_map(|(_, value)| *value)
            .fold(0., f64::max);
        data.maximum.update(peak, elapsed);
        data.sample = Some(sample);
        drop(data);
        if let Some(accessible) = self.canvas.accessible() {
            accessible.set_description(&self.summary(cfg));
        }
        self.canvas.queue_draw();
    }

    pub fn interfaces(&self) -> Vec<String> {
        self.data
            .borrow()
            .sample
            .as_ref()
            .map_or_else(Vec::new, |sample| sample.interfaces.clone())
    }

    pub(crate) fn recent_network(&self, generation: u64) -> Option<crate::network::Rate> {
        let data = self.data.borrow();
        let sample = data.sample.as_ref()?;
        (sample.generation == generation
            && crate::metrics::monotonic_time() - sample.time <= crate::network::MAX_GAP)
            .then(|| sample.network.clone())
    }

    fn summary(&self, cfg: &Config) -> String {
        let loc = Locale::from(cfg);
        let readings = self.data.borrow();
        let Some(sample) = &readings.sample else {
            return loc.text("Waiting for the first system sample").into();
        };
        let binary = cfg.appearance.units == "binary";
        let q = |value, rate| loc.number(quantity(value, binary, rate));
        let cpu = sample.cpu.map_or_else(
            || loc.text("Warming up").into(),
            |pct| loc.number(format!("{pct:.0}%")),
        );
        let mut lines = vec![format!("{} · {cpu}", loc.text("CPU"))];
        for (name, metric) in [("Memory", sample.ram), ("System disk", sample.disk)] {
            let amount = metric.map_or_else(
                || loc.text("Unavailable").into(),
                |cap| {
                    format!(
                        "{} · {} {}",
                        loc.number(capacity(cap.used, cap.total, binary)),
                        loc.text("Available"),
                        q(Some(cap.available as f64), false)
                    )
                },
            );
            lines.push(format!("{} · {amount}", loc.text(name)));
        }
        lines.extend([
            format!("{} · {}",loc.text("Filesystem containing"),cfg.disk.path),
            format!("{} · {}     {} · {}",loc.text("Today"),q(sample.usage.daily.map(|v| v as f64),false),
                loc.text("This week"),q(sample.usage.weekly.map(|v| v as f64),false)),
            loc.text("Usage combines download + upload observed while TallyDesklet runs. Closed-app traffic is excluded.").into(),
            loc.text("Daily reset: local midnight. The selected weekday defines the calendar week.").into(),
            format!("{} · {}",loc.text("Week starts on"),loc.text(match cfg.usage.week_start {0=>"Monday",5=>"Saturday",_=>"Sunday"})),
            format!("{} · {} · {}",loc.text("Interface"),sample.network.interface.as_deref().unwrap_or(&cfg.network.interface),
                loc.text(sample.network.status.label())),
            format!("{} · {}     {} · {}",loc.text("Download"),q(sample.network.down,true),
                loc.text("Upload"),q(sample.network.up,true)),
        ]);
        if let Some(day) = sample.usage.started_on {
            lines.push(format!(
                "{} · {}",
                loc.text("Usage tracking started"),
                loc.number(day)
            ));
        }
        if let Some(notice) = &sample.usage.notice {
            lines.push(notice.clone());
        }
        lines.join("\n")
    }

    fn size(cfg: &Config) -> [i32; 2] {
        geometry(cfg).map(|size| (f64::from(size) * cfg.appearance.scale).round() as i32)
    }

    pub fn apply(&self, cfg: &Config) {
        let loc = Locale::from(cfg);
        self.window.set_title(loc.text("TallyDesklet"));
        name(&self.canvas, loc.text("TallyDesklet"));
        let palette = Palette::from(cfg);
        let theme = palette.theme;
        let [w, h] = Self::size(cfg);
        self.canvas.set_size_request(w, h);
        self.fixed.set_size_request(w, h);
        self.window.resize(w, h);
        let px = |n| (f64::from(n) * cfg.appearance.scale).round() as i32;
        self.fixed.move_(
            &self.gear,
            px(if loc.rtl { 14 } else { geometry(cfg)[0] - 42 }),
            px(14),
        );
        self.gear.set_size_request(px(26), px(26));
        self.gear
            .set_image(Some(&icon("gear", theme.muted, px(20))));
        self.gear.set_tooltip_text(Some(loc.text("Settings")));
        name(&self.gear, loc.text("Settings"));
        let above = cfg.window.always_on_top;
        self.window.set_keep_above(false);
        self.window.set_keep_below(false);
        self.window.set_type_hint(if above {
            gdk::WindowTypeHint::Normal
        } else {
            gdk::WindowTypeHint::Desktop
        });
        if above {
            self.window.set_keep_above(true);
        } else {
            self.window.set_keep_below(true);
        }
        if cfg.window.all_workspaces {
            self.window.stick();
        } else {
            self.window.unstick();
        }
        let css = format!("window.tallydesklet {{background:transparent;}}
            .tallydesklet-gear {{background:transparent;border:0;box-shadow:none;padding:0;min-width:0;min-height:0;}}
            .tally-menu {{background:{};color:{};border:1px solid {};padding:6px;}}
            .tally-menu menuitem {{padding:7px 10px;color:{};}}
            .tally-menu menuitem:hover {{background:alpha({},.18);}}",
            theme.background,theme.text,theme.line,theme.text,palette.accent);
        if let Err(error) = self.css.load_from_data(css.as_bytes()) {
            eprintln!("TallyDesklet: {error}");
        }
        self.reposition(cfg);
        self.canvas.queue_draw();
    }

    pub fn reposition(&self, cfg: &Config) {
        let display = WidgetExt::display(&self.window);
        let Some(screen) = WidgetExt::screen(&self.window) else {
            return;
        };
        let monitor = if cfg.window.monitor == "primary" {
            None
        } else {
            (0..display.n_monitors())
                .filter_map(|index| display.monitor(index))
                .find(|monitor| monitor_id(&screen, monitor) == cfg.window.monitor)
        }
        .or_else(|| display.primary_monitor())
        .or_else(|| display.monitor(0));
        if let Some(monitor) = monitor {
            let area = monitor.workarea();
            let [x, y] = place(
                [area.x(), area.y(), area.width(), area.height()],
                Self::size(cfg),
                cfg.window.position,
                cfg.window.margin as i32,
            );
            self.window.move_(x, y);
        }
    }

    fn finish_drag(&self) -> bool {
        if let Some(drag) = self.drag.take() {
            self.canvas.grab_remove();
            drag.moved
        } else {
            false
        }
    }

    pub fn stop_saving(&self) -> bool {
        if let Some(timer) = self.save_timer.take() {
            timer.remove();
            true
        } else {
            false
        }
    }

    pub fn flush_position(&self, app: &App) {
        if self.finish_drag() | self.stop_saving() {
            self.save_position(app);
        }
    }

    fn schedule_save(&self, app: &Rc<App>) {
        self.stop_saving();
        let weak = Rc::downgrade(app);
        self.save_timer.set(Some(glib::timeout_add_local_once(
            Duration::from_millis(150),
            move || {
                if let Some(app) = weak.upgrade() {
                    app.card.save_timer.take();
                    app.card.save_position(&app);
                }
            },
        )));
    }

    fn save_position(&self, app: &App) {
        let (x, y) = self.window.position();
        let display = WidgetExt::display(&self.window);
        let monitor = WidgetExt::screen(&self.window).zip(
            self.window
                .window()
                .and_then(|window| display.monitor_at_window(&window)),
        );
        let monitor = monitor.map_or_else(
            || "primary".into(),
            |(screen, monitor)| monitor_id(&screen, &monitor),
        );
        app.update_window(|window| {
            window.position = Some([x, y]);
            window.monitor = monitor;
        });
    }

    fn context_menu(&self, app: &Rc<App>, event: &gdk::EventButton) {
        let cfg = app.preview_config();
        let loc = Locale::from(&cfg);
        let menu = gtk::Menu::new();
        style(&menu, "tally-menu");
        for (label, action) in [
            ("Settings", App::open_settings as fn(&Rc<App>)),
            ("Reset position", |app: &Rc<App>| app.reset_position()),
            ("Quit", |app: &Rc<App>| app.application.quit()),
        ] {
            let item = gtk::MenuItem::with_label(loc.text(label));
            let weak = Rc::downgrade(app);
            item.connect_activate(move |_| {
                if let Some(app) = weak.upgrade() {
                    action(&app);
                }
            });
            menu.append(&item);
            if label == "Settings" {
                for (label, is_locked, checked) in [
                    ("Lock position", true, cfg.window.locked),
                    ("Always on top", false, cfg.window.always_on_top),
                ] {
                    let toggle = gtk::CheckMenuItem::with_label(loc.text(label));
                    toggle.set_active(checked);
                    let weak = Rc::downgrade(app);
                    toggle.connect_toggled(move |toggle| {
                        if let Some(app) = weak.upgrade() {
                            app.update_window(|window| {
                                if is_locked {
                                    window.locked = toggle.is_active();
                                } else {
                                    window.always_on_top = toggle.is_active();
                                }
                            });
                            app.card.apply(&app.preview_config());
                            app.sync_settings();
                        }
                    });
                    menu.append(&toggle);
                }
            }
        }
        menu.show_all();
        self.menu.replace(Some(menu.clone()));
        menu.popup_at_pointer(Some(event));
    }
}
