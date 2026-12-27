//! Normal flow layout. Coordinates are absolute CSS pixels, relative to the viewport origin.
mod advanced;
mod geometry;
mod text;
mod wireframe;
use crate::{
    Document, Kind, NodeId,
    css::{ComputedStyle, StyleMap},
};
use geometry::Axis;
pub use geometry::{Edges, Rect};
use std::collections::HashMap;
use std::fmt::Write;
pub(crate) use text::Measure;
use text::line_height;
pub type ImageSizes = HashMap<NodeId, (f64, f64)>;

#[derive(Debug, PartialEq)]
pub enum BoxKind {
    Viewport,
    Block,
    Line,
    Text(String),
    InlineBlock,
    Image,
}

#[derive(Debug)]
pub struct LayoutBox {
    pub kind: BoxKind,
    /// DOM element providing the style; text fragments use their parent element.
    pub node: NodeId,
    pub content: Rect,
    pub margin: Edges,
    pub border: Edges,
    pub padding: Edges,
    pub children: Vec<LayoutBox>,
    pub fixed: bool,
    pub clips: bool,
}
impl LayoutBox {
    fn new(kind: BoxKind, node: NodeId, content: Rect) -> Self {
        Self {
            kind,
            node,
            content,
            margin: Edges::default(),
            border: Edges::default(),
            padding: Edges::default(),
            children: vec![],
            fixed: false,
            clips: false,
        }
    }
    pub fn border_box(&self) -> Rect {
        self.content.expand(self.padding).expand(self.border)
    }
    pub fn margin_box(&self) -> Rect {
        self.border_box().expand(self.margin)
    }
    fn shift(&mut self, dx: f64, dy: f64) {
        self.content.x += dx;
        self.content.y += dy;
        for c in &mut self.children {
            c.shift(dx, dy);
        }
    }
    pub fn dump(&self, doc: &Document) -> String {
        let mut out = String::new();
        let mut stack = vec![(self, 0)];
        while let Some((b, depth)) = stack.pop() {
            let n = doc.node(b.node);
            let label = match &b.kind {
                BoxKind::Viewport => "viewport".into(),
                BoxKind::Line => "line".into(),
                BoxKind::Text(t) => format!("{} {t:?}", n.tag().unwrap_or("text")),
                _ => format!(
                    "{}{}",
                    n.tag().unwrap_or("block"),
                    n.attr("id").map_or(String::new(), |v| format!("#{v}"))
                ),
            };
            let r = b.border_box();
            write!(
                out,
                "{}{label} x={:.2} y={:.2} w={:.2} h={:.2}",
                "  ".repeat(depth),
                r.x,
                r.y,
                r.width,
                r.height
            )
            .unwrap();
            if r != b.content {
                write!(
                    out,
                    " content={:.2}×{:.2}",
                    b.content.width, b.content.height
                )
                .unwrap();
            }
            out.push('\n');
            stack.extend(b.children.iter().rev().map(|c| (c, depth + 1)));
        }
        out
    }
}

struct Engine<'a> {
    doc: &'a Document,
    styles: &'a StyleMap,
    measure: Measure,
    images: &'a ImageSizes,
}

#[derive(Default, Clone, Copy)]
struct Sizing {
    inline: bool,
    width: Option<f64>,
    height: Option<f64>,
}
impl Sizing {
    fn inline() -> Self {
        Self {
            inline: true,
            ..Self::default()
        }
    }
}

/// Reuse a computed style map when the viewport changes.
pub fn compute(doc: &Document, styles: &StyleMap, width: f64, height: f64) -> LayoutBox {
    with_images(doc, styles, width, height, &ImageSizes::new())
}
pub fn with_images(
    doc: &Document,
    styles: &StyleMap,
    width: f64,
    height: f64,
    images: &ImageSizes,
) -> LayoutBox {
    let engine = Engine {
        images,
        doc,
        styles,
        measure: Measure::new(),
    };
    let mut root = LayoutBox::new(
        BoxKind::Viewport,
        doc.root(),
        Rect {
            x: 0.,
            y: 0.,
            width: width.max(0.),
            height: height.max(0.),
        },
    );
    if let Some(html) = doc.by_tag("html").next()
        && styles[&html]["display"] != "none"
    {
        let mut page = engine.block(
            html,
            root.content,
            Some(root.content.height),
            0.,
            Sizing::default(),
        );
        engine.position(&mut page, root.content, root.content);
        root.children.push(page);
    }
    root
}

fn collapse(a: f64, b: f64) -> f64 {
    a.max(b).max(0.) + a.min(b).min(0.)
}
fn out_of_flow(s: &ComputedStyle) -> bool {
    matches!(s["position"].as_str(), "absolute" | "fixed")
}

impl Engine<'_> {
    fn block(
        &self,
        id: NodeId,
        parent: Rect,
        base_height: Option<f64>,
        previous: f64,
        sizing: Sizing,
    ) -> LayoutBox {
        let inline = sizing.inline;
        let s = &self.styles[&id];
        let mut margin = Edges::read(s, "margin", parent.width);
        let padding = Edges::read(s, "padding", parent.width);
        let border = Edges::read(s, "border", parent.width);
        let edges = padding.horizontal() + border.horizontal();
        let axis = Axis::new(s, "width", Some(parent.width), edges);
        let available = parent.width - edges - margin.horizontal();
        let vertical = Axis::new(
            s,
            "height",
            base_height,
            padding.vertical() + border.vertical(),
        );
        let image = self.images.get(&id);
        let auto = if let Some(&(w, h)) = image {
            vertical.specified.map_or(w, |v| v * w / h)
        } else if inline && axis.specified.is_none() {
            self.measure
                .width(s, &self.doc.text_content(id))
                .min(available)
        } else {
            available
        };
        let width = sizing
            .width
            .map(|v| axis.constrain(v - edges - margin.horizontal()))
            .unwrap_or_else(|| axis.used(auto));
        if !inline {
            let free = (available - width).max(0.);
            match (s["margin-left"] == "auto", s["margin-right"] == "auto") {
                (true, true) => {
                    margin.left = free / 2.;
                    margin.right = free / 2.;
                }
                (true, false) => margin.left = free,
                (false, true) => margin.right = free,
                _ => (),
            }
        }
        let definite = sizing
            .height
            .map(|v| {
                vertical.constrain(v - padding.vertical() - border.vertical() - margin.vertical())
            })
            .or_else(|| vertical.specified.map(|_| vertical.used(0.)));
        let x = parent.x + margin.left + border.left + padding.left;
        let y = parent.y + collapse(previous, margin.top) + border.top + padding.top;
        let mut flow = Flow::new(id, s, x, y, width, definite);
        if let Some(text) = self.doc.control_text(id) {
            self.words(id, &text, &mut flow);
        } else if matches!(s["display"].as_str(), "flex" | "inline-flex" | "table-row") {
            self.flex(id, &mut flow);
        } else {
            self.children(id, &mut flow);
        }
        flow.flush(false);
        let height = definite.unwrap_or_else(|| {
            vertical.used(image.map_or(flow.y + flow.pending_margin - y, |&(w, h)| width * h / w))
        });
        LayoutBox {
            kind: if image.is_some() {
                BoxKind::Image
            } else if inline {
                BoxKind::InlineBlock
            } else {
                BoxKind::Block
            },
            node: id,
            margin,
            border,
            padding,
            content: Rect {
                x,
                y,
                width,
                height,
            },
            children: flow.boxes,
            clips: s["overflow"] != "visible",
            fixed: false,
        }
    }

    fn children(&self, id: NodeId, flow: &mut Flow) {
        for &child in &self.doc.node(id).children {
            let node = self.doc.node(child);
            match &node.kind {
                Kind::Text(data) => self.words(id, data, flow),
                Kind::Element { name, .. } => {
                    let style = &self.styles[&child];
                    match style["display"].as_str() {
                        "none" => (),
                        _ if out_of_flow(style) => flow.placeholder(child),
                        _ if name == "br" => flow.flush(true),
                        _ if name == "img" && !self.images.contains_key(&child) => {
                            if let Some(alt) = node.attr("alt") {
                                self.words(child, alt, flow);
                            }
                        }
                        "inline" if name == "img" => {
                            let b = self.block(
                                child,
                                Rect {
                                    width: flow.width,
                                    ..Rect::default()
                                },
                                flow.definite,
                                0.,
                                Sizing::inline(),
                            );
                            flow.add(b, true);
                        }
                        "inline" if style["position"] == "static" => self.children(child, flow),
                        "contents" => self.children(child, flow),
                        "inline-block" | "inline-flex" | "inline" => {
                            let r = Rect {
                                width: flow.width,
                                ..Rect::default()
                            };
                            let b = self.block(child, r, flow.definite, 0., Sizing::inline());
                            flow.add(b, true);
                        }
                        _ => {
                            flow.flush(false);
                            let r = Rect {
                                x: flow.x,
                                y: flow.y,
                                width: flow.width,
                                height: 0.,
                            };
                            let b = self.block(
                                child,
                                r,
                                flow.definite,
                                flow.pending_margin,
                                Sizing::default(),
                            );
                            flow.y = b.border_box().bottom();
                            flow.pending_margin = b.margin.bottom;
                            flow.boxes.push(b);
                        }
                    }
                }
                _ => (),
            }
        }
    }
    fn words(&self, id: NodeId, mut data: &str, flow: &mut Flow) {
        let s = &self.styles[&id];
        let whitespace = |ch: char| ch.is_ascii_whitespace();
        while !data.is_empty() {
            let rest = data.trim_start_matches(whitespace);
            if rest.len() != data.len() && !flow.line.is_empty() {
                flow.space = Some(self.measure.width(s, " "));
            }
            if rest.is_empty() {
                break;
            }
            let (word, tail) = rest.split_at(rest.find(whitespace).unwrap_or(rest.len()));
            let r = Rect {
                width: self.measure.width(s, word),
                height: line_height(s),
                ..Rect::default()
            };
            flow.add(LayoutBox::new(BoxKind::Text(word.into()), id, r), false);
            data = tail;
        }
    }
}

/// Keep a pending bottom margin until a sibling block or a real line follows.
struct Flow {
    id: NodeId,
    x: f64,
    y: f64,
    width: f64,
    definite: Option<f64>,
    pending_margin: f64,
    boxes: Vec<LayoutBox>,
    line: Vec<LayoutBox>,
    used: f64,
    space: Option<f64>,
    min_line: f64,
    align: f64,
}
impl Flow {
    fn placeholder(&mut self, id: NodeId) {
        self.boxes.push(LayoutBox::new(
            BoxKind::Block,
            id,
            Rect {
                x: self.x + self.used,
                y: self.y,
                ..Rect::default()
            },
        ));
    }
    fn new(
        id: NodeId,
        s: &ComputedStyle,
        x: f64,
        y: f64,
        width: f64,
        definite: Option<f64>,
    ) -> Self {
        let align = match s["text-align"].as_str() {
            "center" => 0.5,
            "right" | "end" => 1.,
            _ => 0.,
        };
        Self {
            id,
            x,
            y,
            width,
            definite,
            pending_margin: 0.,
            boxes: vec![],
            line: vec![],
            used: 0.,
            space: None,
            min_line: line_height(s),
            align,
        }
    }
    fn add(&mut self, mut b: LayoutBox, atomic: bool) {
        let r = b.margin_box();
        let can_wrap = atomic
            || self.space.is_some()
            || self
                .line
                .last()
                .is_some_and(|b| matches!(b.kind, BoxKind::InlineBlock | BoxKind::Image));
        if can_wrap
            && !self.line.is_empty()
            && self.used + self.space.unwrap_or(0.) + r.width > self.width
        {
            self.flush(false);
        }
        self.used += self.space.take().unwrap_or(0.);
        b.shift(self.used - r.x, -r.y);
        self.used += r.width;
        self.line.push(b);
    }
    fn flush(&mut self, forced: bool) {
        self.space = None;
        if !forced && self.line.is_empty() {
            return;
        }
        self.y += std::mem::take(&mut self.pending_margin);
        let height = self
            .line
            .iter()
            .map(|b| b.margin_box().height)
            .fold(self.min_line, f64::max);
        let x = self.x + (self.width - self.used) * self.align;
        let mut line = LayoutBox::new(
            BoxKind::Line,
            self.id,
            Rect {
                x,
                y: self.y,
                width: self.used,
                height,
            },
        );
        for mut b in self.line.drain(..) {
            b.shift(x, self.y + height - b.margin_box().height);
            line.children.push(b);
        }
        self.y += height;
        self.used = 0.;
        self.boxes.push(line);
    }
}
