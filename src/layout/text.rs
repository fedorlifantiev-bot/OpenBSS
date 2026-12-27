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
        font.set_family(&s["font-family"].replace(['"', '\'', '\0'], ""));
        let scale = pango::SCALE as f64;
        font.set_absolute_size(size.min(1024.) * scale);
        use pango::Weight;
        font.set_weight(match s["font-weight"].parse::<u16>().unwrap_or(400) {
            0..=149 => Weight::Thin,
            150..=249 => Weight::Ultralight,
            250..=349 => Weight::Light,
            350..=449 => Weight::Normal,
            450..=549 => Weight::Medium,
            550..=649 => Weight::Semibold,
            650..=749 => Weight::Bold,
            750..=849 => Weight::Ultrabold,
            _ => Weight::Heavy,
        });
        font.set_style(match s["font-style"].as_str() {
            "italic" => pango::Style::Italic,
            "oblique" => pango::Style::Oblique,
            _ => pango::Style::Normal,
        });
        let attrs = pixels(&s["letter-spacing"], None).map(|spacing| {
            let attrs = pango::AttrList::new();
            attrs.insert(pango::AttrInt::new_letter_spacing(
                (spacing.clamp(-1024., 1024.) * scale) as i32,
            ));
            attrs
        });
        self.0.set_attributes(attrs.as_ref());
        self.0.set_font_description(Some(&font));
        self.0.set_text(text);
        &self.0
    }
    pub fn width(&self, s: &ComputedStyle, text: &str) -> f64 {
        let size = pixels(&s["font-size"], None).unwrap_or(16.);
        if size == 0. {
            return 0.;
        }
        let spacing = if text == " " {
            pixels(&s["word-spacing"], None).unwrap_or(0.)
        } else {
            0.
        };
        self.prepare(s, text).size().0 as f64 / pango::SCALE as f64 * (size / 1024.).max(1.)
            + spacing
    }
}
