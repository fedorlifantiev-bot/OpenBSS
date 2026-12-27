//! CSS subset: tokenization, selectors, cascade and computed styles.
mod selectors;
mod syntax;
mod values;
use crate::{Document, NodeId};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, LazyLock},
};
use syntax::{Declaration, declarations};
pub use syntax::{Stylesheet, Token, tokenize};
use values::{PROPERTIES, expand, resolve};

static UA: LazyLock<Stylesheet> = LazyLock::new(|| Stylesheet::parse(include_str!("ua.css")));
impl Document {
    /// First element matching a CSS selector list. Unsupported or overlong selectors return `None`.
    pub fn query_selector(&self, selector: &str) -> Option<NodeId> {
        self.query_from(self.root(), selector)
    }
    pub(crate) fn query_from(&self, root: NodeId, selector: &str) -> Option<NodeId> {
        if selector.len() > 1024 {
            return None;
        }
        let tokens = tokenize(selector);
        let rules = tokens
            .split(|t| *t == Token::Symbol(','))
            .map(selectors::Selector::parse)
            .collect::<Option<Vec<_>>>()?;
        self.walk(root)
            .skip(1)
            .find_map(|(id, _)| rules.iter().any(|r| r.matches(self, id)).then_some(id))
    }
}
/// Snapshots sharing the same cascade and parent share their computed values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComputedStyle(Arc<BTreeMap<&'static str, String>>);
impl ComputedStyle {
    /// Used only by caches whose lifetime is bounded by the owning style map.
    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}
impl std::ops::Deref for ComputedStyle {
    type Target = BTreeMap<&'static str, String>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
/// Computed properties for connected elements of a single document snapshot.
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
    fn finish(
        &self,
        parent: Option<&ComputedStyle>,
        root: f64,
        viewport: (f64, f64),
    ) -> ComputedStyle {
        let mut out = ComputedStyle::default();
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
                resolve(key, value, font, root, viewport)
            };
            Arc::make_mut(&mut out.0).insert(key, resolved);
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

/// Compute styles at 1024×768. Extra author sheets follow embedded styles.
pub fn compute(doc: &Document, extra: &[Stylesheet]) -> StyleMap {
    compute_at(doc, extra, 1024., 768.)
}

/// Evaluate the cascade, media queries and viewport units in CSS pixels, without loading URLs.
pub fn compute_at(doc: &Document, extra: &[Stylesheet], width: f64, height: f64) -> StyleMap {
    compute_linked(doc, extra, &HashMap::new(), (width, height))
}

fn media_matches(query: &str, (width, height): (f64, f64)) -> bool {
    query.to_ascii_lowercase().split(',').any(|q| {
        let q = q.trim();
        let (invert, q) = q
            .strip_prefix("not ")
            .map_or((false, q), |rest| (true, rest));
        let q = q.strip_prefix("only ").unwrap_or(q);
        let matches = q
            .replace("and(", "and (")
            .replace(")and", ") and")
            .split(" and ")
            .all(|part| {
                let part = part.trim();
                if matches!(part, "all" | "screen" | "") {
                    return true;
                }
                let Some((name, value)) = part
                    .strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .and_then(|s| s.split_once(':'))
                else {
                    return false;
                };
                let name = name.trim();
                let value = value.trim();
                if name == "orientation" {
                    return value
                        == if width > height {
                            "landscape"
                        } else {
                            "portrait"
                        };
                }
                let actual = match name.trim_start_matches("min-").trim_start_matches("max-") {
                    "width" => width,
                    "height" => height,
                    _ => return false,
                };
                let Some(target) = resolve("width", value, 16., 16., (width, height))
                    .strip_suffix("px")
                    .and_then(|v| v.parse::<f64>().ok())
                else {
                    return false;
                };
                if name.starts_with("max-") {
                    actual <= target
                } else if name.starts_with("min-") {
                    actual >= target
                } else {
                    actual == target
                }
            });
        matches != invert
    })
}

pub(crate) fn background_src(value: &str) -> Option<&str> {
    values::image_url(value)
}

impl Stylesheet {
    pub(crate) fn backgrounds(&mut self, base: &url::Url) -> Vec<String> {
        let mut images = vec![];
        for d in self.rules.iter_mut().flat_map(|r| &mut r.declarations) {
            if matches!(d.key.as_str(), "background" | "background-image")
                && let Some(src) = background_src(&d.value)
            {
                let absolute = base
                    .join(src)
                    .map(|u| u.to_string())
                    .unwrap_or_else(|_| src.into());
                if let Some((prefix, rest)) = d.value.split_once("url(")
                    && let Some((_, suffix)) = rest.split_once(')')
                {
                    d.value = format!("{prefix}url(\"{absolute}\"){suffix}");
                }
                images.push(absolute);
            }
        }
        images
    }
}

pub(crate) fn inline_backgrounds(style: &str) -> Vec<String> {
    declarations(&tokenize(style))
        .iter()
        .filter(|d| matches!(d.key.as_str(), "background-image" | "background"))
        .filter_map(|d| background_src(&d.value).map(String::from))
        .collect()
}

pub(crate) fn compute_linked(
    doc: &Document,
    extra: &[Stylesheet],
    linked: &HashMap<NodeId, Stylesheet>,
    viewport: (f64, f64),
) -> StyleMap {
    let embedded: HashMap<_, _> = doc
        .by_tag("style")
        .filter(|id| !linked.contains_key(id))
        .filter(|&id| doc.node(id).is_stylesheet())
        .map(|id| (id, Stylesheet::parse(&doc.text_content(id))))
        .collect();
    let sheets: Vec<_> = std::iter::once(&*UA)
        .chain(doc.walk(doc.root()).filter_map(|(id, _)| {
            let sheet = embedded.get(&id).or_else(|| linked.get(&id))?;
            let node = doc.node(id);
            (node.is_stylesheet()
                && node
                    .attr("media")
                    .is_none_or(|m| media_matches(m, viewport)))
            .then_some(sheet)
        }))
        .chain(extra)
        .collect();
    let rules: Vec<_> = sheets
        .iter()
        .enumerate()
        .flat_map(|(i, sheet)| {
            sheet
                .rules
                .iter()
                .filter(|r| r.media.iter().all(|q| media_matches(q, viewport)))
                .map(move |r| (i, r))
        })
        .collect();
    let mut styles = StyleMap::new();
    let mut shared = HashMap::new();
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
        let mut matched = vec![];
        for (i, &(_, rule)) in rules.iter().enumerate() {
            if let Some(weight) = rule
                .selectors
                .iter()
                .filter(|s| s.matches(doc, id))
                .map(|s| s.specificity)
                .max()
            {
                matched.push((i, weight));
            }
        }
        let parent = node.parent.and_then(|p| styles.get(&p));
        // Arc identities live in `styles` for the entire pass. Never reuse a match
        // from a different parent, inline declaration or presentational hint.
        let cacheable =
            node.attr("style").is_none() && cascade.0.is_empty() && matched.len() <= 128;
        let key = (parent.map(ComputedStyle::identity), matched);
        if cacheable && let Some(&other) = shared.get(&key) {
            styles.insert(id, styles[&other].clone());
            continue;
        }
        for &(i, weight) in &key.1 {
            let (index, rule) = rules[i];
            cascade.apply(&rule.declarations, index != 0, false, weight);
        }
        if let Some(inline) = node.attr("style") {
            cascade.apply(&declarations(&tokenize(inline)), true, true, [0; 3]);
        }
        let style = cascade.finish(parent, root, viewport);
        if cacheable && shared.len() < 4096 {
            shared.insert(key, id);
        }
        if node.parent == Some(doc.root()) {
            root = font_size(&style);
        }
        styles.insert(id, style);
    }
    styles
}
