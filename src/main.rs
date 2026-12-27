use std::{
    env, fs,
    io::{self, Read},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    let mut path = None;
    let mut mode = String::new();
    let mut extra = vec![];
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tokens" | "--styles" | "--css-tokens" if mode.is_empty() => mode = arg,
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
                    "openbss [--tokens | --styles] [--css файл.css] [файл.html | -]\nopenbss --css-tokens файл.css\nБез аргументов: демо. Минус: читать из stdin."
                );
                return Ok(());
            }
            _ if path.is_none() && (arg == "-" || !arg.starts_with('-')) => path = Some(arg),
            _ => return Err(format!("Неизвестный аргумент: {arg}. См. --help")),
        }
    }
    if !extra.is_empty() {
        if mode.is_empty() {
            mode = "--styles".into();
        }
        if mode != "--styles" {
            return Err("--css используется только с --styles".into());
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
    if mode == "--styles" {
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
