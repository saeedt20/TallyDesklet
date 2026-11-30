//! Cairo card drawing shared with native previews of synthetic data.

use crate::{
    config::Config,
    metrics::{Capacity, Sample},
    presentation::{capacity, geometry, quantity, rgb, History, Locale, Palette, Section},
};
use gtk::{cairo, pango};

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
}

pub fn source(cr: &cairo::Context, tint: &str, alpha: f64) {
    let [r, g, b] = rgb(tint);
    cr.set_source_rgba(r, g, b, alpha);
}

pub fn rounded(cr: &cairo::Context, rect: Rect, radius: f64) {
    let Rect { x, y, w, h } = rect;
    let radius = radius.min(w / 2.).min(h / 2.).max(0.);
    let half_pi = std::f64::consts::FRAC_PI_2;
    cr.new_sub_path();
    for (cx, cy, start) in [
        (x + w - radius, y + radius, -1.),
        (x + w - radius, y + h - radius, 0.),
        (x + radius, y + h - radius, 1.),
        (x + radius, y + radius, 2.),
    ] {
        cr.arc(cx, cy, radius, start * half_pi, (start + 1.) * half_pi);
    }
    cr.close_path();
}

#[derive(Clone, Copy, Default)]
pub struct TextStyle {
    pub size: f64,
    pub width: Option<f64>,
    pub bold: bool,
    pub right: bool,
    pub numeric: bool,
}

pub fn paint_text(
    cr: &cairo::Context,
    locale: Locale,
    value: &str,
    at: (f64, f64),
    tint: &str,
    style: TextStyle,
) {
    let TextStyle {
        size,
        width,
        bold,
        right,
        numeric,
    } = style;
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_auto_dir(false);
    layout.context().set_base_dir(if locale.rtl && !numeric {
        pango::Direction::Rtl
    } else {
        pango::Direction::Ltr
    });
    let mut font = pango::FontDescription::new();
    font.set_family(if locale.rtl {
        "Vazirmatn, Sans"
    } else {
        "Sans"
    });
    font.set_absolute_size(size * f64::from(pango::SCALE));
    font.set_weight(if bold {
        pango::Weight::Semibold
    } else {
        pango::Weight::Normal
    });
    layout.set_font_description(Some(&font));
    layout.set_text(value);
    if let Some(width) = width {
        layout.set_width((width.max(1.) * f64::from(pango::SCALE)).round() as i32);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout.set_alignment(if right {
            pango::Alignment::Right
        } else {
            pango::Alignment::Left
        });
    }
    let measured = width.unwrap_or_else(|| f64::from(layout.pixel_size().0));
    cr.move_to(if right { at.0 - measured } else { at.0 }, at.1);
    source(cr, tint, 1.);
    pangocairo::functions::show_layout(cr, &layout);
}

pub fn grid(cr: &cairo::Context, area: Rect, tint: &str) {
    let Rect { x, y, w, h } = area;
    source(cr, tint, 0.24);
    cr.set_line_width(0.6);
    cr.set_dash(&[2., 4.], 0.);
    for i in 1..5 {
        let tick = x + w * f64::from(i) / 5.;
        cr.move_to(tick, y);
        cr.line_to(tick, y + h);
    }
    let _ = cr.stroke();
    cr.set_dash(&[], 0.);
    cr.move_to(x, y + h);
    cr.line_to(x + w, y + h);
    let _ = cr.stroke();
}

fn bar(cr: &cairo::Context, area: Rect, fraction: f64, tint: &str, track: &str, rtl: bool) {
    let Rect { x, y, w, h } = area;
    let count = 36;
    let gap = 2.;
    let segment = (w - gap * f64::from(count - 1)) / f64::from(count);
    for i in 0..count {
        let offset = if rtl { count - 1 - i } else { i };
        let x = x + f64::from(offset) * (segment + gap);
        rounded(cr, Rect::new(x, y, segment, h), 1.);
        source(cr, track, 0.25);
        let _ = cr.fill();
        let amount = (fraction * f64::from(count) - f64::from(i)).clamp(0., 1.);
        if amount > 0. {
            let left = if rtl { x + segment * (1. - amount) } else { x };
            rounded(cr, Rect::new(left, y, segment * amount, h), 1.);
            source(cr, tint, 0.95);
            let _ = cr.fill();
        }
    }
}

fn arrow(cr: &cairo::Context, x: f64, y: f64, tint: &str, down: bool) {
    source(cr, tint, 1.);
    cr.set_line_width(1.8);
    let (start, end, delta) = if down {
        (y, y + 16., -5.)
    } else {
        (y + 16., y, 5.)
    };
    cr.move_to(x, start);
    cr.line_to(x, end);
    cr.move_to(x - 5., end + delta);
    cr.line_to(x, end);
    cr.line_to(x + 5., end + delta);
    let _ = cr.stroke();
}

enum Line {
    Filled,
    Dashed,
}

struct Plot<'a> {
    cr: &'a cairo::Context,
    area: Rect,
    now: f64,
    maximum: f64,
}

impl Plot<'_> {
    fn draw(&self, history: &History, tint: &str, line: Line) {
        let cr = self.cr;
        let Rect { x, y, w, h } = self.area;
        let _ = cr.save();
        cr.rectangle(x, y, w, h);
        cr.clip();
        let mut segment = Vec::new();
        let mut previous = None;
        for &(time, value) in &history.0 {
            if value.is_none() || previous.is_some_and(|last| time - last > crate::network::MAX_GAP)
            {
                self.segment(&segment, tint, &line);
                segment.clear();
            }
            if let Some(value) = value {
                segment.push((
                    x + w * (1. - (self.now - time) / 60.),
                    y + h * (1. - (value / self.maximum).clamp(0., 1.)),
                ));
            }
            previous = Some(time);
        }
        self.segment(&segment, tint, &line);
        let _ = cr.restore();
    }

    fn segment(&self, points: &[(f64, f64)], tint: &str, line: &Line) {
        let Some(&(first_x, first_y)) = points.first() else {
            return;
        };
        let cr = self.cr;
        if matches!(line, Line::Filled) && points.len() > 1 {
            let bottom = self.area.y + self.area.h;
            cr.move_to(first_x, bottom);
            for &(x, y) in points {
                cr.line_to(x, y);
            }
            cr.line_to(points.last().unwrap().0, bottom);
            cr.close_path();
            source(cr, tint, 0.10);
            let _ = cr.fill();
        }
        cr.move_to(first_x, first_y);
        for &(x, y) in points.iter().skip(1) {
            cr.line_to(x, y);
        }
        cr.set_line_width(1.5);
        if matches!(line, Line::Dashed) {
            cr.set_dash(&[3., 3.], 0.);
        }
        source(cr, tint, 1.);
        let _ = cr.stroke();
    }
}

pub struct CardData<'a> {
    pub sample: Option<&'a Sample>,
    pub cpu: &'a History,
    pub down: &'a History,
    pub up: &'a History,
    pub maximum: f64,
}

struct Face<'a> {
    cr: &'a cairo::Context,
    config: &'a Config,
    locale: Locale,
    palette: Palette,
    binary: bool,
    compact: bool,
    pad: f64,
    end: f64,
}

impl Face<'_> {
    fn label(&self, value: &str, x: f64, y: f64, tint: &str, style: TextStyle) {
        paint_text(
            self.cr,
            self.locale,
            &self.locale.number(self.locale.text(value)),
            (x, y),
            tint,
            style,
        );
    }

    fn value(&self, value: &str, x: f64, y: f64, tint: &str, mut style: TextStyle) {
        style.numeric = true;
        paint_text(
            self.cr,
            self.locale,
            &self.locale.number(value),
            (x, y),
            tint,
            style,
        );
    }

    fn start(&self) -> f64 {
        if self.locale.rtl {
            self.end
        } else {
            self.pad
        }
    }
    fn far(&self) -> f64 {
        if self.locale.rtl {
            self.pad
        } else {
            self.end
        }
    }
    fn center(&self) -> f64 {
        (self.end + self.pad) / 2.
    }
    fn span(&self) -> f64 {
        self.end - self.pad
    }

    fn divider(&self, top: f64, bottom: f64) {
        let cr = self.cr;
        source(cr, self.palette.theme.line, 0.4);
        cr.move_to(self.center(), top);
        cr.line_to(self.center(), bottom);
        let _ = cr.stroke();
    }

    fn cpu(&self, y: f64, data: &CardData<'_>, now: f64) {
        let rtl = self.locale.rtl;
        let theme = &self.palette.theme;
        self.label(
            "CPU",
            self.start(),
            y + 8.,
            theme.muted,
            TextStyle {
                size: 12.,
                right: rtl,
                ..TextStyle::default()
            },
        );
        let reading = data
            .sample
            .and_then(|sample| sample.cpu)
            .map_or_else(|| "—".into(), |pct| format!("{pct:.0}%"));
        self.value(
            &reading,
            self.start(),
            y + 26.,
            theme.text,
            TextStyle {
                size: if self.compact { 30. } else { 36. },
                right: rtl,
                bold: true,
                width: Some(94.),
                ..TextStyle::default()
            },
        );
        let plot = Rect::new(
            if rtl { self.pad } else { self.pad + 110. },
            y + 22.,
            self.span() - 110.,
            if self.compact { 23. } else { 34. },
        );
        grid(self.cr, plot, theme.line);
        Plot {
            cr: self.cr,
            area: plot,
            now,
            maximum: 100.,
        }
        .draw(data.cpu, &self.palette.accent, Line::Filled);
        if !self.compact {
            self.label(
                "60 s",
                plot.x + plot.w,
                y + 58.,
                theme.muted,
                TextStyle {
                    size: 8.,
                    right: true,
                    ..TextStyle::default()
                },
            );
        }
    }

    fn storage(&self, y: f64, section: Section, reading: Option<Capacity>, sampled: bool) {
        let rtl = self.locale.rtl;
        let theme = &self.palette.theme;
        self.label(
            section.label(),
            self.start(),
            y + 9.,
            theme.muted,
            TextStyle {
                size: if self.compact { 12. } else { 12.5 },
                right: rtl,
                width: Some(92.),
                ..TextStyle::default()
            },
        );
        let threshold = if matches!(section, Section::Ram) {
            self.config.alerts.ram_percent
        } else {
            self.config.alerts.disk_percent
        } as f64;
        let amount = reading.map_or_else(
            || {
                if sampled {
                    self.locale.text("Unavailable").to_owned()
                } else {
                    "—".into()
                }
            },
            |reading| capacity(reading.used, reading.total, self.binary),
        );
        let percent = reading.map_or_else(
            || "—".into(),
            |reading| format!("{:.0}%", reading.fraction() * 100.),
        );
        let tint = if reading.is_some_and(|reading| reading.fraction() * 100. >= threshold) {
            self.palette.warning
        } else {
            &self.palette.accent
        };
        self.value(
            &amount,
            if rtl { self.pad + 46. } else { self.end - 46. },
            y + 10.,
            theme.text,
            TextStyle {
                size: 10.5,
                right: !rtl,
                width: Some(self.span() - 145.),
                ..TextStyle::default()
            },
        );
        self.value(
            &percent,
            self.far(),
            y + 8.,
            tint,
            TextStyle {
                size: 13.,
                right: !rtl,
                width: Some(42.),
                bold: true,
                ..TextStyle::default()
            },
        );
        bar(
            self.cr,
            Rect::new(
                self.pad,
                y + if self.compact { 30. } else { 36. },
                self.span(),
                7.,
            ),
            reading.map_or(0., Capacity::fraction),
            tint,
            theme.line,
            rtl,
        );
    }

    fn columns(&self, first: bool) -> (f64, f64) {
        let right = first == self.locale.rtl;
        if right {
            (self.center() + 10., self.end)
        } else {
            (self.pad, self.center() - 10.)
        }
    }

    fn network(&self, y: f64, data: &CardData<'_>, now: f64) {
        let rtl = self.locale.rtl;
        let theme = &self.palette.theme;
        self.label(
            "Network",
            self.start(),
            y + 8.,
            theme.text,
            TextStyle {
                size: 13.,
                right: rtl,
                bold: true,
                ..TextStyle::default()
            },
        );
        let rate = data.sample.map(|sample| &sample.network);
        let status = rate.map_or("Warming up", |rate| rate.status.label());
        if status != "Ready" {
            self.label(
                status,
                self.far(),
                y + 10.,
                theme.muted,
                TextStyle {
                    size: 10.,
                    right: !rtl,
                    width: Some(145.),
                    ..TextStyle::default()
                },
            );
        }
        for (down, label, tint) in [
            (true, "Download", self.palette.accent.as_str()),
            (false, "Upload", theme.secondary),
        ] {
            let (left, right) = self.columns(down);
            arrow(
                self.cr,
                if rtl { right - 6. } else { left + 6. },
                y + 34.,
                tint,
                down,
            );
            self.label(
                label,
                if rtl { right - 22. } else { left + 22. },
                y + 32.,
                theme.muted,
                TextStyle {
                    size: 10.5,
                    right: rtl,
                    ..TextStyle::default()
                },
            );
            let speed = rate.and_then(|rate| if down { rate.down } else { rate.up });
            self.value(
                &quantity(speed, self.binary, true),
                if rtl { right } else { left },
                y + 49.,
                theme.text,
                TextStyle {
                    size: if self.compact { 16. } else { 19. },
                    right: rtl,
                    bold: true,
                    width: Some(self.span() / 2. - 12.),
                    ..TextStyle::default()
                },
            );
        }
        self.divider(y + 35., y + 68.);
        let plot = Rect::new(
            self.pad,
            y + if self.compact { 70. } else { 77. },
            self.span(),
            if self.compact { 9. } else { 18. },
        );
        grid(self.cr, plot, theme.line);
        let plot = Plot {
            cr: self.cr,
            area: plot,
            now,
            maximum: data.maximum,
        };
        plot.draw(data.down, &self.palette.accent, Line::Filled);
        plot.draw(data.up, theme.secondary, Line::Dashed);
    }

    fn usage(&self, y: f64, height: f64, data: &CardData<'_>) {
        let rtl = self.locale.rtl;
        let theme = &self.palette.theme;
        for (today, label) in [(true, "Today"), (false, "This week")] {
            let (left, right) = self.columns(today);
            let x = if rtl { right } else { left };
            let amount = data.sample.and_then(|sample| {
                if today {
                    sample.usage.daily
                } else {
                    sample.usage.weekly
                }
            });
            self.label(
                label,
                x,
                y + 9.,
                theme.muted,
                TextStyle {
                    size: 11.,
                    right: rtl,
                    ..TextStyle::default()
                },
            );
            self.value(
                &quantity(amount.map(|amount| amount as f64), self.binary, false),
                x,
                y + 27.,
                theme.text,
                TextStyle {
                    size: if self.compact { 16. } else { 20. },
                    right: rtl,
                    bold: true,
                    width: Some(self.span() / 2. - 12.),
                    ..TextStyle::default()
                },
            );
        }
        self.divider(y + 12., y + height - 15.);
    }
}

pub fn draw(cr: &cairo::Context, cfg: &Config, data: CardData<'_>, composited: bool) {
    let [width, height] = geometry(cfg).map(f64::from);
    let palette = Palette::from(cfg);
    let theme = palette.theme;
    let _ = cr.save();
    cr.set_operator(cairo::Operator::Source);
    source(cr, theme.background, if composited { 0. } else { 1. });
    let _ = cr.paint();
    cr.set_operator(cairo::Operator::Over);
    cr.scale(cfg.appearance.scale, cfg.appearance.scale);
    rounded(cr, Rect::new(0.5, 0.5, width - 1., height - 1.), 20.);
    source(
        cr,
        theme.background,
        if composited {
            cfg.appearance.background_opacity
        } else {
            1.
        },
    );
    let _ = cr.fill_preserve();
    source(cr, theme.line, 0.6);
    cr.set_line_width(0.7);
    let _ = cr.stroke();
    source(cr, theme.text, 0.09);
    cr.move_to(24., 1.);
    cr.line_to(width - 24., 1.);
    let _ = cr.stroke();
    let face = Face {
        cr,
        config: cfg,
        locale: Locale::from(cfg),
        palette,
        binary: cfg.appearance.units == "binary",
        compact: cfg.appearance.compact,
        pad: 18.,
        end: width - 18.,
    };
    face.value(
        "TallyDesklet",
        face.start(),
        15.,
        theme.text,
        TextStyle {
            size: 18.,
            right: face.locale.rtl,
            bold: true,
            width: Some(width - 74.),
            ..TextStyle::default()
        },
    );
    let now = data.sample.map_or(0., |sample| sample.time);
    let mut y = 56.;
    for section in Section::ALL
        .into_iter()
        .filter(|section| section.visible(cfg))
    {
        let height = f64::from(section.height(face.compact));
        source(cr, theme.line, 0.4);
        cr.set_line_width(0.6);
        cr.move_to(face.pad, y - 1.);
        cr.line_to(face.end, y - 1.);
        let _ = cr.stroke();
        match section {
            Section::Cpu => face.cpu(y, &data, now),
            Section::Ram => face.storage(
                y,
                section,
                data.sample.and_then(|sample| sample.ram),
                data.sample.is_some(),
            ),
            Section::Disk => face.storage(
                y,
                section,
                data.sample.and_then(|sample| sample.disk),
                data.sample.is_some(),
            ),
            Section::Network => face.network(y, &data, now),
            Section::Usage => face.usage(y, height, &data),
        }
        y += height;
    }
    let _ = cr.restore();
}
