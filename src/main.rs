mod window;
use openbss::net::{DOCUMENT_LIMIT, Loader, Source};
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
            "--window" | "--dom" | "--js" if mode.is_empty() => mode = arg,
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
                println!("openbss --js [файл.js | -]  # выполнить JS");
                println!(
                    "openbss [--window | --png файл.png | --dom | --tokens | --styles | --layout] [--css файл.css] [URL | файл.html | -]\nРазмер окна или PNG: --width 1024 --height 768\nopenbss --layout [--width 1024] [--height 768] [--wireframe схема.svg] [URL | файл.html | -]\nopenbss --css-tokens файл.css\nБез аргументов: демо в окне. Минус: читать из stdin."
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
    let mut source = match path.as_deref() {
        None if mode == "--js" => return Err("Укажите JS-файл или -".into()),
        None if mode == "--css-tokens" => Source::inline(include_str!("css/ua.css")),
        None => Source::demo(),
        Some("-") => {
            let mut s = String::new();
            io::stdin()
                .take(DOCUMENT_LIMIT as u64 + 1)
                .read_to_string(&mut s)
                .map_err(|e| e.to_string())?;
            if s.len() > DOCUMENT_LIMIT {
                return Err("Слишком большой документ".into());
            }
            Source::inline(s)
        }
        Some(p) if p.contains("://") => Source::address(p)?,
        Some(p) => Source::file(std::path::Path::new(p))?,
    };
    if mode.is_empty() {
        mode = "--window".into();
    }
    if mode == "--window" {
        return window::show(source, extra, width as i32, height as i32);
    }
    let mut loader = Loader::default();
    if mode == "--js" {
        let text = source.read(&mut loader, &|| false)?;
        let result = openbss::js::evaluate(&text, Default::default())?;
        for msg in result.log {
            println!("{msg}");
        }
        if result.value != "undefined" {
            println!("{}", result.value);
        }
        return Ok(());
    }
    if matches!(mode.as_str(), "--dom" | "--tokens" | "--css-tokens") {
        let text = source.read(&mut loader, &|| false)?;
        match mode.as_str() {
            "--css-tokens" => {
                for t in openbss::css::tokenize(&text) {
                    println!("{t:?}");
                }
            }
            "--tokens" => {
                for t in openbss::tokenize(&text) {
                    println!("{t:?}");
                }
            }
            _ => print!("{}", openbss::parse(&text)),
        }
        return Ok(());
    }
    let loaded = loader.load(source, &|| false)?;
    for e in &loaded.warnings {
        eprintln!("OpenBSS: {e}");
    }
    let mut page = openbss::paint::Page::from_loaded(loaded, &extra);
    for msg in page.script_messages() {
        eprintln!("JS: {msg}");
    }
    if matches!(mode.as_str(), "--layout" | "--png") {
        let tree = page.reflow(width, height);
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
        let doc = page.doc;
        let styles = page.styles;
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
                ["position", "z-index", "overflow", "background-image"],
                [
                    "flex-direction",
                    "flex-wrap",
                    "justify-content",
                    "align-items",
                ],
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
