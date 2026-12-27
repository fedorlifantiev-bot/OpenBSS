use super::syntax::Declaration;

// Property name, initial value, inherited by default.
pub(super) const PROPERTIES: &[(&str, &str, bool)] = &[
    ("font-size", "16px", true),
    ("color", "#000000", true),
    ("background-color", "#00000000", false),
    ("background-image", "none", false),
    ("background-repeat", "repeat", false),
    ("background-size", "auto", false),
    ("background-position", "left", false),
    ("letter-spacing", "normal", true),
    ("word-spacing", "normal", true),
    ("position", "static", false),
    ("top", "auto", false),
    ("left", "auto", false),
    ("bottom", "auto", false),
    ("right", "auto", false),
    ("z-index", "auto", false),
    ("overflow", "visible", false),
    ("flex-direction", "row", false),
    ("flex-wrap", "nowrap", false),
    ("flex-basis", "auto", false),
    ("flex-grow", "0", false),
    ("flex-shrink", "1", false),
    ("order", "0", false),
    ("justify-content", "flex-start", false),
    ("align-items", "stretch", false),
    ("align-self", "auto", false),
    ("row-gap", "0px", false),
    ("column-gap", "0px", false),
    ("display", "inline", false),
    ("font-weight", "400", true),
    ("font-style", "normal", true),
    ("font-family", "serif", true),
    ("text-align", "start", true),
    ("line-height", "normal", true),
    ("visibility", "visible", true),
    ("width", "auto", false),
    ("height", "auto", false),
    ("box-sizing", "content-box", false),
    ("border-radius", "0px", false),
    ("min-width", "0px", false),
    ("max-width", "none", false),
    ("min-height", "0px", false),
    ("max-height", "none", false),
    ("border-top-width", "3px", false),
    ("border-right-width", "3px", false),
    ("border-bottom-width", "3px", false),
    ("border-left-width", "3px", false),
    ("border-top-style", "none", false),
    ("border-right-style", "none", false),
    ("border-bottom-style", "none", false),
    ("border-left-style", "none", false),
    ("border-top-color", "currentcolor", false),
    ("border-right-color", "currentcolor", false),
    ("border-bottom-color", "currentcolor", false),
    ("border-left-color", "currentcolor", false),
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
    // Match longer suffixes before their tails (rem/em and vmin/in).
    for unit in [
        "rem", "em", "px", "%", "pt", "vmin", "in", "cm", "mm", "pc", "vw", "vh", "vmax",
    ] {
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
        "position" => matches!(s, "static" | "relative" | "absolute" | "fixed"),
        "top" | "left" | "bottom" | "right" => {
            s == "auto" || length(s).is_some_and(|(n, u)| n == 0. || !u.is_empty())
        }
        "z-index" | "order" => (key == "z-index" && s == "auto") || s.parse::<i32>().is_ok(),
        "overflow" => matches!(s, "visible" | "hidden" | "clip" | "auto" | "scroll"),
        "flex-direction" => matches!(s, "row" | "row-reverse" | "column" | "column-reverse"),
        "flex-wrap" => matches!(s, "nowrap" | "wrap" | "wrap-reverse"),
        "flex-grow" | "flex-shrink" => number(s).is_some_and(|v| (0.0..=1e6).contains(&v)),
        "flex-basis" if s == "auto" => true,
        "justify-content" => matches!(
            s,
            "flex-start"
                | "start"
                | "flex-end"
                | "end"
                | "center"
                | "space-between"
                | "space-around"
                | "space-evenly"
        ),
        "align-self" if s == "auto" => true,
        "align-items" | "align-self" => matches!(
            s,
            "start" | "end" | "flex-start" | "flex-end" | "center" | "stretch"
        ),
        "letter-spacing" | "word-spacing" => {
            s == "normal" || length(s).is_some_and(|(n, u)| n == 0. || !matches!(u, "" | "%"))
        }
        "background-image" => s == "none" || image_url(s).is_some(),
        "background-position" => matches!(
            s,
            "left" | "center" | "right" | "top" | "bottom" | "center center"
        ),
        "background-size" => matches!(s, "auto" | "cover" | "contain"),
        "background-repeat" => matches!(s, "repeat" | "no-repeat" | "repeat-x" | "repeat-y"),
        "box-sizing" => matches!(s, "content-box" | "border-box"),
        "max-width" | "max-height" if s == "none" => true,
        k if k.starts_with("border-") && k.ends_with("-color") => return color(s),
        k if k.starts_with("border-") && k.ends_with("-style") => matches!(
            s,
            "none"
                | "hidden"
                | "solid"
                | "dashed"
                | "dotted"
                | "double"
                | "inset"
                | "outset"
                | "ridge"
                | "groove"
        ),
        k if k.starts_with("border-") && k.ends_with("-width") => {
            match s {
                "thin" => return Some("1px".into()),
                "medium" => return Some("3px".into()),
                "thick" => return Some("5px".into()),
                _ => (),
            }
            let (n, u) = length(s)?;
            n >= 0. && u != "%" && (n == 0. || !u.is_empty())
        }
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
                | "table-row"
                | "table-row-group"
                | "table-cell"
                | "inline-flex"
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

fn border(key: &str, value: &str) -> Option<Vec<(&'static str, String)>> {
    let mut parts = [None, None, None];
    let kinds = ["border-top-width", "border-top-style", "border-top-color"];
    if matches!(value, "inherit" | "initial" | "unset") {
        parts.fill(Some(value.into()));
    } else {
        for word in value.split_ascii_whitespace() {
            if matches!(word, "inherit" | "initial" | "unset") {
                return None;
            }
            let (i, v) = kinds
                .iter()
                .enumerate()
                .find_map(|(i, k)| Some((i, normalize(k, word)?)))?;
            if parts[i].replace(v).is_some() {
                return None;
            }
        }
    }
    let mut out = vec![];
    for &(k, initial, _) in PROPERTIES {
        if k.starts_with(key) && k != "border-radius" {
            let i = if k.ends_with("-width") {
                0
            } else if k.ends_with("-style") {
                1
            } else {
                2
            };
            out.push((k, parts[i].clone().unwrap_or_else(|| initial.into())));
        }
    }
    Some(out)
}

pub(super) fn image_url(value: &str) -> Option<&str> {
    let (_, after) = value.split_once("url(")?;
    let src = after.split_once(')')?.0.trim().trim_matches(['\'', '"']);
    (!src.is_empty()).then_some(src)
}

fn shorthand(key: &str, value: &str) -> Option<Vec<(&'static str, String)>> {
    let words: Vec<_> = value.split_ascii_whitespace().collect();
    let mut out = vec![];
    match key {
        "gap" => {
            if words.len() > 2 {
                return None;
            }
            out.push(("row-gap", normalize("row-gap", words.first()?)?));
            out.push(("column-gap", normalize("column-gap", words.last()?)?));
        }
        "flex" => {
            let (grow, shrink, basis) = match words.as_slice() {
                ["none"] => ("0", "0", "auto"),
                ["auto"] => ("1", "1", "auto"),
                ["initial"] => ("0", "1", "auto"),
                [a] if number(a).is_some() => (*a, "1", "0px"),
                [a] => ("1", "1", *a),
                [a, b] if number(b).is_some() => (*a, *b, "0px"),
                [a, b] => (*a, "1", *b),
                [a, b, c] => (*a, *b, *c),
                _ => return None,
            };
            for (k, v) in [
                ("flex-grow", grow),
                ("flex-shrink", shrink),
                ("flex-basis", basis),
            ] {
                out.push((k, normalize(k, v)?));
            }
        }
        "font" => {
            for (i, w) in words.iter().enumerate() {
                let (size, line) = w.split_once('/').unwrap_or((w, "normal"));
                if let Some(v) = normalize("font-size", size) {
                    if i + 1 >= words.len() {
                        return None;
                    }
                    out.push(("font-size", v));
                    out.push(("line-height", normalize("line-height", line)?));
                    out.push(("font-family", words[i + 1..].join(" ")));
                    return Some(out);
                }
                if let Some(v) = normalize("font-style", w) {
                    out.push(("font-style", v));
                } else {
                    out.push(("font-weight", normalize("font-weight", w)?));
                }
            }
            return None;
        }
        "background" => {
            if let Some(src) = image_url(value) {
                out.push(("background-image", format!("url(\"{src}\")")));
            } else if let Some(c) = normalize("background-color", value) {
                return Some(vec![
                    ("background-color", c),
                    ("background-image", "none".into()),
                ]);
            }
            for word in value.split([' ', '/']).filter(|v| !v.is_empty()) {
                for k in [
                    "background-color",
                    "background-size",
                    "background-position",
                    "background-repeat",
                    "background-image",
                ] {
                    if let Some(val) = normalize(k, word) {
                        out.push((k, val));
                        break;
                    }
                }
            }
        }
        _ => return None,
    }
    Some(out)
}

pub(super) fn expand(d: &Declaration) -> Vec<(&'static str, String)> {
    let key = d.key.as_str();
    if matches!(key, "gap" | "flex" | "font" | "background") {
        return shorthand(key, &d.value).unwrap_or_default();
    }
    if matches!(
        key,
        "border" | "border-left" | "border-right" | "border-top" | "border-bottom"
    ) {
        return border(key, &d.value).unwrap_or_default();
    }
    if matches!(
        key,
        "padding" | "margin" | "border-width" | "border-style" | "border-color"
    ) {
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
            .filter(|(k, ..)| match key.strip_prefix("border") {
                Some(suffix) => k.starts_with("border-") && k.ends_with(suffix),
                None => k.starts_with(key),
            })
            .zip(sides)
            .map(|(&(k, ..), v)| Some((k, normalize(k, v)?)))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
    }
    PROPERTIES
        .iter()
        .find(|(k, ..)| *k == key)
        .and_then(|&(k, ..)| normalize(k, &d.value).map(|v| (k, v)))
        .into_iter()
        .collect()
}

pub(super) fn resolve(
    key: &str,
    value: &str,
    font: f64,
    root: f64,
    (width, height): (f64, f64),
) -> String {
    if matches!(key, "flex-grow" | "flex-shrink" | "order" | "z-index") {
        return value.into();
    }
    let Some((n, u)) = length(value) else {
        return value.into();
    };
    let scale = match u {
        "vw" => width / 100.,
        "vh" => height / 100.,
        "vmin" => width.min(height) / 100.,
        "vmax" => width.max(height) / 100.,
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
