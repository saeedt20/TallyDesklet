pub mod card;
pub mod render;
pub mod settings;

use gtk::{gdk, prelude::*};
use std::{
    ffi::{c_char, c_int, c_void, CString},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

pub fn widget_direction(rtl: bool) -> gtk::TextDirection {
    if rtl {
        gtk::TextDirection::Rtl
    } else {
        gtk::TextDirection::Ltr
    }
}

pub fn localize_direction(widget: &impl IsA<gtk::Widget>, rtl: bool) {
    widget.set_direction(widget_direction(
        rtl && !widget.style_context().has_class("literal"),
    ));
    if let Some(container) = widget.as_ref().downcast_ref::<gtk::Container>() {
        for child in container.children() {
            localize_direction(&child, rtl);
        }
    }
}

pub fn style(widget: &impl IsA<gtk::Widget>, class: &str) {
    widget.style_context().add_class(class);
}

pub fn name(widget: &impl IsA<gtk::Widget>, value: &str) {
    if let Some(accessible) = widget.accessible() {
        accessible.set_name(value);
    }
}

pub fn monitor_id(screen: &gdk::Screen, monitor: &gdk::Monitor) -> String {
    use gtk::glib::translate::{from_glib_full, ToGlibPtr};
    extern "C" {
        fn gdk_screen_get_monitor_plug_name(
            screen: *mut gdk::ffi::GdkScreen,
            monitor: i32,
        ) -> *mut c_char;
    }
    let display = screen.display();
    for index in 0..display.n_monitors() {
        if display.monitor(index).as_ref() == Some(monitor) {
            // GTK/GDK owns the screen; the returned connector name is newly allocated.
            let name: Option<gtk::glib::GString> = unsafe {
                from_glib_full(gdk_screen_get_monitor_plug_name(
                    screen.to_glib_none().0,
                    index,
                ))
            };
            return name.map_or_else(|| format!("monitor-{index}"), |name| name.to_string());
        }
    }
    "primary".into()
}

fn assets() -> PathBuf {
    if let Ok(binary) = std::env::current_exe() {
        if let Some(bin) = binary.parent().filter(|parent| parent.ends_with("bin")) {
            let installed = bin.join("../share/tallydesklet/data");
            if installed.is_dir() || bin == Path::new("/usr/bin") {
                return installed;
            }
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

#[link(name = "fontconfig")]
extern "C" {
    fn FcConfigGetCurrent() -> *mut c_void;
    fn FcConfigAppFontAddFile(config: *mut c_void, file: *const c_char) -> c_int;
}

pub fn register_fonts() {
    let directory = assets().join("fonts/vazirmatn");
    for name in ["Vazirmatn-Regular.ttf", "Vazirmatn-SemiBold.ttf"] {
        if let Ok(path) = CString::new(directory.join(name).as_os_str().as_bytes()) {
            // Fontconfig retains font registrations in this process and copies the path.
            unsafe {
                let config = FcConfigGetCurrent();
                if !config.is_null() {
                    FcConfigAppFontAddFile(config, path.as_ptr());
                }
            }
        }
    }
    pangocairo::FontMap::default().changed();
}

pub fn icon(symbol: &str, tint: &str, size: i32) -> gtk::Image {
    use std::{collections::HashMap, sync::LazyLock};
    static PATHS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../data/symbols.json")).expect("bundled symbols")
    });
    let image = gtk::Image::new();
    if let (Ok(loader), Some(path)) = (
        gtk::gdk_pixbuf::PixbufLoader::with_type("svg"),
        PATHS.get(symbol),
    ) {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24"><g fill="none" stroke="{tint}" stroke-width="1.65" stroke-linejoin="round" stroke-linecap="round">{path}</g></svg>"#
        );
        if loader.write(svg.as_bytes()).is_ok() && loader.close().is_ok() {
            image.set_from_pixbuf(loader.pixbuf().as_ref());
            return image;
        }
    }
    image.set_from_icon_name(Some("emblem-system-symbolic"), gtk::IconSize::Menu);
    image
}
