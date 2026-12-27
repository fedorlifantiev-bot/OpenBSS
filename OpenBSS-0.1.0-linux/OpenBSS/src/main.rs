use std::{
    env, fs,
    io::{self, Read},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    let mut path = None;
    let mut tokens = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--tokens" => tokens = true,
            "--version" | "-V" => {
                println!("OpenBSS {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!(
                    "openbss [--tokens] [файл.html | -]\nБез аргументов: демо. Минус: читать HTML из stdin."
                );
                return Ok(());
            }
            _ if path.is_none() && (arg == "-" || !arg.starts_with('-')) => path = Some(arg),
            _ => return Err(format!("Неизвестный аргумент: {arg}. См. --help")),
        }
    }
    let source = match path.as_deref() {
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
    if tokens {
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
