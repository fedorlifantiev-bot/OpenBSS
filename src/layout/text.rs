use super::geometry::pixels;
use crate::css::ComputedStyle;
use pangocairo::pango::{self, prelude::FontMapExt};

pub(super) fn line_height(style: &ComputedStyle) -> f64 {
    let font = pixels(&style["font-size"], None).unwrap_or(16.);
    let line = &style["line-height"];
    pixels(line, None).unwrap_or_else(|| font * line.parse::<f64>().unwrap_or(1.2))
}

pub(crate) struct Measure(pango::Layout);
impl Measure {
    pub fn new() -> Self {
        let context = pangocairo::FontMap::default().create_context();
        Self(pango::Layout::new(&context))
    }
    pub fn prepare(&self, s: &ComputedStyle, text: &str) -> &pango::Layout {
        let size = pixels(&s["font-size"], None).unwrap_or(16.);
        let mut font = pango::FontDescription::new();
        font.set_family(&s["font-family"].replace(['"', '\''], ""));
        let scale = pango::SCALE as f64;
        font.set_absolute_size(size.min(1024.) * scale);
        if s["font-weight"].parse::<u16>().unwrap_or(400) >= 600 {
            font.set_weight(pango::Weight::Bold);
        }
        if s["font-style"] != "normal" {
            font.set_style(pango::Style::Italic);
        }
        self.0.set_font_description(Some(&font));
        self.0.set_text(text);
        &self.0
    }
    pub fn width(&self, s: &ComputedStyle, text: &str) -> f64 {
        let size = pixels(&s["font-size"], None).unwrap_or(16.);
        if size == 0. {
            return 0.;
        }
        self.prepare(s, text).size().0 as f64 / pango::SCALE as f64 * (size / 1024.).max(1.)
    }
}
