use super::syntax::Declaration;

// Property name, initial value, inherited by default.
pub(super) const PROPERTIES: &[(&str, &str, bool)] = &[
    ("font-size", "16px", true),
    ("color", "#000000", true),
    ("background-color", "#00000000", false),
    ("display", "inline", false),
    ("font-weight", "400", true),
    ("font-style", "normal", true),
    ("font-family", "serif", true),
    ("text-align", "start", true),
    ("line-height", "normal", true),
    ("visibility", "visible", true),
    ("width", "auto", false),
    ("height", "auto", false),
    ("margin-top", "0px", false),
    ("margin-right", "0px", false),
    ("margin-bottom", "0px", false),
    ("margin-left", "0px", false),
    ("padding-top", "0px", false),
    ("padding-right", "0px", false),
    ("padding-bottom", "0px", false),
    ("padding-left", "0px", false),
];

fn number(s: &str) -> Option<f64> {
    let n = s.parse::<f64>().ok()?;
    n.is_finite().then_some(n)
}

fn channel(s: &str, alpha: bool) -> Option<u8> {
    let n = if let Some(p) = s.strip_suffix('%') {
        number(p)? * 255. / 100.
    } else {
        number(s)? * if alpha { 255. } else { 1. }
    };
    Some(n.clamp(0., 255.).round() as u8)
}

fn color(s: &str) -> Option<String> {
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 | 4 => Some(format!(
                "#{}",
                hex.chars().flat_map(|c| [c, c]).collect::<String>()
            )),
            6 | 8 => Some(s.into()),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")) {
        let inner = inner.strip_suffix(')')?;
        let (rgb, alpha) = if inner.contains(',') {
            let mut list = inner.split(',').map(str::trim).collect::<Vec<_>>();
            let alpha = if list.len() == 4 { list.pop() } else { None };
            (list, alpha)
        } else {
            let (rgb, a) = inner
                .split_once('/')
                .map_or((inner, None), |(r, a)| (r, Some(a.trim())));
            (rgb.split_ascii_whitespace().collect(), a)
        };
        let [r, g, b] = rgb.as_slice() else {
            return None;
        };
        let mut result = format!(
            "#{:02x}{:02x}{:02x}",
            channel(r, false)?,
            channel(g, false)?,
            channel(b, false)?
        );
        if let Some(a) = alpha {
            result.push_str(&format!("{:02x}", channel(a, true)?));
        }
        return Some(result);
    }
    Some(
        match s {
            "transparent" => "#00000000",
            "currentcolor" => "currentcolor",
            "red" => "#ff0000",
            "green" => "#008000",
            "blue" => "#0000ff",
            "black" => "#000000",
            "white" => "#ffffff",
            "gray" | "grey" => "#808080",
            "silver" => "#c0c0c0",
            "navy" => "#000080",
            "teal" => "#008080",
            "yellow" => "#ffff00",
            "purple" => "#800080",
            "orange" => "#ffa500",
            "aqua" | "cyan" => "#00ffff",
            "fuchsia" | "magenta" => "#ff00ff",
            "lime" => "#00ff00",
            "maroon" => "#800000",
            "olive" => "#808000",
            "rebeccapurple" => "#663399",
            _ => return None,
        }
        .into(),
    )
}

fn length(s: &str) -> Option<(f64, &str)> {
    for unit in ["rem", "em", "px", "%", "pt", "in", "cm", "mm", "pc"] {
        if let Some(n) = s.strip_suffix(unit) {
            return Some((number(n)?, unit));
        }
    }
    Some((number(s)?, ""))
}

fn normalize(key: &str, s: &str) -> Option<String> {
    if matches!(s, "inherit" | "initial" | "unset") {
        return Some(s.into());
    }
    let valid = match key {
        "color" | "background-color" => return color(s),
        "font-weight" => {
            return match s {
                "normal" => Some("400".into()),
                "bold" => Some("700".into()),
                _ => (1..=1000)
                    .contains(&s.parse::<u16>().ok()?)
                    .then(|| s.into()),
            };
        }
        "font-family" => !s.contains(['!', '{', '}']),
        "font-style" => matches!(s, "normal" | "italic" | "oblique"),
        "display" => matches!(
            s,
            "block"
                | "inline"
                | "inline-block"
                | "none"
                | "flex"
                | "grid"
                | "list-item"
                | "table"
                | "contents"
        ),
        "visibility" => matches!(s, "visible" | "hidden" | "collapse"),
        "text-align" => matches!(s, "start" | "end" | "left" | "right" | "center" | "justify"),
        "line-height" if s == "normal" => true,
        _ if s == "auto" => matches!(key, "width" | "height") || key.starts_with("margin-"),
        _ => {
            let (n, u) = length(s)?;
            (n >= 0. || key.starts_with("margin-"))
                && (n == 0. || !u.is_empty() || key == "line-height")
        }
    };
    valid.then(|| s.to_owned())
}

pub(super) fn expand(d: &Declaration) -> Vec<(&'static str, String)> {
    let key = d.key.as_str();
    if matches!(key, "padding" | "margin") {
        let vals: Vec<_> = d.value.split_ascii_whitespace().collect();
        if vals.len() > 1
            && vals
                .iter()
                .any(|s| matches!(*s, "inherit" | "initial" | "unset"))
        {
            return vec![];
        }
        let sides = match vals.as_slice() {
            [a] => [a, a, a, a],
            [a, b] => [a, b, a, b],
            [a, b, c] => [a, b, c, b],
            [a, b, c, d] => [a, b, c, d],
            _ => return vec![],
        };
        return PROPERTIES
            .iter()
            .filter(|(k, ..)| k.starts_with(key))
            .zip(sides)
            .map(|(&(k, ..), v)| Some((k, normalize(k, v)?)))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
    }
    let key = if key == "background" {
        "background-color"
    } else {
        key
    };
    PROPERTIES
        .iter()
        .find(|(k, ..)| *k == key)
        .and_then(|&(k, ..)| normalize(k, &d.value).map(|v| (k, v)))
        .into_iter()
        .collect()
}

pub(super) fn resolve(key: &str, value: &str, font: f64, root: f64) -> String {
    let Some((n, u)) = length(value) else {
        return value.into();
    };
    let scale = match u {
        "rem" => root,
        "em" => font,
        "pt" => 96. / 72.,
        "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "pc" => 16.,
        "%" if matches!(key, "font-size" | "line-height") => font / 100.,
        "" if n == 0. && key != "line-height" => 1.,
        "px" => 1.,
        _ => return value.into(),
    };
    let px = (n * scale).clamp(-1e9, 1e9);
    format!("{}px", (px * 1e6).round() / 1e6)
}
