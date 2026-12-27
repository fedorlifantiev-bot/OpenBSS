//! Shared Cairo painting for the GTK viewport and headless PNG exports.
use crate::net::{Loaded, Loader};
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
use std::{collections::HashMap, f64::consts::FRAC_PI_2, path::Path};

/// Live document with computed styles, decoded resources, focus and script state.
/// Use a current layout snapshot from this page for painting and hit testing.
pub struct Page {
    /// Active document. Call [`Self::reflow`] after changing its contents.
    pub doc: Document,
    /// Computed styles from construction or the most recent reflow.
    pub styles: StyleMap,
    /// Address used to resolve relative links and form actions.
    pub base: url::Url,
    /// Document address after redirects.
    pub url: url::Url,
    pub(crate) focus: Option<NodeId>,
    pub(crate) edited: bool,
    pub(crate) scripts: crate::js::Scripts,
    sizes: ImageSizes,
    images: HashMap<NodeId, Pixbuf>,
    resources: HashMap<String, Pixbuf>,
    extra: Vec<Stylesheet>,
    sheets: HashMap<NodeId, Stylesheet>,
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

fn refresh_sheets(doc: &mut Document, sheets: &mut HashMap<NodeId, Stylesheet>, base: &url::Url) {
    for id in std::mem::take(&mut doc.dirty_styles) {
        let mut sheet = Stylesheet::parse(&doc.text_content(id));
        // Resolve against the same base as the original. Reflow never performs I/O.
        sheet.backgrounds(base);
        sheets.insert(id, sheet);
    }
}

impl Page {
    /// Run embedded scripts and compute styles at 1024×768 without network access.
    /// A base directory enables local resources. Otherwise only demo assets are available.
    pub fn new(doc: Document, extra: &[Stylesheet], base: Option<&Path>) -> Self {
        Self::from_loaded(Loader::local(doc, base), extra)
    }
    /// Like [`Self::from_loaded_at`] with the default 1024×768 viewport.
    pub fn from_loaded(loaded: Loaded, extra: &[Stylesheet]) -> Self {
        Self::from_loaded_at(loaded, extra, 1024., 768.)
    }
    /// Build a page and execute embedded scripts once at the requested initial size.
    pub fn from_loaded_at(loaded: Loaded, extra: &[Stylesheet], width: f64, height: f64) -> Self {
        let Loaded {
            mut doc,
            base,
            mut sheets,
            images: bytes,
            source,
            ..
        } = loaded;
        let mut scripts = crate::js::Scripts::default();
        scripts.start(&mut doc);
        refresh_sheets(&mut doc, &mut sheets, &base);
        let styles = css::compute_linked(&doc, extra, &sheets, (width, height));
        let mut resources = HashMap::new();
        let mut remaining = 48_000_000i64;
        for (src, buf) in bytes {
            if remaining <= 0 {
                break;
            }
            if let Some(p) = decode(&buf) {
                remaining -= i64::from(p.width()) * i64::from(p.height());
                if remaining >= 0 {
                    resources.insert(src, p);
                }
            }
        }
        let mut page = Self {
            doc,
            base,
            url: source.url,
            focus: None,
            edited: false,
            scripts,
            styles,
            images: HashMap::new(),
            sizes: ImageSizes::new(),
            resources,
            sheets,
            extra: extra.to_vec(),
        };
        page.bind_images();
        page
    }
    fn bind_images(&mut self) {
        self.images.clear();
        self.sizes.clear();
        for id in self.doc.by_tag("img") {
            if let Some(p) = self
                .doc
                .node(id)
                .attr("src")
                .and_then(|src| self.resources.get(src))
            {
                self.sizes.insert(id, (p.width() as f64, p.height() as f64));
                self.images.insert(id, p.clone());
            }
        }
    }
    /// Recent console output and startup errors. Handler errors appear in [`crate::events::Update`].
    pub fn script_messages(&self) -> &[String] {
        &self.scripts.messages
    }
    /// Recompute the cascade (including media queries) and geometry as one snapshot.
    pub fn reflow(&mut self, width: f64, height: f64) -> LayoutBox {
        self.bind_images();
        refresh_sheets(&mut self.doc, &mut self.sheets, &self.base);
        self.styles = css::compute_linked(&self.doc, &self.extra, &self.sheets, (width, height));
        self.layout(width, height)
    }
    /// Build geometry with the current styles. Use [`Self::reflow`] after a resize or edit.
    pub fn layout(&self, width: f64, height: f64) -> LayoutBox {
        layout::with_images(&self.doc, &self.styles, width, height, &self.sizes)
    }
    /// Paint the supplied layout onto a Cairo context at zero scroll.
    pub fn draw(&self, tree: &LayoutBox, cr: &Context) -> Result<(), cairo::Error> {
        self.draw_scrolled(tree, cr, 0.)
    }
    /// Paint at a vertical offset in CSS pixels, keeping fixed-position fragments stationary.
    pub fn draw_scrolled(
        &self,
        tree: &LayoutBox,
        cr: &Context,
        scroll: f64,
    ) -> Result<(), cairo::Error> {
        cr.set_source_rgb(1., 1., 1.);
        cr.paint()?;
        let background = ["html", "body"]
            .into_iter()
            .filter_map(|tag| self.doc.by_tag(tag).next())
            .find(|id| {
                let s = &self.styles[id];
                s["display"] != "none"
                    && (s["background-color"] != "#00000000" || s["background-image"] != "none")
            });
        if let Some(id) = background {
            ink(cr, &self.styles[&id]["background-color"]);
            cr.paint()?;
            let s = &self.styles[&id];
            if let Some(img) =
                css::background_src(&s["background-image"]).and_then(|key| self.resources.get(key))
            {
                paint_background(
                    cr,
                    img,
                    Rect {
                        y: -scroll,
                        height: tree.scroll_height(),
                        ..tree.content
                    },
                    s,
                )?;
            }
        }
        let measure = Measure::new();
        let (_, top, _, bottom) = cr.clip_extents()?;
        for (b, dy, clip) in tree.fragments(scroll) {
            let s = &self.styles[&b.node];
            let r = b.border_box();
            if s["visibility"] != "visible"
                || r.bottom() + dy < top
                || r.y + dy > bottom
                || r.width <= 0.
                || r.height <= 0.
            {
                continue;
            }
            cr.save()?;
            if let Some(c) = clip {
                cr.rectangle(c.x, c.y, c.width, c.height);
                cr.clip();
            }
            cr.translate(0., dy);
            if let BoxKind::Text(word) = &b.kind {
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
                cr.restore()?;
                continue;
            }
            let radius = radius(r, &s["border-radius"]);
            rounded(cr, r, radius);
            cr.clip();
            if Some(b.node) != background {
                ink(cr, &s["background-color"]);
                cr.paint()?;
            }
            if Some(b.node) != background
                && let Some(img) = css::background_src(&s["background-image"])
                    .and_then(|key| self.resources.get(key))
            {
                paint_background(cr, img, r, s)?;
            }
            borders(cr, b, s, radius)?;
            if self.focus == Some(b.node) {
                ink(cr, "#2979e5");
                rounded(cr, r, radius);
                cr.set_line_width(4.);
                cr.stroke()?;
            }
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
    /// Render an entire page to ARGB32, limited to 48 megapixels and 32,767 px per side.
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
    pub(crate) fn fragments(
        &self,
        scroll: f64,
    ) -> impl Iterator<Item = (&Self, f64, Option<Rect>)> {
        let mut stack = vec![(self, -scroll, None::<Rect>)];
        std::iter::from_fn(move || {
            loop {
                let (b, mut dy, mut clip) = stack.pop()?;
                if b.fixed {
                    dy = 0.;
                    clip = None;
                }
                let children_clip = if b.clips {
                    let mut r = b.content.expand(b.padding);
                    r.y += dy;
                    if let Some(c) = clip {
                        let x = c.x.max(r.x);
                        let y = c.y.max(r.y);
                        r = Rect {
                            x,
                            y,
                            width: ((c.x + c.width).min(r.x + r.width) - x).max(0.),
                            height: (c.bottom().min(r.bottom()) - y).max(0.),
                        };
                    }
                    Some(r)
                } else {
                    clip
                };
                stack.extend(
                    b.children
                        .iter()
                        .rev()
                        .map(|child| (child, dy, children_clip)),
                );
                if !matches!(b.kind, BoxKind::Viewport | BoxKind::Line) {
                    return Some((b, dy, clip));
                }
            }
        })
    }
    /// Scrollable lower bound in CSS pixels, excluding fixed and clipped overflow.
    pub fn scroll_height(&self) -> f64 {
        let mut stack = vec![self];
        let mut height = 0f64;
        while let Some(b) = stack.pop() {
            if b.fixed {
                continue;
            }
            height = height.max(b.border_box().bottom());
            if !b.clips {
                stack.extend(&b.children);
            }
        }
        height
    }
}

fn paint_background(
    cr: &Context,
    img: &Pixbuf,
    r: Rect,
    s: &ComputedStyle,
) -> Result<(), cairo::Error> {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let scale = match s["background-size"].as_str() {
        "cover" => (r.width / w).max(r.height / h),
        "contain" => (r.width / w).min(r.height / h),
        _ => 1.,
    };
    let (dx, dy) = match s["background-position"].as_str() {
        "center" | "center center" => (0.5, 0.5),
        "right" => (1., 0.5),
        "bottom" => (0.5, 1.),
        "top" => (0.5, 0.),
        _ => (0., 0.),
    };
    let x = r.x + (r.width - w * scale) * dx;
    let y = r.y + (r.height - h * scale) * dy;
    cr.save()?;
    match s["background-repeat"].as_str() {
        "repeat-x" => cr.rectangle(r.x, y, r.width, h * scale),
        "repeat-y" => cr.rectangle(x, r.y, w * scale, r.height),
        "no-repeat" => cr.rectangle(x, y, w * scale, h * scale),
        _ => cr.rectangle(r.x, r.y, r.width, r.height),
    }
    cr.clip();
    cr.translate(x, y);
    cr.scale(scale, scale);
    cr.set_source_pixbuf(img, 0., 0.);
    cr.source().set_extend(cairo::Extend::Repeat);
    cr.paint()?;
    cr.restore()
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
