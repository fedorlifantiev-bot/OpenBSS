//! Shared Cairo painting for the GTK viewport and headless PNG exports.
use crate::{
    Document, NodeId,
    css::{self, ComputedStyle, StyleMap, Stylesheet},
    layout::{self, BoxKind, ImageSizes, LayoutBox, Measure, Rect},
};
use cairo::{Context, Format, ImageSurface};
use gtk4::{
    gdk_pixbuf::{Pixbuf, PixbufLoader},
    prelude::*,
};
use std::{collections::HashMap, f64::consts::FRAC_PI_2, fs, path::Path};

pub struct Page {
    pub doc: Document,
    pub styles: StyleMap,
    sizes: ImageSizes,
    images: HashMap<NodeId, Pixbuf>,
}

fn decode(data: &[u8]) -> Option<Pixbuf> {
    let format = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(&[255, 216, 255]) {
        "jpeg"
    } else {
        return None;
    };
    let loader = PixbufLoader::with_type(format).ok()?;
    loader.connect_size_prepared(|loader, w, h| {
        if i64::from(w) * i64::from(h) > 32_000_000 {
            loader.set_size(1, 1);
        }
    });
    let result = loader.write(data);
    loader.close().ok()?;
    result.ok()?;
    loader.pixbuf()
}

fn local_image(base: &Path, src: &str) -> Option<Pixbuf> {
    let file = base.join(src).canonicalize().ok()?;
    if !file.starts_with(base) {
        return None;
    }
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 24 * 1024 * 1024 {
        return None;
    }
    decode(&fs::read(file).ok()?)
}

impl Page {
    /// A base directory enables local images. Without it only embedded demo assets are available.
    pub fn new(doc: Document, extra: &[Stylesheet], base: Option<&Path>) -> Self {
        let styles = css::compute(&doc, extra);
        let mut images = HashMap::new();
        let mut sizes = ImageSizes::new();
        let mut cache = HashMap::new();
        let dir = base.and_then(|p| p.canonicalize().ok());
        for id in doc.by_tag("img") {
            let Some(src) = doc.node(id).attr("src") else {
                continue;
            };
            let picture = cache
                .entry(src.to_owned())
                .or_insert_with(|| match (base, src) {
                    (None, "lake.jpg") => decode(include_bytes!("../lake.jpg")),
                    (None, "peak.png") => decode(include_bytes!("../peak.png")),
                    _ => local_image(dir.as_ref()?, src),
                });
            if let Some(p) = picture {
                sizes.insert(id, (p.width() as f64, p.height() as f64));
                images.insert(id, p.clone());
            }
        }
        Self {
            doc,
            styles,
            images,
            sizes,
        }
    }
    pub fn layout(&self, width: f64, height: f64) -> LayoutBox {
        layout::with_images(&self.doc, &self.styles, width, height, &self.sizes)
    }
    pub fn draw(&self, tree: &LayoutBox, cr: &Context) -> Result<(), cairo::Error> {
        cr.set_source_rgb(1., 1., 1.);
        cr.paint()?;
        let background = ["html", "body"]
            .into_iter()
            .filter_map(|tag| self.doc.by_tag(tag).next())
            .find(|id| {
                let s = &self.styles[id];
                s["display"] != "none" && s["background-color"] != "#00000000"
            });
        if let Some(id) = background {
            ink(cr, &self.styles[&id]["background-color"]);
            cr.paint()?;
        }
        let measure = Measure::new();
        let (_, top, _, bottom) = cr.clip_extents()?;
        let mut stack = vec![tree];
        while let Some(b) = stack.pop() {
            stack.extend(b.children.iter().rev());
            if matches!(b.kind, BoxKind::Viewport | BoxKind::Line) {
                continue;
            }
            let s = &self.styles[&b.node];
            let r = b.border_box();
            if s["visibility"] != "visible" || r.bottom() < top || r.y > bottom {
                continue;
            }
            if let BoxKind::Text(word) = &b.kind {
                if r.width == 0. {
                    continue;
                }
                if s["display"] == "inline" {
                    ink(cr, &s["background-color"]);
                    cr.rectangle(r.x, r.y, r.width, r.height);
                    cr.fill()?;
                }
                let layout = measure.prepare(s, word);
                let h = layout.size().1 as f64 / pangocairo::pango::SCALE as f64;
                ink(cr, &s["color"]);
                cr.move_to(r.x, r.y + (r.height - h) / 2.);
                pangocairo::functions::show_layout(cr, layout);
                continue;
            }
            if r.width <= 0. || r.height <= 0. {
                continue;
            }
            let radius = radius(r, &s["border-radius"]);
            cr.save()?;
            rounded(cr, r, radius);
            cr.clip();
            if Some(b.node) != background {
                ink(cr, &s["background-color"]);
                cr.paint()?;
            }
            borders(cr, b, s, radius)?;
            if let Some(img) = self.images.get(&b.node) {
                let c = b.content;
                if c.width > 0. && c.height > 0. {
                    rounded(cr, c, (radius - (c.x - r.x)).max(0.));
                    cr.clip();
                    cr.translate(c.x, c.y);
                    cr.scale(c.width / img.width() as f64, c.height / img.height() as f64);
                    cr.set_source_pixbuf(img, 0., 0.);
                    cr.source().set_extend(cairo::Extend::Pad);
                    cr.paint()?;
                }
            }
            cr.restore()?;
        }
        cr.status()
    }
    pub fn raster(&self, tree: &LayoutBox) -> Result<ImageSurface, String> {
        let w = tree.content.width.ceil() as i32;
        let h = tree.scroll_height().ceil() as i32;
        if w <= 0 || h <= 0 || w > 32767 || h > 32767 || i64::from(w) * i64::from(h) > 48_000_000 {
            return Err("Размер PNG превышает лимит 32767 px на сторону или 48 Мп".into());
        }
        let surface = ImageSurface::create(Format::ARgb32, w, h).map_err(|e| e.to_string())?;
        let cr = Context::new(&surface).map_err(|e| e.to_string())?;
        self.draw(tree, &cr).map_err(|e| e.to_string())?;
        Ok(surface)
    }
}

impl LayoutBox {
    pub fn scroll_height(&self) -> f64 {
        let mut stack = vec![self];
        let mut height = 0f64;
        while let Some(b) = stack.pop() {
            height = height.max(b.border_box().bottom());
            stack.extend(&b.children);
        }
        height
    }
}

fn ink(cr: &Context, color: &str) {
    let ch = |i| {
        color
            .get(i..i + 2)
            .and_then(|v| u8::from_str_radix(v, 16).ok())
            .unwrap_or(255) as f64
            / 255.
    };
    cr.set_source_rgba(ch(1), ch(3), ch(5), ch(7));
}
fn radius(r: Rect, v: &str) -> f64 {
    let size = r.width.min(r.height);
    let n = if let Some(p) = v.strip_suffix('%') {
        p.parse::<f64>().unwrap_or_default() * size / 100.
    } else {
        v.trim_end_matches("px").parse().unwrap_or_default()
    };
    n.clamp(0., size / 2.)
}
fn rounded(cr: &Context, r: Rect, a: f64) {
    let a = a.min(r.width.min(r.height) / 2.);
    if a <= 0. {
        cr.rectangle(r.x, r.y, r.width, r.height);
        return;
    }
    cr.new_sub_path();
    for (i, (x, y)) in [
        (r.x + r.width - a, r.y + a),
        (r.x + r.width - a, r.bottom() - a),
        (r.x + a, r.bottom() - a),
        (r.x + a, r.y + a),
    ]
    .into_iter()
    .enumerate()
    {
        cr.arc(x, y, a, (i as f64 - 1.) * FRAC_PI_2, i as f64 * FRAC_PI_2);
    }
    cr.close_path();
}

fn borders(
    cr: &Context,
    b: &LayoutBox,
    s: &ComputedStyle,
    radius: f64,
) -> Result<(), cairo::Error> {
    let e = b.border;
    let r = b.border_box();
    let sides = [e.top, e.right, e.bottom, e.left];
    if sides.iter().all(|&n| n == 0.) {
        return Ok(());
    }
    let colors = [
        "border-top-color",
        "border-right-color",
        "border-bottom-color",
        "border-left-color",
    ];
    let styles = [
        "border-top-style",
        "border-right-style",
        "border-bottom-style",
        "border-left-style",
    ];
    if sides.iter().all(|&n| n == e.top)
        && colors.iter().all(|&k| s[k] == s[colors[0]])
        && styles.iter().all(|&k| s[k] == s[styles[0]])
    {
        let w = e.top;
        ink(cr, &s[colors[0]]);
        match s[styles[0]].as_str() {
            "dashed" => cr.set_dash(&[3. * w, 2. * w], 0.),
            "dotted" => cr.set_dash(&[w, w], 0.),
            _ => (),
        }
        rounded(cr, r, radius);
        cr.set_line_width(w * 2.);
        cr.stroke()?;
    } else {
        let x = r.x;
        let y = r.y;
        let right = x + r.width;
        let bottom = r.bottom();
        let outer = [(x, y), (right, y), (right, bottom), (x, bottom)];
        let inner = [
            (x + e.left, y + e.top),
            (right - e.right, y + e.top),
            (right - e.right, bottom - e.bottom),
            (x + e.left, bottom - e.bottom),
        ];
        for i in 0..4 {
            if sides[i] == 0. {
                continue;
            }
            let j = (i + 1) % 4;
            ink(cr, &s[colors[i]]);
            cr.move_to(outer[i].0, outer[i].1);
            for (x, y) in [outer[j], inner[j], inner[i]] {
                cr.line_to(x, y);
            }
            cr.close_path();
            cr.fill()?;
        }
    }
    Ok(())
}
