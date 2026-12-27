#![forbid(unsafe_code)]

mod isolation;
mod window;
use openbss::net::{DOCUMENT_LIMIT, Loader, Source};
use std::{
    env,
    fmt::Write as _,
    fs,
    io::{self, Read},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    if env::args().nth(1).as_deref() == Some("--renderer") {
        return isolation::worker();
    }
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
                if extra.len() >= 16 {
                    return Err("Лимит --css: 16 файлов до 2 МиБ".into());
                }
                const MAX_CSS: usize = 2 * 1024 * 1024;
                let mut css = String::new();
                fs::File::open(&file)
                    .and_then(|f| f.take(MAX_CSS as u64 + 1).read_to_string(&mut css))
                    .map_err(|e| format!("{file}: {e}"))?;
                if css.len() > MAX_CSS {
                    return Err(format!("{file}: превышен лимит CSS 2 МиБ"));
                }
                extra.push(css);
            }
            "--version" | "-V" => {
                println!("OpenBSS {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!("openbss --js [файл.js | -]  # выполнить JS");
                println!(
                    "openbss [--window | --png файл.png | --dom | --tokens | --styles | --layout] [--css файл.css] [URL | файл.html | -]\nРазмер для --window, --png, --styles и --layout: --width 1024 --height 768\nopenbss --layout [--wireframe схема.svg] [URL | файл.html | -]\nopenbss --css-tokens файл.css\nБез аргументов: демо в окне. Минус: читать из stdin. Для HTTP(S) нужны bubblewrap и prlimit."
                );
                return Ok(());
            }
            _ if path.is_none() && (arg == "-" || !arg.starts_with('-')) => path = Some(arg),
            _ => return Err(format!("Неизвестный аргумент: {arg}. См. --help")),
        }
    }
    if wireframe.is_some()
        || (resized && !matches!(mode.as_str(), "--window" | "--png" | "--styles"))
    {
        if mode.is_empty() {
            mode = "--layout".into();
        }
        if mode != "--layout" {
            return Err("Проверьте режим: --wireframe доступен только для --layout, размеры — для --layout, --styles, --png и --window".into());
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
    let request = Request {
        mode: &mode,
        width,
        height,
        svg: wireframe.is_some(),
        extra: &extra,
    };
    let artifact = if matches!(source.url.scheme(), "http" | "https") {
        isolation::export(source, &request)?
    } else {
        render(source, &mut Loader::default(), &request)?
    };
    if let Some(file) = wireframe {
        fs::write(&file, artifact.svg).map_err(|e| format!("{file}: {e}"))?;
    }
    if let Some(file) = png {
        fs::write(&file, artifact.png).map_err(|e| format!("{file}: {e}"))?;
        println!("{file}: {}", artifact.text);
    } else {
        print!("{}", artifact.text);
    }
    Ok(())
}

struct Request<'a> {
    mode: &'a str,
    width: f64,
    height: f64,
    svg: bool,
    extra: &'a [String],
}
#[derive(Default)]
struct Artifact {
    text: String,
    svg: String,
    png: Vec<u8>,
}
fn sheets(extra: &[String]) -> Vec<openbss::css::Stylesheet> {
    extra
        .iter()
        .map(|s| openbss::css::Stylesheet::parse(s))
        .collect()
}

fn render(
    mut source: Source,
    loader: &mut Loader,
    request: &Request<'_>,
) -> Result<Artifact, String> {
    let (mode, width, height) = (request.mode, request.width, request.height);
    let mut output = Artifact::default();
    if mode == "--js" {
        let text = source.read(loader, &|| false)?;
        let result = openbss::js::evaluate(&text, Default::default())?;
        for msg in result.log {
            writeln!(output.text, "{msg}").unwrap();
        }
        if result.value != "undefined" {
            writeln!(output.text, "{}", result.value).unwrap();
        }
        return Ok(output);
    }
    if matches!(mode, "--dom" | "--tokens" | "--css-tokens") {
        let text = source.read(loader, &|| false)?;
        match mode {
            "--css-tokens" => {
                for t in openbss::css::tokenize(&text) {
                    writeln!(output.text, "{t:?}").unwrap();
                }
            }
            "--tokens" => {
                for t in openbss::tokenize(&text) {
                    writeln!(output.text, "{t:?}").unwrap();
                }
            }
            _ => output.text = openbss::parse(&text).to_string(),
        }
        return Ok(output);
    }
    let loaded = loader.load(source, &|| false)?;
    for e in &loaded.warnings {
        eprintln!("OpenBSS: {e}");
    }
    let page = openbss::paint::Page::from_loaded_at(loaded, &sheets(request.extra), width, height);
    for msg in page.script_messages() {
        eprintln!("JS: {msg}");
    }
    if matches!(mode, "--layout" | "--png") {
        let tree = page.layout(width, height);
        if mode == "--png" {
            let surface = page.raster(&tree)?;
            surface
                .write_to_png(&mut output.png)
                .map_err(|e| e.to_string())?;
            output.text = format!("{} × {} px", surface.width(), surface.height());
            return Ok(output);
        }
        if request.svg {
            output.svg = tree.wireframe(&page.styles);
        }
        output.text = tree.dump(&page.doc);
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
            writeln!(output.text, "{indent}{tag}{name}{classes}").unwrap();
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
                writeln!(output.text, "{indent}  {line}").unwrap();
            }
            for key in ["margin", "padding"] {
                let sides = ["top", "right", "bottom", "left"]
                    .map(|side| s[format!("{key}-{side}").as_str()].as_str());
                writeln!(output.text, "{indent}  {key}: {}", sides.join(" ")).unwrap();
            }
            writeln!(output.text, "{indent}  box-sizing: {}", s["box-sizing"]).unwrap();
            for side in ["top", "right", "bottom", "left"] {
                let parts = ["width", "style", "color"]
                    .map(|key| s[format!("border-{side}-{key}").as_str()].as_str());
                writeln!(output.text, "{indent}  border-{side}: {}", parts.join(" ")).unwrap();
            }
        }
    }
    Ok(output)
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
