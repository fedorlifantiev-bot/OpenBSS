use super::{BoxKind, Engine, Flow, LayoutBox, Rect, Sizing, geometry::pixels, out_of_flow};
use crate::{Kind, NodeId};

impl Engine<'_> {
    /// Resolve offsets after normal flow, when the containing block's height is known.
    pub(super) fn position(&self, b: &mut LayoutBox, container: Rect, viewport: Rect) {
        if matches!(b.kind, BoxKind::Text(_)) {
            return;
        }
        let s = &self.styles[&b.node];
        let mut containing = container;
        if !matches!(b.kind, BoxKind::Line) && s["position"] != "static" {
            let fixed = s["position"] == "fixed";
            let parent = if fixed { viewport } else { container };
            let left = pixels(&s["left"], Some(parent.width));
            let right = pixels(&s["right"], Some(parent.width));
            let top = pixels(&s["top"], Some(parent.height));
            let bottom = pixels(&s["bottom"], Some(parent.height));
            if out_of_flow(s) {
                let origin = b.content;
                let width = left
                    .zip(right)
                    .filter(|_| s["width"] == "auto")
                    .map(|(a, b)| parent.width - a - b);
                let height = top
                    .zip(bottom)
                    .filter(|_| s["height"] == "auto")
                    .map(|(a, b)| parent.height - a - b);
                *b = self.block(
                    b.node,
                    parent,
                    Some(parent.height),
                    0.,
                    Sizing {
                        inline: true,
                        width,
                        height,
                    },
                );
                b.fixed = fixed;
                let r = b.margin_box();
                let x = left
                    .map(|v| parent.x + v)
                    .or_else(|| right.map(|v| parent.x + parent.width - v - r.width))
                    .unwrap_or(origin.x);
                let y = top
                    .map(|v| parent.y + v)
                    .or_else(|| bottom.map(|v| parent.bottom() - v - r.height))
                    .unwrap_or(origin.y);
                b.shift(x - r.x, y - r.y);
            } else {
                b.shift(
                    left.unwrap_or(-right.unwrap_or(0.)),
                    top.unwrap_or(-bottom.unwrap_or(0.)),
                );
            }
            containing = b.content.expand(b.padding);
        }
        for child in &mut b.children {
            self.position(child, containing, viewport);
        }
        b.children.sort_by_key(|child| {
            let style = &self.styles[&child.node];
            let positioned = style["position"] != "static";
            let z = if positioned || s["display"].ends_with("flex") {
                style["z-index"].parse::<i32>().unwrap_or(0)
            } else {
                0
            };
            (z, positioned)
        });
    }

    pub(super) fn flex(&self, id: NodeId, flow: &mut Flow) {
        let s = &self.styles[&id];
        let row = s["display"] == "table-row";
        let column = s["flex-direction"].starts_with("column");
        let reverse = s["flex-direction"].ends_with("reverse");
        let (main, cross, gap_key, other_key) = if column {
            (flow.definite, Some(flow.width), "row-gap", "column-gap")
        } else {
            (Some(flow.width), flow.definite, "column-gap", "row-gap")
        };
        let gap = pixels(&s[gap_key], main).unwrap_or(0.);
        let cross_gap = pixels(&s[other_key], cross).unwrap_or(0.);
        let mut items = vec![];
        for &child in &self.doc.node(id).children {
            let Some(style) = self.styles.get(&child) else {
                if let Kind::Text(t) = &self.doc.node(child).kind
                    && !t.trim().is_empty()
                {
                    self.words(id, t, flow);
                    flow.flush(false);
                }
                continue;
            };
            if style["display"] == "none" {
                continue;
            }
            if out_of_flow(style) {
                flow.placeholder(child);
                continue;
            }
            items.push(child);
        }
        items.sort_by_key(|i| self.styles[i]["order"].parse::<i32>().unwrap_or(0));
        let mut lines = vec![];
        let mut line = vec![];
        let mut used = 0.;
        for &child in &items {
            let style = &self.styles[&child];
            let axis = if column { "height" } else { "width" };
            let edges = |key| {
                let e = super::Edges::read(style, key, flow.width);
                if column { e.vertical() } else { e.horizontal() }
            };
            let chrome = edges("padding") + edges("border");
            let basis = if row {
                flow.width / items.len() as f64
            } else {
                let dimension =
                    pixels(&style["flex-basis"], main).or_else(|| pixels(&style[axis], main));
                let intrinsic = || {
                    if let Some(&(w, h)) = self.images.get(&child) {
                        return if column { h } else { w };
                    }
                    if column {
                        super::text::line_height(style)
                    } else {
                        self.measure.width(style, &self.doc.text_content(child))
                    }
                };
                dimension
                    .map(|v| {
                        if style["box-sizing"] == "border-box" {
                            v
                        } else {
                            v + chrome
                        }
                    })
                    .unwrap_or_else(|| intrinsic() + chrome)
                    + edges("margin")
            };
            if s["flex-wrap"] != "nowrap"
                && !line.is_empty()
                && main.is_some_and(|m| used + gap + basis > m)
            {
                lines.push(std::mem::take(&mut line));
                used = 0.;
            }
            used += basis + if line.is_empty() { 0. } else { gap };
            line.push((child, basis));
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if s["flex-wrap"] == "wrap-reverse" {
            lines.reverse();
        }
        let mut cross_start = 0.;
        let line_count = lines.len();
        let start_y = flow.y;
        let mut extent = 0f64;
        for line in lines {
            let count = line.len() as f64;
            let total = line.iter().map(|(_, v)| v).sum::<f64>() + gap * (count - 1.);
            let available = main.unwrap_or(total);
            let free = available - total;
            let factor = |(i, size): &(NodeId, f64)| {
                let style = &self.styles[i];
                if free >= 0. {
                    style["flex-grow"].parse::<f64>().unwrap_or(0.)
                } else {
                    style["flex-shrink"].parse::<f64>().unwrap_or(1.) * size
                }
            };
            let sum = line.iter().map(factor).sum::<f64>();
            let mut boxes = vec![];
            let mut line_height = if line_count == 1 {
                cross.unwrap_or(0.)
            } else {
                0.
            };
            for (i, basis) in line {
                let style = &self.styles[&i];
                let target = basis
                    + if sum > 0. {
                        free * factor(&(i, basis)) / sum
                    } else {
                        0.
                    };
                let align = if style["align-self"] == "auto" {
                    s["align-items"].as_str()
                } else {
                    &style["align-self"]
                };
                let stretch =
                    align == "stretch" && style[if column { "width" } else { "height" }] == "auto";
                let main_size =
                    (!column || main.is_some() || style["flex-basis"] != "auto").then_some(target);
                let cross_size = if stretch && line_count == 1 {
                    cross
                } else {
                    None
                };
                let (width, height) = if column {
                    (cross_size, main_size)
                } else {
                    (main_size, cross_size)
                };
                let r = Rect {
                    width: flow.width,
                    ..Rect::default()
                };
                let b = self.block(
                    i,
                    r,
                    flow.definite,
                    0.,
                    Sizing {
                        inline: true,
                        width,
                        height,
                    },
                );
                let size = b.margin_box();
                line_height = line_height.max(if column { size.width } else { size.height });
                boxes.push((b, align, stretch));
            }
            let size = boxes
                .iter()
                .map(|(b, ..)| {
                    if column {
                        b.margin_box().height
                    } else {
                        b.margin_box().width
                    }
                })
                .sum::<f64>()
                + gap * (count - 1.);
            let extra = (available - size).max(0.);
            let (mut pos, space) = match s["justify-content"].as_str() {
                "center" => (extra / 2., 0.),
                "end" | "flex-end" => (extra, 0.),
                "space-between" if count > 1. => (0., extra / (count - 1.)),
                "space-around" => (extra / (2. * count), extra / count),
                "space-evenly" => (extra / (count + 1.), extra / (count + 1.)),
                _ => (0., 0.),
            };
            for (mut b, align, stretch) in boxes {
                let r = b.margin_box();
                let (a, c) = if column {
                    (r.height, r.width)
                } else {
                    (r.width, r.height)
                };
                if stretch && line_height > c {
                    if column {
                        b.content.width += line_height - c;
                    } else {
                        b.content.height += line_height - c;
                    }
                }
                let offset = cross_start
                    + match align {
                        "center" => (line_height - c) / 2.,
                        "end" | "flex-end" => line_height - c,
                        _ => 0.,
                    };
                let along = if reverse { available - pos - a } else { pos };
                let (x, y) = if column {
                    (offset, along)
                } else {
                    (along, offset)
                };
                b.shift(flow.x + x - r.x, start_y + y - r.y);
                extent = extent.max(y + b.margin_box().height);
                flow.boxes.push(b);
                pos += a + gap + space;
            }
            cross_start += line_height + cross_gap;
        }
        flow.y = start_y + extent;
    }
}
