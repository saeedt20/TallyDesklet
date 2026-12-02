//! Native settings with reversible preview and explicit Apply.

use super::{
    icon, name,
    render::{self, Rect, TextStyle},
    style, widget_direction,
};
use crate::{
    app::App,
    config::{Config, Window},
    presentation::{hex, theme, Locale, Palette, Section, THEMES},
};
use gtk::{gdk, glib, pango, prelude::*};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Appearance,
    Display,
    Monitoring,
    Desktop,
    Alerts,
    About,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Display,
        Self::Monitoring,
        Self::Desktop,
        Self::Alerts,
        Self::About,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Display => "display",
            Self::Monitoring => "monitoring",
            Self::Desktop => "desktop",
            Self::Alerts => "alerts",
            Self::About => "about",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Display => "Display & language",
            Self::Monitoring => "Monitoring",
            Self::Desktop => "Desktop & startup",
            Self::Alerts => "Alerts",
            Self::About => "About",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Display => "language",
            Self::Monitoring => "monitor",
            Self::Desktop => "desktop",
            Self::Alerts => "bell",
            Self::About => "info",
        }
    }
}

pub struct Settings {
    pub dialog: gtk::Dialog,
    app: Weak<App>,
    draft: RefCell<Config>,
    startup: Cell<bool>,
    page: Cell<Page>,
    header: gtk::HeaderBar,
    body: gtk::Box,
    sidebar: gtk::Box,
    stack: gtk::Stack,
    nav: RefCell<Vec<(Page, gtk::Button, gtk::Image)>>,
    tiles: RefCell<Vec<gtk::DrawingArea>>,
    accent: RefCell<Option<(gtk::Switch, gtk::ColorButton)>>,
    window_options: RefCell<Option<[gtk::Switch; 3]>>,
    status: gtk::Label,
    close: gtk::Button,
    apply: gtk::Button,
    provider: gtk::CssProvider,
    compact_nav: bool,
    updating: Cell<bool>,
    preview_timer: Cell<Option<glib::SourceId>>,
    bound_timer: Cell<Option<glib::SourceId>>,
}

impl Settings {
    pub fn new(app: &Rc<App>) -> Rc<Self> {
        let config = app.config.borrow().clone();
        let loc = Locale::from(&config);
        let dialog = gtk::Dialog::builder()
            .title(loc.text("TallyDesklet Settings"))
            .transient_for(&app.card.window)
            .application(&app.application)
            .window_position(gtk::WindowPosition::CenterOnParent)
            .build();
        style(&dialog, "tally-settings");
        let header = gtk::HeaderBar::new();
        header.set_show_close_button(true);
        dialog.set_titlebar(Some(&header));
        let display = WidgetExt::display(&dialog);
        let monitor = app
            .card
            .window
            .window()
            .and_then(|window| display.monitor_at_window(&window))
            .or_else(|| display.primary_monitor())
            .or_else(|| display.monitor(0));
        let (width, height) = monitor.map_or((1024, 768), |monitor| {
            let area = monitor.workarea();
            (area.width(), area.height())
        });
        dialog.set_default_size((width - 64).clamp(320, 750), (height - 100).clamp(280, 620));
        let compact_nav = width < 850;
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dialog.content_area().pack_start(&body, true, true, 0);
        let status = gtk::Label::new(None);
        status.set_xalign(0.);
        status.set_line_wrap(true);
        status.set_line_wrap_mode(pango::WrapMode::WordChar);
        status.set_max_width_chars(50);
        status.set_no_show_all(true);
        status.set_margin_start(12);
        status.set_margin_end(12);
        status.set_margin_top(5);
        status.set_margin_bottom(5);
        style(&status, "hint");
        dialog.content_area().pack_end(&status, false, false, 0);
        let apply = dialog
            .add_button(loc.text("_Apply"), gtk::ResponseType::Apply)
            .downcast::<gtk::Button>()
            .expect("GTK dialog button");
        style(&apply, "suggested-action");
        let close = dialog
            .add_button(loc.text("_Close"), gtk::ResponseType::Close)
            .downcast::<gtk::Button>()
            .expect("GTK dialog button");
        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 6);
        sidebar.set_margin_start(10);
        sidebar.set_margin_end(10);
        sidebar.set_margin_top(12);
        sidebar.set_margin_bottom(12);
        sidebar.set_size_request(if compact_nav { 44 } else { 164 }, -1);
        style(&sidebar, "sidebar");
        let nav_scroll = scroll(&sidebar);
        body.pack_start(&nav_scroll, false, false, 0);
        let stack = gtk::Stack::new();
        stack.set_vhomogeneous(false);
        stack.set_hhomogeneous(false);
        stack.set_transition_duration(180);
        body.pack_start(&stack, true, true, 0);
        let provider = gtk::CssProvider::new();
        if let Some(screen) = WidgetExt::screen(&dialog) {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let settings = Rc::new(Self {
            dialog,
            app: Rc::downgrade(app),
            draft: RefCell::new(config),
            startup: Cell::new(app.autostart.enabled()),
            page: Cell::new(Page::Appearance),
            header,
            body,
            sidebar,
            stack,
            nav: RefCell::default(),
            tiles: RefCell::default(),
            accent: RefCell::new(None),
            window_options: RefCell::new(None),
            status,
            close,
            apply,
            provider,
            compact_nav,
            updating: Cell::new(false),
            preview_timer: Cell::new(None),
            bound_timer: Cell::new(None),
        });
        settings.connect();
        settings.build();
        settings.dialog.show_all();
        if let Some(message) = app.notice.borrow().as_ref() {
            settings.status(message);
        }
        settings
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.dialog.connect_response(move |_, response| {
            if let Some(settings) = weak.upgrade() {
                if response == gtk::ResponseType::Apply {
                    settings.apply();
                } else {
                    settings.request_close();
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.dialog.connect_delete_event(move |_, _| {
            if let Some(settings) = weak.upgrade() {
                settings.request_close();
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(self);
        self.dialog.connect_key_press_event(move |_, e| {
            weak.upgrade()
                .map_or(glib::Propagation::Proceed, |settings| settings.key(e))
        });
        let weak = Rc::downgrade(self);
        self.dialog.connect_configure_event(move |_, _| {
            if let Some(settings) = weak.upgrade() {
                let pending = settings.bound_timer.take();
                if pending.is_some() {
                    settings.bound_timer.set(pending);
                } else {
                    let weak = Rc::downgrade(&settings);
                    settings
                        .bound_timer
                        .set(Some(glib::idle_add_local_once(move || {
                            if let Some(settings) = weak.upgrade() {
                                settings.bound_timer.take();
                                settings.clamp();
                            }
                        })));
                }
            }
            false
        });
        let weak = Rc::downgrade(self);
        self.dialog.connect_destroy(move |dialog| {
            if let Some(settings) = weak.upgrade() {
                settings.cancel_timers();
                if let Some(screen) = WidgetExt::screen(dialog) {
                    gtk::StyleContext::remove_provider_for_screen(&screen, &settings.provider);
                }
                if let Some(app) = settings.app.upgrade() {
                    app.close_settings();
                }
            }
        });
    }

    fn cancel_timers(&self) {
        for id in [self.preview_timer.take(), self.bound_timer.take()]
            .into_iter()
            .flatten()
        {
            id.remove();
        }
    }

    fn clamp(&self) {
        let Some(window) = self.dialog.window() else {
            return;
        };
        let Some(monitor) = WidgetExt::display(&self.dialog).monitor_at_window(&window) else {
            return;
        };
        let area = monitor.workarea();
        let frame = window.frame_extents();
        let [x, y] = crate::presentation::place(
            [area.x(), area.y(), area.width(), area.height()],
            [frame.width(), frame.height()],
            Some([frame.x(), frame.y()]),
            0,
        );
        if (x, y) != (frame.x(), frame.y()) {
            let (old_x, old_y) = self.dialog.position();
            self.dialog
                .move_(old_x + x - frame.x(), old_y + y - frame.y());
        }
    }

    fn locale(&self) -> Locale {
        Locale::from(&*self.draft.borrow())
    }

    fn build(self: &Rc<Self>) {
        let loc = self.locale();
        gtk::Widget::set_default_direction(widget_direction(loc.rtl));
        for child in self.sidebar.children() {
            self.sidebar.remove(&child);
        }
        for child in self.stack.children() {
            self.stack.remove(&child);
        }
        self.nav.borrow_mut().clear();
        self.tiles.borrow_mut().clear();

        self.dialog.set_title(loc.text("TallyDesklet Settings"));
        self.header
            .set_title(Some(loc.text("TallyDesklet Settings")));
        self.close.set_label(loc.text("_Close"));
        self.close.set_use_underline(true);
        self.apply.set_label(loc.text("_Apply"));
        self.apply.set_use_underline(true);
        let brand = gtk::Label::new(Some(if self.compact_nav {
            loc.text("TD")
        } else {
            loc.text("TallyDesklet")
        }));
        style(&brand, "brand");
        self.sidebar.pack_start(&brand, false, false, 8);

        for page in Page::ALL {
            let b = gtk::Button::new();
            style(&b, "nav");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let image = gtk::Image::new();
            row.pack_start(&image, false, false, 2);
            if !self.compact_nav {
                let title = label(loc.text(page.title()));
                title.set_max_width_chars(18);
                row.pack_start(&title, true, true, 0);
            }
            b.add(&row);
            name(&b, loc.text(page.title()));
            b.set_tooltip_text(Some(loc.text(page.title())));
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(settings) = weak.upgrade() {
                    settings.show_page(page);
                }
            });
            self.sidebar.pack_start(&b, false, false, 0);
            self.nav.borrow_mut().push((page, b, image));

            let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
            content.set_border_width(16);
            let heading = label(loc.text(page.title()));
            style(&heading, "page-title");
            content.pack_start(&heading, false, false, 0);
            match page {
                Page::Appearance => self.appearance(&content),
                Page::Display => self.display(&content),
                Page::Monitoring => self.monitoring(&content),
                Page::Desktop => self.desktop(&content),
                Page::Alerts => self.alerts(&content),
                Page::About => self.about(&content),
            }
            self.stack.add_named(&scroll(&content), page.id());
        }
        self.sidebar.pack_end(
            &gtk::Label::new(Some(&loc.number(env!("CARGO_PKG_VERSION")))),
            false,
            false,
            8,
        );

        self.show_page(self.page.get());
        self.update_style();
        self.body.show_all();
        self.apply.grab_default();
    }

    fn appearance(self: &Rc<Self>, page: &gtk::Box) {
        self.hint(
            page,
            "Display changes preview immediately. Close restores your saved preferences.",
        );
        let tiles = gtk::FlowBox::new();
        tiles.set_selection_mode(gtk::SelectionMode::None);
        tiles.set_min_children_per_line(1);
        tiles.set_max_children_per_line(2);
        tiles.set_homogeneous(true);
        tiles.set_column_spacing(8);
        tiles.set_row_spacing(8);
        for choice in THEMES {
            let tile = gtk::Button::new();
            style(&tile, "theme-tile");
            name(&tile, self.locale().text(choice.name));
            let canvas = gtk::DrawingArea::new();
            canvas.set_size_request(146, 94);
            let weak = Rc::downgrade(self);
            canvas.connect_draw(move |canvas, cr| {
                if let Some(settings) = weak.upgrade() {
                    let [w, h] =
                        [canvas.allocated_width(), canvas.allocated_height()].map(f64::from);
                    let loc = settings.locale();
                    let current = theme(&settings.draft.borrow().appearance.theme);
                    draw_tile(cr, loc, choice, w, h, current.id == choice.id);
                }
                glib::Propagation::Proceed
            });
            tile.add(&canvas);
            let weak = Rc::downgrade(self);
            tile.connect_clicked(move |_| {
                if let Some(settings) = weak.upgrade() {
                    settings.choose_theme(choice.id);
                }
            });
            self.tiles.borrow_mut().push(canvas);
            tiles.add(&tile);
        }
        page.pack_start(&tiles, false, false, 0);
        let a = self.draft.borrow().appearance.clone();
        let controls = group(page);
        self.slider(
            &controls,
            "Background opacity",
            (0.35, 1., 0.05, 2),
            a.background_opacity,
            true,
            |c, value| c.appearance.background_opacity = value,
        );
        self.slider(
            &controls,
            "Widget scale",
            (0.75, 2., 0.25, 2),
            a.scale,
            true,
            |c, value| c.appearance.scale = value,
        );
        self.toggle(&controls, "Compact layout", a.compact, true, |c, value| {
            c.appearance.compact = value
        });
        self.toggle(
            &controls,
            "Reduce motion",
            a.reduced_motion,
            true,
            |c, value| c.appearance.reduced_motion = value,
        );
        let group = group(page);
        let custom = self.toggle(
            &group,
            "Custom accent color",
            a.custom_accent,
            true,
            |c, value| c.appearance.custom_accent = value,
        );
        let color = gtk::ColorButton::with_rgba(
            &gdk::RGBA::parse(&a.accent_color).expect("validated accent"),
        );
        color.set_title(self.locale().text("Accent color"));
        color.set_use_alpha(false);
        color.set_sensitive(a.custom_accent);
        let weak = Rc::downgrade(self);
        color.connect_color_set(move |color| {
            if let Some(settings) = weak.upgrade() {
                let rgba = color.rgba();
                settings.draft.borrow_mut().appearance.accent_color =
                    hex([rgba.red(), rgba.green(), rgba.blue()]);
                settings.changed(true);
            }
        });
        self.row(&group, "Accent color", &color);
        self.accent.replace(Some((custom, color)));
        self.button(page, "Restore theme colors", |settings| {
            let id = theme(&settings.draft.borrow().appearance.theme).id;
            settings.choose_theme(id);
        });
    }

    fn display(self: &Rc<Self>, page: &gtk::Box) {
        let cfg = self.draft.borrow().clone();
        let g = group(page);
        self.combo(
            &g,
            "Language",
            [("en", "English"), ("fa", "فارسی")],
            &cfg.display.language,
            true,
            |c, value| c.display.language = value.into(),
        );
        self.combo(
            &g,
            "Numerals",
            [
                ("auto", "Automatic"),
                ("latin", "Latin"),
                ("persian", "Persian"),
            ],
            &cfg.display.digits,
            true,
            |c, value| c.display.digits = value.into(),
        );
        self.combo(
            &g,
            "Units",
            [
                ("decimal", "Decimal · GB, MB/s"),
                ("binary", "Binary · GiB, MiB/s"),
            ],
            &cfg.appearance.units,
            true,
            |c, value| c.appearance.units = value.into(),
        );
        self.hint(page, "Visible sections");
        let g = group(page);
        for section in Section::ALL {
            let control = gtk::Switch::new();
            control.set_active(section.visible(&cfg));
            self.row(&g, section.label(), &control);
            let weak = Rc::downgrade(self);
            control.connect_active_notify(move |control| {
                let Some(settings) = weak.upgrade() else {
                    return;
                };
                if settings.updating.get() {
                    return;
                }
                let mut draft = settings.draft.borrow_mut();
                section.set_visible(&mut draft, control.is_active());
                if !draft.display.any_visible() {
                    section.set_visible(&mut draft, true);
                    drop(draft);
                    settings.updating.set(true);
                    control.set_active(true);
                    settings.updating.set(false);
                    settings.status(settings.locale().text("Keep at least one section visible."));
                } else {
                    drop(draft);
                    settings.changed(true);
                }
            });
        }
    }

    fn monitoring(self: &Rc<Self>, page: &gtk::Box) {
        let cfg = self.draft.borrow().clone();
        let loc = self.locale();
        let g = group(page);
        let timing = [("0.5", "0.5"), ("1", "1"), ("2", "2"), ("5", "5")].map(|(id, n)| {
            (
                id,
                format!(
                    "{} {}",
                    loc.number(n),
                    if loc.rtl { "ثانیه" } else { "seconds" }
                ),
            )
        });
        self.combo(
            &g,
            "Refresh interval",
            timing,
            &cfg.sampling.interval_seconds.to_string(),
            false,
            |c, value| c.sampling.interval_seconds = value.parse().unwrap_or(1.),
        );
        let mut interfaces = self
            .app
            .upgrade()
            .map_or_else(Vec::new, |app| app.card.interfaces());
        if interfaces.is_empty() {
            // The first settings opening may precede the first worker result.
            interfaces = crate::network::counters()
                .map_or_else(|_| Vec::new(), |snapshot| snapshot.into_keys().collect());
        }
        let saved = cfg.network.interface.as_str();
        if saved != "auto" && !interfaces.iter().any(|name| name == saved) {
            interfaces.push(saved.into());
        }
        interfaces.sort();
        let interface = gtk::ComboBoxText::new();
        interface.append(Some("auto"), loc.text("Automatic · routed interface"));
        for id in interfaces {
            interface.append(Some(&id), &id);
        }
        interface.set_active_id(Some(saved));
        self.row(&g, "Network interface", &interface);
        let weak = Rc::downgrade(self);
        interface.connect_changed(move |interface| {
            if let (Some(settings), Some(id)) = (weak.upgrade(), interface.active_id()) {
                settings.draft.borrow_mut().network.interface = id.to_string();
                settings.changed(false);
            }
        });
        self.toggle(
            &g,
            "Panel network meter",
            cfg.display.panel_meter,
            false,
            |c, value| {
                c.display.panel_meter = value;
            },
        );
        self.combo(
            &g,
            "Week starts on",
            [("5", "Saturday"), ("6", "Sunday"), ("0", "Monday")],
            &cfg.usage.week_start.to_string(),
            false,
            |c, value| c.usage.week_start = value.parse().unwrap_or(6),
        );

        let path = gtk::Entry::new();
        path.set_text(&cfg.disk.path);
        path.set_width_chars(14);
        path.set_max_width_chars(20);
        path.set_direction(gtk::TextDirection::Ltr);
        let weak = Rc::downgrade(self);
        path.connect_changed(move |path| {
            if let Some(settings) = weak.upgrade() {
                settings.draft.borrow_mut().disk.path = path.text().to_string();
                settings.changed(false);
            }
        });
        name(&path, loc.text("Disk path"));
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        line.pack_start(&path, true, true, 0);
        let browse = gtk::Button::with_label(loc.text("Choose folder"));
        let weak = Rc::downgrade(self);
        let input = path.clone();
        browse.connect_clicked(move |_| {
            if let Some(settings) = weak.upgrade() {
                settings.choose_folder(&input);
            }
        });
        line.pack_end(&browse, false, false, 0);
        self.row(&g, "Disk path", &line);
        self.hint(
            page,
            "In Xfce Generic Monitor, use tallydesklet --panel-meter and turn off its label.",
        );
        self.hint(
            page,
            "Disk: capacity of the filesystem containing this path, not read/write speed.",
        );
        self.hint(page,"Usage combines download + upload observed while TallyDesklet runs. Closed-app traffic is excluded.");
        self.hint(
            page,
            "Daily reset: local midnight. The selected weekday defines the calendar week.",
        );
    }

    fn desktop(self: &Rc<Self>, page: &gtk::Box) {
        let window = self.draft.borrow().window.clone();
        let g = group(page);
        let locked = self.toggle(&g, "Lock position", window.locked, false, |c, value| {
            c.window.locked = value
        });
        let above = self.toggle(
            &g,
            "Always on top",
            window.always_on_top,
            false,
            |c, value| c.window.always_on_top = value,
        );
        let workspaces = self.toggle(
            &g,
            "Show on all workspaces",
            window.all_workspaces,
            false,
            |c, value| c.window.all_workspaces = value,
        );
        self.window_options
            .replace(Some([locked, above, workspaces]));
        let login = gtk::Switch::new();
        login.set_active(self.startup.get());
        let available = self
            .app
            .upgrade()
            .is_some_and(|app| app.autostart.available());
        login.set_sensitive(available);
        self.row(&g, "Start at login", &login);
        let weak = Rc::downgrade(self);
        login.connect_active_notify(move |login| {
            if let Some(settings) = weak.upgrade() {
                settings.startup.set(login.is_active());
                settings.changed(false);
            }
        });
        if !available {
            self.hint(
                page,
                "Install the .deb to enable a stable login startup command.",
            );
        }
        self.button(page, "Reset position", |settings| {
            if let Some(app) = settings.app.upgrade() {
                app.reset_position();
            }
        });
    }

    fn alerts(self: &Rc<Self>, page: &gtk::Box) {
        let a = self.draft.borrow().alerts.clone();
        self.hint(
            page,
            "Notifications are optional and require TallyDesklet to be running.",
        );
        let g = group(page);
        self.toggle(&g, "Enable notifications", a.enabled, false, |c, value| {
            c.alerts.enabled = value
        });
        self.toggle(&g, "Memory warning", a.ram, false, |c, value| {
            c.alerts.ram = value
        });
        self.slider(
            &g,
            "Memory threshold",
            (50., 99., 1., 0),
            a.ram_percent as f64,
            false,
            |c, v| c.alerts.ram_percent = v.round() as i64,
        );
        self.toggle(&g, "Disk warning", a.disk, false, |c, value| {
            c.alerts.disk = value
        });
        self.slider(
            &g,
            "Disk threshold",
            (50., 99., 1., 0),
            a.disk_percent as f64,
            false,
            |c, v| c.alerts.disk_percent = v.round() as i64,
        );
        self.hint(
            page,
            "Warn after 60 seconds above the threshold. At most once per metric in 10 minutes.",
        );
    }

    fn about(&self, page: &gtk::Box) {
        let loc = self.locale();
        let title = label(loc.text("TallyDesklet"));
        style(&title, "page-title");
        page.pack_start(&title, false, false, 0);
        self.hint(page, &loc.number(env!("CARGO_PKG_VERSION")));
        self.hint(
            page,
            "All measurements and preferences stay on your computer.",
        );
        for (title, url) in [
            (
                "GitHub repository",
                "https://github.com/saeedt20/TallyDesklet",
            ),
            (
                "Report an issue",
                "https://github.com/saeedt20/TallyDesklet/issues",
            ),
        ] {
            page.pack_start(
                &gtk::LinkButton::with_label(url, loc.text(title)),
                false,
                false,
                0,
            );
        }
        self.hint(page, "Credits & licenses");
        self.hint(page, "Created by saeedt20 · MIT license");
        self.hint(
            page,
            "Vazirmatn by the Vazirmatn Project Authors · SIL Open Font License 1.1",
        );
    }

    fn row(&self, g: &gtk::Box, key: &str, control: &impl IsA<gtk::Widget>) {
        let loc = self.locale();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.set_border_width(9);
        let title = label(loc.text(key));
        title.set_mnemonic_widget(Some(control));
        row.pack_start(&title, true, true, 0);
        row.pack_end(control, false, false, 0);
        control.set_valign(gtk::Align::Center);
        name(control, loc.text(key));
        g.pack_start(&row, false, false, 0);
    }

    fn hint(&self, page: &gtk::Box, key: &str) {
        let text = label(self.locale().text(key));
        style(&text, "hint");
        page.pack_start(&text, false, false, 0);
    }

    fn button(self: &Rc<Self>, page: &gtk::Box, key: &str, action: impl Fn(&Rc<Self>) + 'static) {
        let button = gtk::Button::with_label(self.locale().text(key));
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(settings) = weak.upgrade() {
                action(&settings);
            }
        });
        page.pack_start(&button, false, false, 0);
    }

    fn toggle(
        self: &Rc<Self>,
        g: &gtk::Box,
        key: &str,
        value: bool,
        preview: bool,
        edit: fn(&mut Config, bool),
    ) -> gtk::Switch {
        let toggle = gtk::Switch::new();
        toggle.set_active(value);
        self.row(g, key, &toggle);
        let weak = Rc::downgrade(self);
        toggle.connect_active_notify(move |toggle| {
            if let Some(settings) = weak.upgrade().filter(|settings| !settings.updating.get()) {
                edit(&mut settings.draft.borrow_mut(), toggle.is_active());
                settings.changed(preview);
            }
        });
        toggle
    }

    fn combo(
        self: &Rc<Self>,
        g: &gtk::Box,
        key: &str,
        options: impl IntoIterator<Item = (&'static str, impl AsRef<str>)>,
        value: &str,
        preview: bool,
        edit: fn(&mut Config, &str),
    ) {
        let combo = gtk::ComboBoxText::new();
        let loc = self.locale();
        for (id, label) in options {
            combo.append(Some(id), loc.text(label.as_ref()));
        }
        combo.set_active_id(Some(value));
        self.row(g, key, &combo);
        let weak = Rc::downgrade(self);
        combo.connect_changed(move |combo| {
            if let (Some(settings), Some(id)) = (weak.upgrade(), combo.active_id()) {
                let before = settings.locale();
                edit(&mut settings.draft.borrow_mut(), &id);
                if before != settings.locale() {
                    settings.build();
                }
                settings.changed(preview);
            }
        });
    }

    fn slider(
        self: &Rc<Self>,
        g: &gtk::Box,
        key: &str,
        (min, max, step, digits): (f64, f64, f64, i32),
        value: f64,
        preview: bool,
        edit: fn(&mut Config, f64),
    ) {
        let area = gtk::Box::new(gtk::Orientation::Vertical, 3);
        area.set_border_width(9);
        let title = label(self.locale().text(key));
        let control = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
        control.set_value(value);
        control.set_digits(digits);
        control.set_hexpand(true);
        control.set_flippable(true);
        title.set_mnemonic_widget(Some(&control));
        name(&control, self.locale().text(key));
        area.pack_start(&title, false, false, 0);
        area.pack_start(&control, false, false, 0);
        g.pack_start(&area, false, false, 0);
        let weak = Rc::downgrade(self);
        control.connect_format_value(move |_, value| {
            let label = format!("{value:.precision$}", precision = digits as usize);
            weak.upgrade()
                .map_or(label.clone(), |settings| settings.locale().number(label))
        });
        let weak = Rc::downgrade(self);
        control.connect_value_changed(move |control| {
            if let Some(settings) = weak.upgrade() {
                edit(&mut settings.draft.borrow_mut(), control.value());
                settings.changed(preview);
            }
        });
    }

    fn choose_theme(self: &Rc<Self>, id: &str) {
        let selected = theme(id);
        {
            let a = &mut self.draft.borrow_mut().appearance;
            a.theme = selected.id.into();
            a.accent_color = selected.accent.into();
            a.custom_accent = false;
        }
        if let Some((toggle, color)) = self.accent.borrow().as_ref() {
            self.updating.set(true);
            toggle.set_active(false);
            color.set_rgba(&gdk::RGBA::parse(selected.accent).unwrap());
            self.updating.set(false);
        }
        self.changed(true);
    }

    fn choose_folder(&self, input: &gtk::Entry) {
        let loc = self.locale();
        let chooser = gtk::FileChooserDialog::new(
            Some(loc.text("Choose folder")),
            Some(&self.dialog),
            gtk::FileChooserAction::SelectFolder,
        );
        chooser.add_buttons(&[
            (loc.text("Cancel"), gtk::ResponseType::Cancel),
            (loc.text("Choose"), gtk::ResponseType::Accept),
        ]);
        if Path::new(input.text().as_str()).is_dir() {
            chooser.set_filename(Path::new(input.text().as_str()));
        }
        if chooser.run() == gtk::ResponseType::Accept {
            if let Some(path) = chooser
                .filename()
                .and_then(|path| path.into_os_string().into_string().ok())
            {
                input.set_text(&path);
            }
        }
        // The modal run has completed and the chooser has no remaining callers.
        unsafe {
            chooser.destroy();
        }
    }

    fn changed(self: &Rc<Self>, preview: bool) {
        if self.updating.get() {
            return;
        }
        self.status(self.locale().text("Preview only · press Apply to save"));
        if preview {
            self.update_style();
            for tile in self.tiles.borrow().iter() {
                tile.queue_draw();
            }
            if let Some(id) = self.preview_timer.take() {
                id.remove();
            }
            let weak = Rc::downgrade(self);
            self.preview_timer.set(Some(glib::timeout_add_local_once(
                Duration::from_millis(120),
                move || {
                    if let Some(settings) = weak.upgrade() {
                        settings.preview_timer.take();
                        if let Some(app) = settings.app.upgrade() {
                            app.preview(Some(settings.draft.borrow().clone()));
                        }
                    }
                },
            )));
        }
    }

    #[cfg(feature = "previews")]
    pub(crate) fn preview_page(&self, id: &str) {
        if let Some(page) = Page::ALL.into_iter().find(|page| page.id() == id) {
            self.show_page(page);
        }
    }

    fn show_page(&self, page: Page) {
        self.page.set(page);
        self.stack.set_visible_child_name(page.id());
        for (key, button, _) in self.nav.borrow().iter() {
            let style = button.style_context();
            if *key == page {
                style.add_class("active");
            } else {
                style.remove_class("active");
            }
        }
    }

    pub fn status(&self, message: &str) {
        self.status.set_text(message);
        self.status.show();
    }

    pub fn sync_window(&self, window: &Window) {
        self.draft.borrow_mut().window.clone_from(window);
        self.updating.set(true);
        if let Some(controls) = self.window_options.borrow().as_ref() {
            for (control, value) in
                controls
                    .iter()
                    .zip([window.locked, window.always_on_top, window.all_workspaces])
            {
                control.set_active(value);
            }
        }
        self.updating.set(false);
    }

    fn dirty(&self, app: &App) -> bool {
        let current = app.config.borrow();
        let mut draft = self.draft.borrow().clone();
        draft.window.position = current.window.position;
        draft.window.monitor.clone_from(&current.window.monitor);
        draft != *current || self.startup.get() != app.autostart.enabled()
    }

    fn request_close(&self) {
        if let Some(app) = self.app.upgrade().filter(|app| self.dirty(app)) {
            drop(app);
            let loc = self.locale();
            let confirm = gtk::MessageDialog::new(
                Some(&self.dialog),
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Question,
                gtk::ButtonsType::None,
                loc.text("Unsaved changes"),
            );
            confirm.add_buttons(&[
                (loc.text("Keep editing"), gtk::ResponseType::Cancel),
                (loc.text("Discard changes"), gtk::ResponseType::Accept),
            ]);
            confirm.set_default_response(gtk::ResponseType::Cancel);
            let response = confirm.run();
            // This transient is finished, and the response has already been read.
            unsafe {
                confirm.destroy();
            }
            if response != gtk::ResponseType::Accept {
                return;
            }
        }
        self.destroy();
    }

    pub fn destroy(&self) {
        // All references to this dialog are released by the destroy handler.
        unsafe {
            self.dialog.destroy();
        }
    }

    fn apply(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let config = self.draft.borrow().clone();
        let loc = Locale::from(&config);
        let path = Path::new(&config.disk.path);
        if !path.is_absolute() || !path.exists() {
            self.show_page(Page::Monitoring);
            self.status(loc.text(
                "Choose an existing absolute path. Its containing filesystem will be measured.",
            ));
            return;
        }
        if let Err(error) = app.apply(config, self.startup.get()) {
            self.status(&format!(
                "{} · {error}",
                loc.text("Could not save preferences")
            ));
        } else {
            if let Some(id) = self.preview_timer.take() {
                id.remove();
            }
            self.draft.replace(app.config.borrow().clone());
            self.status(loc.text("Preferences applied."));
        }
    }

    fn key(&self, event: &gdk::EventKey) -> glib::Propagation {
        use gdk::keys::constants as key;
        if event.keyval() == key::Escape {
            self.request_close();
            return glib::Propagation::Stop;
        }
        if event.state().contains(gdk::ModifierType::MOD1_MASK) {
            match event.keyval().to_lower() {
                key::a => self.apply(),
                key::d => self.show_page(Page::Desktop),
                code @ (key::t | key::l) if self.page.get() == Page::Desktop => {
                    if let Some(controls) = self.window_options.borrow().as_ref() {
                        let control = &controls[usize::from(code == key::t)];
                        control.set_active(!control.is_active());
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    }

    fn update_style(&self) {
        let draft = self.draft.borrow();
        let palette = Palette::from(&*draft);
        let ThemeColors {
            bg,
            panel,
            fg,
            muted,
            line,
        } = ThemeColors::from(&palette);
        let accent = &palette.accent;
        let gtk_motion =
            gtk::Settings::default().is_some_and(|settings| settings.is_gtk_enable_animations());
        let motion = gtk_motion && !draft.appearance.reduced_motion;
        let duration = if motion { 150 } else { 0 };
        let font = if draft.display.language == "fa" {
            "Vazirmatn, Sans"
        } else {
            "Sans"
        };
        self.stack.set_transition_type(if motion {
            gtk::StackTransitionType::Crossfade
        } else {
            gtk::StackTransitionType::None
        });
        for (page, _, image) in self.nav.borrow().iter() {
            let icon = icon(page.icon(), muted, 18);
            if let Some(pixbuf) = icon.pixbuf() {
                image.set_from_pixbuf(Some(&pixbuf));
            }
        }
        if let Some((_, color)) = self.accent.borrow().as_ref() {
            color.set_sensitive(draft.appearance.custom_accent);
        }
        let css = format!(
            r#"
.tally-settings {{background:{bg};color:{fg};font-family:{font};font-size:13px;}}
.tally-settings decoration {{background:{bg};border:1px solid {line};box-shadow:none;}}
.tally-settings headerbar {{background:{panel};color:{fg};border:none;box-shadow:none;}}
.tally-settings label {{color:{fg};}}
.tally-settings .hint {{color:{muted};font-size:11px;}}
.tally-settings .brand {{font-size:17px;font-weight:600;}}
.tally-settings .page-title {{font-size:22px;font-weight:600;}}
.tally-settings .sidebar,.tally-settings .group {{background:{panel};border-radius:12px;}}
.tally-settings button {{background:{panel};color:{fg};border:1px solid alpha({line},.5);border-radius:8px;padding:6px 9px;box-shadow:none;text-shadow:none;transition:background-color {duration}ms ease,border-color {duration}ms ease;}}
.tally-settings button:hover {{background:mix({panel},{accent},.13);border-color:{accent};}}
.tally-settings button:focus {{outline:2px solid {accent};outline-offset:1px;}}
.tally-settings button.nav {{background:transparent;border-color:transparent;padding:7px 2px;}}
.tally-settings button.nav.active {{background:alpha({accent},.17);border-color:alpha({accent},.5);}}
.tally-settings button.theme-tile {{background:transparent;border:none;padding:0;}}
.tally-settings flowboxchild {{padding:0;}}
.tally-settings button.suggested-action {{background:{accent};color:{bg};border-color:{accent};font-weight:600;}}
.tally-settings button.suggested-action label {{color:{bg};}}
.tally-settings entry,.tally-settings combobox button {{background:{bg};color:{fg};border-color:alpha({line},.6);}}
.tally-settings switch {{background:{line};border:none;}}
.tally-settings switch:checked {{background:{accent};}}
.tally-settings switch slider {{background:{fg};border:none;}}
.tally-settings scale trough {{background:{line};min-height:4px;border:none;}}
.tally-settings scale highlight,.tally-settings scale slider {{background:{accent};border:none;}}
"#
        );
        if let Err(error) = self.provider.load_from_data(css.as_bytes()) {
            eprintln!("TallyDesklet: {error}");
        }
    }
}

struct ThemeColors {
    bg: &'static str,
    panel: &'static str,
    fg: &'static str,
    muted: &'static str,
    line: &'static str,
}

impl From<&Palette> for ThemeColors {
    fn from(palette: &Palette) -> Self {
        let t = palette.theme;
        Self {
            bg: t.background,
            panel: t.panel,
            fg: t.text,
            muted: t.muted,
            line: t.line,
        }
    }
}

fn group(page: &gtk::Box) -> gtk::Box {
    let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
    style(&group, "group");
    page.pack_start(&group, false, false, 0);
    group
}

fn label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(pango::WrapMode::WordChar);
    label.set_max_width_chars(44);
    label
}

fn scroll(content: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_overlay_scrolling(false);
    scroll.add(content);
    scroll
}

fn draw_tile(
    cr: &gtk::cairo::Context,
    locale: Locale,
    t: crate::presentation::Theme,
    w: f64,
    h: f64,
    selected: bool,
) {
    render::rounded(cr, Rect::new(1., 1., w - 2., h - 2.), 11.);
    render::source(cr, t.background, 1.);
    let _ = cr.fill_preserve();
    render::source(
        cr,
        if selected { t.accent } else { t.line },
        if selected { 1. } else { 0.5 },
    );
    cr.set_line_width(if selected { 2. } else { 0.7 });
    let _ = cr.stroke();
    let x = if locale.rtl { w - 13. } else { 13. };
    render::paint_text(
        cr,
        locale,
        locale.text(t.name),
        (x, 9.),
        t.text,
        TextStyle {
            size: 12.,
            right: locale.rtl,
            bold: true,
            width: Some(w - 44.),
            ..TextStyle::default()
        },
    );
    if selected {
        render::paint_text(
            cr,
            locale,
            "✓",
            (if locale.rtl { 13. } else { w - 25. }, 9.),
            t.accent,
            TextStyle {
                size: 12.,
                ..TextStyle::default()
            },
        );
    }
    render::grid(cr, Rect::new(13., 33., w - 26., 20.), t.line);
    render::source(cr, t.accent, 1.);
    cr.set_line_width(1.6);
    cr.move_to(13., 45.2);
    for (i, value) in [0.72, 0.25, 0.6, 0.55, 0.65, 0.38, 0.75, 0.6, 0.72, 0.65]
        .into_iter()
        .enumerate()
    {
        cr.line_to(13. + (w - 26.) * (i + 1) as f64 / 10., 34. + value * 16.);
    }
    let _ = cr.stroke();
    render::paint_text(
        cr,
        locale,
        locale.text(t.description),
        (x, 65.),
        t.muted,
        TextStyle {
            size: 9.,
            right: locale.rtl,
            width: Some(w - 26.),
            ..TextStyle::default()
        },
    );
}
