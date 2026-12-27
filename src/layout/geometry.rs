use crate::css::ComputedStyle;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }
    pub fn expand(self, e: Edges) -> Self {
        Self {
            x: self.x - e.left,
            y: self.y - e.top,
            width: self.width + e.horizontal(),
            height: self.height + e.vertical(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}
impl Edges {
    pub fn horizontal(self) -> f64 {
        self.left + self.right
    }
    pub fn vertical(self) -> f64 {
        self.top + self.bottom
    }
    pub(super) fn read(style: &ComputedStyle, key: &str, width: f64) -> Self {
        let side = |side: &str| {
            let mut k = format!("{key}-{side}");
            if key == "border" {
                if matches!(
                    style[format!("{k}-style").as_str()].as_str(),
                    "none" | "hidden"
                ) {
                    return 0.;
                }
                k.push_str("-width");
            }
            pixels(&style[k.as_str()], Some(width)).unwrap_or(0.)
        };
        Self {
            top: side("top"),
            right: side("right"),
            bottom: side("bottom"),
            left: side("left"),
        }
    }
}

pub(super) fn pixels(s: &str, base: Option<f64>) -> Option<f64> {
    let n = if let Some(percent) = s.strip_suffix('%') {
        base? * (percent.parse::<f64>().ok()? / 100.)
    } else {
        s.strip_suffix("px")?.parse().ok()?
    };
    Some(n.clamp(-1e9, 1e9))
}

pub(super) struct Axis {
    pub specified: Option<f64>,
    min: f64,
    max: f64,
}
impl Axis {
    pub fn new(s: &ComputedStyle, key: &str, base: Option<f64>, edges: f64) -> Self {
        let subtract = if s["box-sizing"] == "border-box" {
            edges
        } else {
            0.
        };
        let size = |k: &str| pixels(&s[k], base).map(|v| (v - subtract).max(0.));
        Self {
            specified: size(key),
            min: size(&format!("min-{key}")).unwrap_or(0.),
            max: size(&format!("max-{key}")).unwrap_or(f64::INFINITY),
        }
    }
    pub fn used(&self, auto: f64) -> f64 {
        self.constrain(self.specified.unwrap_or(auto))
    }
    pub fn constrain(&self, n: f64) -> f64 {
        n.min(self.max).max(self.min)
    }
}
