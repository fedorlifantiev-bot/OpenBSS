use super::{BoxKind, LayoutBox, Rect};
use crate::css::StyleMap;
use std::fmt::Write;

fn outline(svg: &mut String, r: Rect, color: &str, dash: &str) {
    writeln!(svg,"<rect x='{:.2}' y='{:.2}' width='{:.2}' height='{:.2}' fill='none' stroke='{color}' stroke-dasharray='{dash}'/>",r.x,r.y,r.width,r.height).unwrap();
}

fn escaped(text: &str) -> String {
    text.chars()
        .filter(|&c| c >= ' ' && c != '\u{fffe}' && c != '\u{ffff}')
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl LayoutBox {
    /// Diagnostic diagram: block borders, content edges and measured line boxes.
    pub fn wireframe(&self, styles: &StyleMap) -> String {
        let mut stack = vec![self];
        let mut marks = String::new();
        let mut height = self.content.height;
        while let Some(b) = stack.pop() {
            stack.extend(b.children.iter().rev());
            let r = b.border_box();
            height = height.max(r.bottom());
            match &b.kind {
                BoxKind::Viewport => (),
                BoxKind::Block | BoxKind::InlineBlock | BoxKind::Image => {
                    outline(&mut marks, r, "#6266d8", "none");
                    if r != b.content {
                        outline(&mut marks, b.content, "#d77516", "5 4");
                    }
                }
                BoxKind::Line => outline(&mut marks, r, "#48ad9c", "2 3"),
                BoxKind::Text(word) => {
                    let s = &styles[&b.node];
                    if s["visibility"] != "visible" || r.width <= 0. {
                        continue;
                    }
                    let size = s["font-size"]
                        .trim_end_matches("px")
                        .parse::<f64>()
                        .unwrap_or(16.);
                    let weight = s["font-weight"].parse::<u16>().unwrap_or(400);
                    writeln!(marks,"<text x='{:.2}' y='{:.2}' font-size='{size}' font-weight='{weight}' textLength='{:.2}' lengthAdjust='spacingAndGlyphs'>{}</text>",r.x,r.y+r.height/2.+size*0.34,r.width,escaped(word)).unwrap();
                }
            }
        }
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{height}' font-family='sans-serif' fill='#192440'>\n<rect width='100%' height='100%' fill='#fbfcff'/>\n{marks}</svg>\n",
            self.content.width
        )
    }
}
