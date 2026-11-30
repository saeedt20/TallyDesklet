//! Capture the real GTK renderer with fixed readings and no collector.

use super::*;
use crate::{
    metrics::{Capacity, Sample},
    network::{Rate, Status},
    presentation::THEMES,
    usage::UsageTotals,
};
use gtk::cairo::{Context, Format, ImageSurface};
use std::{
    error::Error,
    fs::{self, File},
    path::Path,
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn render_examples(output: &Path) -> Result<()> {
    gtk::init()?;
    fs::create_dir_all(output)?;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_theme_name(Some("Adwaita"));
        settings.set_gtk_font_name(Some("Sans 10"));
    }
    let application = gtk::Application::new(
        Some("org.tallydesklet.Examples"),
        gio::ApplicationFlags::NON_UNIQUE,
    );
    application.register(gio::Cancellable::NONE)?;
    let profile = tempfile::tempdir()?;
    let config_path = profile.path().join("config.json");
    let mut themes = Vec::new();
    let scenarios = THEMES
        .iter()
        .map(|theme| (theme.id, "en", false, theme.id))
        .chain([
            ("ember", "fa", false, "persian"),
            ("ember", "en", true, "compact"),
        ]);

    for (theme, language, compact, name) in scenarios {
        let mut config = Config::default();
        config.appearance.theme = theme.into();
        config.appearance.scale = 2.0;
        config.appearance.compact = compact;
        config.display.language = language.into();
        let app = App::new(
            &application,
            config.clone(),
            ConfigStore::at(config_path.clone(), None),
            None,
        );
        for second in 0..=60 {
            app.card.update(sample(second as f64), &config);
        }
        let file = match name {
            "ember" => "dark",
            "paper" => "light",
            name => name,
        };
        let surface = capture(&app.card.window, &output.join(format!("{file}.png")))?;
        if name == theme {
            themes.push(surface);
        }
        if matches!(name, "ember" | "persian") {
            app.open_settings();
            let settings = app.settings.borrow().as_ref().unwrap().clone();
            let file = if language == "fa" {
                "settings-fa.png"
            } else {
                "settings.png"
            };
            capture(&settings.dialog, &output.join(file))?;
            if language == "fa" {
                for (page, file) in [
                    ("display", "settings-display.png"),
                    ("desktop", "settings-desktop.png"),
                    ("about", "about-fa.png"),
                ] {
                    settings.preview_page(page);
                    capture(&settings.dialog, &output.join(file))?;
                }
            }
            settings.destroy();
        }
        // The capture window has no live sampler or pending user edits.
        unsafe { app.card.window.destroy() };
        settle();
    }

    let (width, height, gap) = (272, 344, 16);
    let gallery = ImageSurface::create(Format::ARgb32, 3 * width + 4 * gap, 2 * height + 3 * gap)?;
    let cr = Context::new(&gallery)?;
    cr.set_source_rgb(0.08, 0.09, 0.11);
    cr.paint()?;
    for (index, image) in themes.iter().enumerate() {
        let index = index as i32;
        cr.save()?;
        cr.translate(
            (gap + index % 3 * (width + gap)).into(),
            (gap + index / 3 * (height + gap)).into(),
        );
        cr.scale(
            width as f64 / image.width() as f64,
            height as f64 / image.height() as f64,
        );
        cr.set_source_surface(image, 0., 0.)?;
        cr.paint()?;
        cr.restore()?;
    }
    gallery.write_to_png(&mut File::create(output.join("themes.png"))?)?;
    Ok(())
}

fn settle() {
    let context = glib::MainContext::default();
    let deadline = Instant::now() + Duration::from_millis(240);
    while Instant::now() < deadline {
        while context.pending() {
            context.iteration(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn capture(widget: &impl IsA<gtk::Widget>, path: &Path) -> Result<ImageSurface> {
    settle();
    let surface = ImageSurface::create(
        Format::ARgb32,
        widget.allocated_width(),
        widget.allocated_height(),
    )?;
    widget.draw(&Context::new(&surface)?);
    surface.write_to_png(&mut File::create(path)?)?;
    println!("Rendered {}", path.display());
    Ok(surface)
}

fn sample(time: f64) -> Sample {
    let (cpu, down, up) = if time == 60. {
        (8., 2_800., 800.)
    } else {
        (
            5. + 7. * (time * 0.23).sin().abs() + 2. * (time * 0.61).cos().abs(),
            4_000. + 2_500. * (time * 0.17).sin(),
            700. + 600. * (time * 0.31).cos(),
        )
    };
    Sample {
        time,
        cpu: Some(cpu),
        ram: Some(Capacity {
            used: 1_500_000_000,
            total: 8_200_000_000,
            available: 6_700_000_000,
        }),
        disk: Some(Capacity {
            used: 209_900_000_000,
            total: 490_600_000_000,
            available: 280_700_000_000,
        }),
        network: Rate {
            interface: Some("example0".into()),
            down: Some(down),
            up: Some(up),
            status: Status::Ready,
        },
        interfaces: vec!["example0".into()],
        usage: UsageTotals {
            daily: Some(114_000_000),
            weekly: Some(2_100_000_000),
            started_on: chrono::NaiveDate::from_ymd_opt(2026, 10, 10),
            notice: None,
        },
        generation: 0,
    }
}
