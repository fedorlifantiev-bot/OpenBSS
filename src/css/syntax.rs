use super::selectors::Selector;

/// Lexical unit used by the CSS subset parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// A sequence of identifier or number characters.
    Word(String),
    /// Contents of a quoted string.
    Quoted(String),
    /// A single punctuation character.
    Symbol(char),
    /// One or more whitespace characters.
    Space,
}
use Token::*;

/// Split CSS into tokens, discarding comments and coalescing whitespace.
pub fn tokenize(input: &str) -> Vec<Token> {
    let mut chars = input.chars().peekable();
    let mut out = vec![];
    while let Some(c) = chars.next() {
        let word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
        match c {
            '/' if chars.next_if_eq(&'*').is_some() => {
                while let Some(ch) = chars.next() {
                    if ch == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
            }
            '\'' | '"' => {
                let mut s = String::new();
                while let Some(ch) = chars.next() {
                    if ch == c {
                        break;
                    }
                    if ch == '\\' {
                        if let Some(escaped) = chars.next() {
                            s.push(escaped);
                        }
                    } else {
                        s.push(ch);
                    }
                }
                out.push(Quoted(s));
            }
            c if c.is_ascii_whitespace() => {
                if out.last() != Some(&Space) {
                    out.push(Space);
                }
            }
            c if word(c) => {
                let mut s = c.to_string();
                while let Some(ch) = chars.next_if(|&ch| word(ch)) {
                    s.push(ch);
                }
                out.push(Word(s));
            }
            _ => out.push(Symbol(c)),
        }
    }
    out
}

pub(super) fn trim(mut t: &[Token]) -> &[Token] {
    while let [Space, rest @ ..] = t {
        t = rest;
    }
    while let [rest @ .., Space] = t {
        t = rest;
    }
    t
}

fn boundary(t: &[Token], delims: &str) -> usize {
    let mut depth = 0usize;
    for (i, token) in t.iter().enumerate() {
        if let Symbol(c) = token {
            if depth == 0 && delims.contains(*c) {
                return i;
            }
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => (),
            }
        }
    }
    t.len()
}

#[derive(Debug, Clone)]
pub(super) struct Declaration {
    pub key: String,
    pub value: String,
    pub important: bool,
}

pub(super) fn declarations(mut input: &[Token]) -> Vec<Declaration> {
    let mut out = vec![];
    while !input.is_empty() {
        let end = boundary(input, ";");
        let part = trim(&input[..end]);
        input = input.get(end + 1..).unwrap_or_default();
        let Some(colon) = part.iter().position(|v| *v == Symbol(':')) else {
            continue;
        };
        let [Word(key)] = trim(&part[..colon]) else {
            continue;
        };
        let mut values = trim(&part[colon + 1..]);
        let mut important = false;
        if let [prefix @ .., Word(s)] = values
            && s.eq_ignore_ascii_case("important")
            && let [rest @ .., Symbol('!')] = trim(prefix)
        {
            values = trim(rest);
            important = true;
        }
        let mut value = String::new();
        let mut url = false;
        for v in values {
            match v {
                Word(s) if url => value.push_str(s),
                Word(s) => {
                    url = s.eq_ignore_ascii_case("url");
                    value.push_str(&s.to_ascii_lowercase());
                }
                Space => value.push(' '),
                Symbol(c) => {
                    if *c == ')' {
                        url = false;
                    }
                    value.push(*c);
                }
                Quoted(s) => value.push_str(&format!("{s:?}")),
            }
        }
        if !value.is_empty() {
            out.push(Declaration {
                key: key.to_ascii_lowercase(),
                value,
                important,
            });
        }
    }
    out
}

#[derive(Debug, Clone)]
pub(super) struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
    pub media: Vec<String>,
}

/// Reusable parsed author rules, including their media conditions.
#[derive(Debug, Default, Clone)]
pub struct Stylesheet {
    pub(super) rules: Vec<Rule>,
}
impl Stylesheet {
    /// Parse CSS text without fetching resources. Unsupported rules are skipped.
    pub fn parse(css: &str) -> Self {
        let mut sheet = Self::default();
        sheet.parse_rules(&tokenize(css), &mut Vec::new());
        sheet
    }
    fn parse_rules(&mut self, tokens: &[Token], media: &mut Vec<String>) {
        let mut t = trim(tokens);
        while !t.is_empty() {
            let i = boundary(t, "{;");
            let Some(delim) = t.get(i) else { break };
            let prelude = trim(&t[..i]);
            t = &t[i + 1..];
            if *delim == Symbol(';') {
                t = trim(t);
                continue;
            }
            let end = boundary(t, "}");
            let body = &t[..end];
            t = trim(t.get(end + 1..).unwrap_or_default());
            if prelude.first() == Some(&Symbol('@')) {
                if let [_, Word(name), query @ ..] = prelude
                    && name.eq_ignore_ascii_case("media")
                    && media.len() < 8
                {
                    let mut text = String::new();
                    for token in query {
                        match token {
                            Word(w) => text.push_str(w),
                            Symbol(ch) => text.push(*ch),
                            Space => text.push(' '),
                            Quoted(_) => text.push('?'),
                        }
                    }
                    media.push(text);
                    self.parse_rules(body, media);
                    media.pop();
                }
                continue;
            }
            let Some(selectors) = prelude
                .split(|v| *v == Symbol(','))
                .map(Selector::parse)
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            self.rules.push(Rule {
                selectors,
                declarations: declarations(body),
                media: media.clone(),
            });
        }
    }
    /// Number of parsed style rules, including those in inactive media blocks.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }
}
