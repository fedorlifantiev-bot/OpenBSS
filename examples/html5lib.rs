use openbss::{Token, tokenize};
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf};

fn convert(t: Token) -> Value {
    match t {
        Token::Start {
            name,
            attrs,
            self_closing: true,
        } => json!(["StartTag", name, attrs, true]),
        Token::Start { name, attrs, .. } => json!(["StartTag", name, attrs]),
        Token::End(name) => json!(["EndTag", name]),
        Token::Text(s) => json!(["Character", s]),
        Token::Comment(s) => json!(["Comment", s]),
        Token::Instruction(k, v) => json!(["ProcessingInstruction", k, v]),
        Token::Doctype {
            name,
            force_quirks,
            public_id,
            system_id,
        } => {
            json!(["DOCTYPE", name, public_id, system_id, !force_quirks])
        }
    }
}

fn main() {
    let dir = PathBuf::from(
        env::args()
            .nth(1)
            .unwrap_or_else(|| "../LuchEngine/resources/html5lib-tests/tokenizer".into()),
    );
    let mut files = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    let (mut total, mut passed, mut skipped) = (0, 0, 0);
    for file in files {
        if file.extension().is_none_or(|ext| ext != "test") {
            continue;
        }
        let suite: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let Some(tests) = suite["tests"].as_array() else {
            continue;
        };
        let (mut n, mut ok) = (0, 0);
        for t in tests {
            if !t["initialStates"].is_null() || t["doubleEscaped"] == true {
                skipped += 1;
                continue;
            }
            n += 1;
            let actual = Value::Array(
                tokenize(t["input"].as_str().unwrap())
                    .into_iter()
                    .map(convert)
                    .collect(),
            );
            if actual == t["output"] {
                ok += 1;
            } else if env::var_os("DETAIL").is_some() {
                eprintln!(
                    "{}: {} => {actual}, expected {}",
                    t["description"], t["input"], t["output"]
                );
            }
        }
        if n > 0 {
            println!("{}: {ok}/{n}", file.file_name().unwrap().to_string_lossy());
        }
        passed += ok;
        total += n;
    }
    println!("Data state token output: {passed}/{total}, skipped: {skipped}");
    assert!(total > 0);
    assert_eq!(passed, total, "token output mismatch; rerun with DETAIL=1");
}
