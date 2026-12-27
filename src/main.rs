mod window;
use std::{
    env, fs,
    io::{self, Read},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    let mut path = None;
    let mut mode = String::new();
    let mut extra = vec![];
    let (mut width, mut height) = (1024., 768.);
    let mut resized = false;
    let mut wireframe = None;
    let mut png = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--png" if mode.is_empty() => {
                png = Some(
                    args.next()
                        .filter(|f| f.ends_with(".png"))
                        .ok_or("После --png укажите имя файла .png")?,
                );
                mode = arg;
            }
            "--window" | "--dom" if mode.is_empty() => mode = arg,
            "--wireframe" => {
                wireframe = Some(
                    args.next()
                        .filter(|s| s.ends_with(".svg"))
                        .ok_or("После --wireframe укажите имя файла .svg")?,
                );
            }
            "--tokens" | "--styles" | "--css-tokens" | "--layout" if mode.is_empty() => mode = arg,
            "--width" | "--height" => {
                let value = args
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .filter(|&n| (1..=100000).contains(&n))
                    .ok_or_else(|| format!("{arg}: укажите размер от 1 до 100000 px"))?;
                if arg == "--width" {
                    width = value as f64;
                } else {
                    height = value as f64;
                }
                resized = true;
            }
            "--css" => {
                let file = args.next().ok_or("Укажите файл после --css")?;
                let css = fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
                extra.push(openbss::css::Stylesheet::parse(&css));
            }
            "--version" | "-V" => {
                println!("OpenBSS {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!(
                    "openbss [--window | --png файл.png | --dom | --tokens | --styles | --layout] [--css файл.css] [файл.html | -]\nРазмер окна или PNG: --width 1024 --height 768\nopenbss --layout [--width 1024] [--height 768] [--wireframe схема.svg] [файл.html | -]\nopenbss --css-tokens файл.css\nБез аргументов: демо в окне. Минус: читать из stdin."
                );
                return Ok(());
            }
            _ if path.is_none() && (arg == "-" || !arg.starts_with('-')) => path = Some(arg),
            _ => return Err(format!("Неизвестный аргумент: {arg}. См. --help")),
        }
    }
    if wireframe.is_some() || (resized && !matches!(mode.as_str(), "--window" | "--png")) {
        if mode.is_empty() {
            mode = "--layout".into();
        }
        if mode != "--layout" {
            return Err("Размер окна и SVG-схема доступны для --layout".into());
        }
    }
    if !extra.is_empty() {
        if mode.is_empty() {
            mode = "--styles".into();
        }
        if !matches!(
            mode.as_str(),
            "--styles" | "--layout" | "--window" | "--png"
        ) {
            return Err("--css используется с --styles, --layout, --window или --png".into());
        }
    }
    let source = match path.as_deref() {
        None if mode == "--css-tokens" => include_str!("css/ua.css").to_owned(),
        None => include_str!("../demo.html").to_owned(),
        Some("-") => {
            let mut s = String::new();
            io::stdin()
                .read_to_string(&mut s)
                .map_err(|e| e.to_string())?;
            s
        }
        Some(p) => fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?,
    };
    if mode.is_empty() {
        mode = "--window".into();
    }
    if matches!(mode.as_str(), "--layout" | "--window" | "--png") {
        let doc = openbss::parse(&source);
        let base = path
            .as_deref()
            .filter(|p| *p != "-")
            .and_then(|p| std::path::Path::new(p).canonicalize().ok())
            .and_then(|p| p.parent().map(|v| v.to_owned()));
        let page = openbss::paint::Page::new(doc, &extra, base.as_deref());
        if mode == "--window" {
            return window::show(page, width as i32, height as i32);
        }
        let tree = page.layout(width, height);
        if let Some(file) = png {
            let surface = page.raster(&tree)?;
            let mut output = fs::File::create(&file).map_err(|e| format!("{file}: {e}"))?;
            surface
                .write_to_png(&mut output)
                .map_err(|e| e.to_string())?;
            println!("{file}: {} × {} px", surface.width(), surface.height());
            return Ok(());
        }
        if let Some(file) = wireframe {
            fs::write(&file, tree.wireframe(&page.styles)).map_err(|e| format!("{file}: {e}"))?;
        }
        print!("{}", tree.dump(&page.doc));
    } else if mode == "--styles" {
        let doc = openbss::parse(&source);
        let styles = openbss::css::compute(&doc, &extra);
        for (id, depth) in doc.walk(doc.root()) {
            let node = doc.node(id);
            let Some(tag) = node.tag() else { continue };
            let indent = "  ".repeat(depth - 1);
            let name = node.attr("id").map_or(String::new(), |s| format!("#{s}"));
            let classes = node
                .attr("class")
                .unwrap_or("")
                .split_ascii_whitespace()
                .map(|s| format!(".{s}"))
                .collect::<String>();
            println!("{indent}{tag}{name}{classes}");
            let s = &styles[&id];
            for keys in [
                ["display", "width", "height", "visibility"],
                ["min-width", "max-width", "min-height", "max-height"],
                ["color", "background-color", "text-align", "line-height"],
                ["font-family", "font-size", "font-weight", "font-style"],
            ] {
                let line = keys.map(|k| format!("{k}: {}", s[k])).join("; ");
                println!("{indent}  {line}");
            }
            for key in ["margin", "padding"] {
                let sides = ["top", "right", "bottom", "left"]
                    .map(|side| s[format!("{key}-{side}").as_str()].as_str());
                println!("{indent}  {key}: {}", sides.join(" "));
            }
            println!("{indent}  box-sizing: {}", s["box-sizing"]);
            for side in ["top", "right", "bottom", "left"] {
                let parts = ["width", "style", "color"]
                    .map(|key| s[format!("border-{side}-{key}").as_str()].as_str());
                println!("{indent}  border-{side}: {}", parts.join(" "));
            }
        }
    } else if mode == "--css-tokens" {
        for t in openbss::css::tokenize(&source) {
            println!("{t:?}");
        }
    } else if mode == "--tokens" {
        for t in openbss::tokenize(&source) {
            println!("{t:?}");
        }
    } else {
        print!("{}", openbss::parse(&source));
    }
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("OpenBSS: {e}");
            ExitCode::FAILURE
        }
    }
}
