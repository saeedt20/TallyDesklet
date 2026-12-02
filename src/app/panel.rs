//! Session-bus bridge for Xfce Generic Monitor. The helper never starts GTK
//! or collects its own readings.

use super::{App, APP_ID};
use crate::{
    config::Config,
    network::Rate,
    presentation::{quantity, Locale},
};
use gtk::{gio, glib, glib::thread_guard::ThreadGuard, glib::variant::ToVariant};
use std::{rc::Rc, sync::Mutex};

const PATH: &str = "/org/tallydesklet/Widget/Panel";
const INTERFACE: &str = "org.tallydesklet.Widget.Panel";
const XML: &str = r#"
    <node><interface name="org.tallydesklet.Widget.Panel">
      <method name="Read">
        <arg name="text" type="s" direction="out"/>
        <arg name="tooltip" type="s" direction="out"/>
      </method>
    </interface></node>
"#;

pub(super) fn export(
    bus: &gio::DBusConnection,
    app: &Rc<App>,
) -> Result<gio::RegistrationId, glib::Error> {
    let node = gio::DBusNodeInfo::for_xml(XML)?;
    let interface = node.lookup_interface(INTERFACE).expect("panel interface");
    // GIO dispatches on the registration thread's main context. Its Rust
    // callback still requires Send + Sync, so guard the GTK reference.
    let app = Mutex::new(ThreadGuard::new(Rc::downgrade(app)));
    bus.register_object(
        PATH,
        &interface,
        move |_, _, _, _, _, _, invocation| {
            let app = app.lock().unwrap().get_ref().upgrade();
            let readings = app
                .map(|app| {
                    let config = app.config.borrow();
                    if !config.display.panel_meter {
                        return (String::new(), String::new());
                    }
                    let rate = app
                        .collector
                        .borrow()
                        .as_ref()
                        .and_then(|collector| app.card.recent_network(collector.generation))
                        .unwrap_or_default();
                    display(&config, &rate)
                })
                .unwrap_or_default();
            invocation.return_value(Some(&readings.to_variant()));
        },
        |_, _, _, _, _| ().to_variant(),
        |_, _, _, _, _, _| false,
    )
}

fn display(config: &Config, rate: &Rate) -> (String, String) {
    let locale = Locale::from(config);
    let binary = config.appearance.units == "binary";
    let down = locale.number(quantity(rate.down, binary, true));
    let up = locale.number(quantity(rate.up, binary, true));
    let (down, up) = if locale.rtl {
        // Keep quantities intact inside each right-to-left arrow/value pair.
        (
            format!("\u{2067}↓\u{a0}\u{2066}{down}\u{2069}\u{2069}"),
            format!("\u{2067}↑\u{a0}\u{2066}{up}\u{2069}\u{2069}"),
        )
    } else {
        (format!("↓\u{a0}{down}"), format!("↑\u{a0}{up}"))
    };
    let text = if locale.rtl {
        format!("\u{2067}{down}  {up}\u{2069}")
    } else {
        format!("{down}  {up}")
    };
    let tooltip = format!(
        "{} · {}\n{} {down}\n{} {up}",
        locale.text("TallyDesklet"),
        locale.text(rate.status.label()),
        locale.text("Download"),
        locale.text("Upload"),
    );
    (text, tooltip)
}

pub(super) fn read() -> String {
    let result = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|bus| {
        bus.call_sync(
            Some(APP_ID),
            PATH,
            INTERFACE,
            "Read",
            None,
            Some(glib::VariantTy::new("(ss)").expect("panel reply type")),
            gio::DBusCallFlags::NO_AUTO_START,
            500,
            gio::Cancellable::NONE,
        )
    });
    let (text, tooltip) = result
        .ok()
        .and_then(|value| value.get::<(String, String)>())
        .unwrap_or_default();
    format!(
        "<txt>{}</txt><tool>{}</tool>",
        glib::markup_escape_text(&text),
        glib::markup_escape_text(&tooltip)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Status;

    #[test]
    fn displays_live_rates_in_preferred_units_and_marks_missing_samples() {
        let mut config = Config::default();
        let reading = Rate {
            down: Some(2048.),
            up: Some(0.),
            status: Status::Ready,
            ..Rate::default()
        };
        assert_eq!(
            display(&config, &reading).0,
            "↓\u{a0}2.0 KB/s  ↑\u{a0}0 B/s"
        );
        config.display.language = "fa".into();
        config.appearance.units = "binary".into();
        let (text, tool) = display(&config, &reading);
        assert!(text.contains("۲٫۰ KiB/s"));
        assert!(tool.contains("تالی‌دسکلت"));
        assert!(display(&config, &Rate::default())
            .1
            .contains("در حال آماده‌سازی"));
    }
}
