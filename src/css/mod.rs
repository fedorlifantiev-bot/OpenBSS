//! CSS subset: tokenization, selectors, cascade and computed styles.
mod selectors;
mod syntax;
mod values;
use crate::{Document, NodeId};
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};
use syntax::{Declaration, declarations};
pub use syntax::{Stylesheet, Token, tokenize};
use values::{PROPERTIES, expand, resolve};

static UA: LazyLock<Stylesheet> = LazyLock::new(|| Stylesheet::parse(include_str!("ua.css")));
pub type ComputedStyle = BTreeMap<&'static str, String>;
pub type StyleMap = HashMap<NodeId, ComputedStyle>;

#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq)]
struct Priority {
    important: bool,
    author: bool,
    inline: bool,
    specificity: [usize; 3],
}

#[derive(Default)]
struct Cascade(BTreeMap<&'static str, (Priority, String)>);
impl Cascade {
    fn apply(
        &mut self,
        decls: &[Declaration],
        author: bool,
        inline: bool,
        specificity: [usize; 3],
    ) {
        for d in decls {
            let priority = Priority {
                important: d.important,
                author,
                inline,
                specificity,
            };
            for (key, value) in expand(d) {
                // Visit declarations in source order: the later equal priority wins.
                if self.0.get(key).is_none_or(|(old, _)| priority >= *old) {
                    self.0.insert(key, (priority, value));
                }
            }
        }
    }
    fn finish(&self, parent: Option<&ComputedStyle>, root: f64) -> ComputedStyle {
        let mut out = ComputedStyle::new();
        let mut font = parent.map_or(16., font_size);
        // font-size and color precede the values depending on em and currentColor.
        for &(key, initial, inherited) in PROPERTIES {
            let inherited_value = parent.map_or(initial, |p| p[key].as_str());
            let value = match self.0.get(key).map(|(_, v)| v.as_str()).unwrap_or("unset") {
                "inherit" => inherited_value,
                "initial" => initial,
                "unset" if inherited => inherited_value,
                "unset" => initial,
                "currentcolor" if key == "color" => inherited_value,
                "currentcolor" => &out["color"],
                v => v,
            };
            let resolved = if value == "currentcolor" {
                out["color"].clone()
            } else {
                resolve(key, value, font, root)
            };
            out.insert(key, resolved);
            if key == "font-size" {
                font = font_size(&out);
            }
        }
        out
    }
}

fn font_size(style: &ComputedStyle) -> f64 {
    style["font-size"]
        .trim_end_matches("px")
        .parse()
        .unwrap_or(16.)
}

/// Compute element styles in tree order. Extra author sheets follow embedded styles.
pub fn compute(doc: &Document, extra: &[Stylesheet]) -> StyleMap {
    compute_linked(doc, extra, &HashMap::new())
}

pub(crate) fn compute_linked(
    doc: &Document,
    extra: &[Stylesheet],
    linked: &HashMap<NodeId, Stylesheet>,
) -> StyleMap {
    let embedded: HashMap<_, _> = doc
        .by_tag("style")
        .filter(|&id| {
            doc.node(id)
                .attr("type")
                .is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case("text/css"))
        })
        .map(|id| (id, Stylesheet::parse(&doc.text_content(id))))
        .collect();
    let sheets: Vec<_> = std::iter::once(&*UA)
        .chain(
            doc.walk(doc.root())
                .filter_map(|(id, _)| embedded.get(&id).or_else(|| linked.get(&id))),
        )
        .chain(extra)
        .collect();
    let mut styles = StyleMap::new();
    let mut root = 16.;
    for (id, _) in doc.walk(doc.root()) {
        let node = doc.node(id);
        if node.tag().is_none() {
            continue;
        }
        let mut cascade = Cascade::default();
        if node.tag() == Some("img") {
            for key in ["width", "height"] {
                if let Some(px) = node.attr(key).and_then(|v| v.parse::<u32>().ok()) {
                    cascade.0.insert(
                        key,
                        (
                            Priority {
                                important: false,
                                author: false,
                                inline: false,
                                specificity: [0; 3],
                            },
                            format!("{px}px"),
                        ),
                    );
                }
            }
        }
        for (index, sheet) in sheets.iter().enumerate() {
            for rule in &sheet.rules {
                if let Some(weight) = rule
                    .selectors
                    .iter()
                    .filter(|s| s.matches(doc, id))
                    .map(|s| s.specificity)
                    .max()
                {
                    cascade.apply(&rule.declarations, index != 0, false, weight);
                }
            }
        }
        if let Some(inline) = node.attr("style") {
            cascade.apply(&declarations(&tokenize(inline)), true, true, [0; 3]);
        }
        let style = cascade.finish(node.parent.and_then(|p| styles.get(&p)), root);
        if node.parent == Some(doc.root()) {
            root = font_size(&style);
        }
        styles.insert(id, style);
    }
    styles
}
