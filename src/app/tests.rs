use super::*;
use gtk::glib::variant::ToVariant;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATION_INTERFACE: &str = r#"
    <node><interface name="org.freedesktop.Notifications">
      <method name="Notify">
        <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
        <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/>
        <arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/>
      </method>
    </interface></node>
"#;

fn iterate_until(predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(6);
    let context = glib::MainContext::default();
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "GTK or D-Bus operation timed out"
        );
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn find<T: IsA<gtk::Widget>>(root: &gtk::Widget, name: &str) -> Option<T> {
    if let Ok(widget) = root.clone().downcast::<T>() {
        if widget.accessible().and_then(|obj| obj.name()).as_deref() == Some(name) {
            return Some(widget);
        }
    }
    root.downcast_ref::<gtk::Container>()?
        .children()
        .iter()
        .find_map(|child| find(child, name))
}

fn native_close_button(widget: &gtk::Widget) -> Option<gtk::Widget> {
    let style = widget.style_context();
    if style.has_class("titlebutton") && style.has_class("close") {
        return Some(widget.clone());
    }
    let mut found = None;
    widget.downcast_ref::<gtk::Container>()?.forall(|child| {
        if found.is_none() {
            found = native_close_button(child);
        }
    });
    found
}

fn check_titlebar(dialog: &gtk::Dialog, rtl: bool) {
    let header = dialog.titlebar().unwrap();
    let expected = ui::widget_direction(rtl);
    iterate_until(|| {
        let Some(close) = native_close_button(&header) else {
            return false;
        };
        close.direction() == expected
            && close
                .translate_coordinates(dialog, 0, 0)
                .is_some_and(|(x, _)| (x < dialog.allocated_width() / 2) == rtl)
    });
}

#[test]
#[ignore = "requires a private graphical session, D-Bus and XDG profile"]
fn gtk_settings_and_notifications() {
    assert_eq!(std::env::var("TALLYDESKLET_GUI_TESTS").as_deref(), Ok("1"));
    gtk::init().unwrap();
    gtk::Settings::default()
        .unwrap()
        .set_property("gtk-decoration-layout", ":minimize,maximize,close");
    let application = gtk::Application::new(
        Some("org.tallydesklet.Smoke"),
        gio::ApplicationFlags::NON_UNIQUE,
    );
    application.register(gio::Cancellable::NONE).unwrap();
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("config.json");
    let store = ConfigStore::at(path.clone(), None);
    let app = App::new(&application, Config::default(), store, None);

    app.open_settings();
    let settings = app.settings.borrow().as_ref().unwrap().clone();
    let root = settings.dialog.upcast_ref();
    check_titlebar(&settings.dialog, false);
    find::<gtk::Switch>(root, "Compact layout")
        .unwrap()
        .set_active(true);
    iterate_until(|| app.preview_config().appearance.compact);
    assert!(!app.config.borrow().appearance.compact);
    assert!(!path.exists());

    let confirm = glib::idle_add_local(move || {
        if let Some(prompt) = gtk::Window::list_toplevels()
            .into_iter()
            .find_map(|window| {
                window
                    .downcast::<gtk::MessageDialog>()
                    .ok()
                    .filter(WidgetExt::is_visible)
            })
        {
            prompt.response(gtk::ResponseType::Accept);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    settings.dialog.response(gtk::ResponseType::Close);
    if app.settings.borrow().is_some() {
        confirm.remove();
        panic!("Discard did not close settings");
    }
    assert!(!app.preview_config().appearance.compact);
    app.open_settings();
    let settings = app.settings.borrow().as_ref().unwrap().clone();
    let root = settings.dialog.upcast_ref();
    find::<gtk::ComboBoxText>(root, "Language")
        .unwrap()
        .set_active_id(Some("fa"));
    iterate_until(|| app.preview_config().display.language == "fa");
    assert_eq!(settings.dialog.direction(), gtk::TextDirection::Rtl);
    check_titlebar(&settings.dialog, true);
    assert_eq!(app.config.borrow().display.language, "en");

    let loc = Locale::from(&app.preview_config());
    for page in [
        "Appearance",
        "Display & language",
        "Monitoring",
        "Desktop & startup",
        "Alerts",
        "About",
    ] {
        let tab = find::<gtk::Button>(root, loc.text(page)).unwrap();
        tab.clicked();
        assert_eq!(tab.direction(), gtk::TextDirection::Rtl);
    }
    let brand = find::<gtk::Label>(root, "تالی‌دسکلت").unwrap();
    assert_eq!(brand.direction(), gtk::TextDirection::Rtl);
    let panel = find::<gtk::Switch>(root, loc.text("Panel network meter")).unwrap();
    assert_eq!(panel.direction(), gtk::TextDirection::Rtl);
    panel.set_active(true);
    assert!(!app.config.borrow().display.panel_meter);
    let disk = find::<gtk::Entry>(root, loc.text("Disk path")).unwrap();
    assert_eq!(disk.direction(), gtk::TextDirection::Ltr);
    disk.set_text("relative");
    settings.dialog.response(gtk::ResponseType::Apply);
    assert!(!path.exists());
    let literal = home.path().join("space matters ");
    std::fs::create_dir(&literal).unwrap();
    disk.set_text(literal.to_str().unwrap());
    settings.dialog.response(gtk::ResponseType::Apply);
    let saved = ConfigStore::at(path, None).load().unwrap().0;
    assert_eq!(saved.display.language, "fa");
    assert!(saved.display.panel_meter);
    assert_eq!(saved.disk.path, literal.to_str().unwrap());
    settings.destroy();

    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let acquired = ready.clone();
    let owner = gio::bus_own_name_on_connection(
        &bus,
        NOTIFICATIONS,
        gio::BusNameOwnerFlags::NONE,
        move |_, _| acquired.store(true, Ordering::Relaxed),
        |_, _| (),
    );
    iterate_until(|| ready.load(Ordering::Relaxed));
    let payload = Arc::new(Mutex::new(Vec::new()));
    let recorded = payload.clone();
    let xml = gio::DBusNodeInfo::for_xml(NOTIFICATION_INTERFACE).unwrap();
    let registration = bus
        .register_object(
            "/org/freedesktop/Notifications",
            &xml.lookup_interface(NOTIFICATIONS).unwrap(),
            move |_, _, _, _, _, params, invocation| {
                recorded.lock().unwrap().push(params);
                invocation.return_value(Some(&(42u32,).to_variant()));
            },
            |_, _, _, _, _| false.to_variant(),
            |_, _, _, _, _, _| false,
        )
        .unwrap();

    app.notify(Metric::Ram, 95);
    assert!(app.notifications.borrow().is_empty());
    let mut config = app.config.borrow().clone();
    config.alerts.enabled = true;
    config.alerts.ram = true;
    app.apply(config, false).unwrap();
    app.notify(Metric::Ram, 95);
    iterate_until(|| app.notifications.borrow().is_empty());
    let calls = payload.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].child_value(3).str(),
        Some(loc.text("High memory usage"))
    );
    assert!(calls[0].child_value(4).str().unwrap().contains("۹۵"));
    drop(calls);
    bus.unregister_object(registration).unwrap();
    gio::bus_unown_name(owner);
    app.stop();
    // No sampler or state is outstanding.
    unsafe { app.card.window.destroy() };
}
