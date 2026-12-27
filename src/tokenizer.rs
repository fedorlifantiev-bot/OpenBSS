use crate::entities::decode;
use std::collections::BTreeMap;

/// HTML attributes keyed by ASCII-lowercase names; the first duplicate wins.
pub type Attributes = BTreeMap<String, String>;

/// An HTML token emitted before tree construction and error recovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// A document type declaration, including any external identifiers.
    Doctype {
        /// Lowercase name, if present.
        name: Option<String>,
        /// Whether the tokenizer detected a quirks-triggering syntax error.
        force_quirks: bool,
        /// Optional PUBLIC identifier.
        public_id: Option<String>,
        /// Optional SYSTEM identifier.
        system_id: Option<String>,
    },
    /// Opening tag.
    Start {
        /// ASCII-lowercase tag name.
        name: String,
        /// Decoded attributes.
        attrs: Attributes,
        /// Whether the tag ended with a self-closing slash.
        self_closing: bool,
    },
    /// Closing tag name.
    End(String),
    /// Adjacent character data, using the current element's text mode.
    Text(String),
    /// Comment content without delimiters.
    Comment(String),
    /// Processing instruction target and data.
    Instruction(String, String),
}

fn space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r')
}
fn name(s: &str) -> String {
    s.replace('\0', "�").to_ascii_lowercase()
}

struct Cursor<'a>(&'a str);
impl<'a> Cursor<'a> {
    fn eat(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(prefix) {
            self.0 = rest;
            true
        } else {
            false
        }
    }
    fn take(&mut self, stop: impl Fn(char) -> bool) -> &'a str {
        let (part, rest) = self.0.split_at(self.0.find(stop).unwrap_or(self.0.len()));
        self.0 = rest;
        part
    }
    fn skip_space(&mut self) {
        self.0 = self.0.trim_start_matches(space);
    }
    fn tag(&mut self, end: bool) -> Option<Token> {
        let tag = name(self.take(|c| space(c) || matches!(c, '/' | '>')));
        let mut attrs = Attributes::new();
        loop {
            self.skip_space();
            let self_closing = self.eat("/");
            if self.eat(">") {
                return Some(if end {
                    Token::End(tag)
                } else {
                    Token::Start {
                        name: tag,
                        attrs,
                        self_closing,
                    }
                });
            }
            if self.0.is_empty() {
                return None;
            }
            if self_closing {
                continue;
            }
            let start = self.0;
            self.eat("=");
            self.take(|c| space(c) || matches!(c, '=' | '/' | '>'));
            let key = name(&start[..start.len() - self.0.len()]);
            self.skip_space();
            let value = if self.eat("=") {
                self.skip_space();
                let raw = if let Some(q @ ('\'' | '"')) = self.0.chars().next() {
                    self.0 = &self.0[1..];
                    let v = self.take(|c| c == q);
                    self.0 = self.0.strip_prefix(q)?;
                    v
                } else {
                    self.take(|c| space(c) || c == '>')
                };
                decode(&raw.replace('\0', "�"), true)
            } else {
                String::new()
            };
            attrs.entry(key).or_insert(value);
        }
    }
    fn identifier(&mut self, out: &mut Option<String>) -> bool {
        self.skip_space();
        let Some(q @ ('\'' | '"')) = self.0.chars().next() else {
            return false;
        };
        self.0 = &self.0[1..];
        *out = Some(self.take(|ch| ch == q).replace('\0', "�"));
        if self.0.is_empty() {
            return false;
        }
        self.0 = &self.0[1..];
        self.skip_space();
        true
    }
    fn comment(&mut self) -> Token {
        if self.eat(">") || self.eat("->") {
            return Token::Comment(String::new());
        }
        let start = self.0;
        for (i, _) in start.match_indices('>') {
            let before = &start[..i];
            if let Some(data) = before
                .strip_suffix("--")
                .or_else(|| before.strip_suffix("--!"))
            {
                self.0 = &start[i + 1..];
                return Token::Comment(data.replace('\0', "�"));
            }
        }
        self.0 = "";
        let data = ["--!", "--", "-"]
            .iter()
            .find_map(|p| start.strip_suffix(p))
            .unwrap_or(start);
        Token::Comment(data.replace('\0', "�"))
    }
    fn raw(&mut self, tag: &str) -> String {
        let end = self
            .0
            .match_indices("</")
            .find_map(|(i, _)| {
                let rest = &self.0[i + 2..];
                let candidate = rest.get(..tag.len())?;
                (candidate.eq_ignore_ascii_case(tag)
                    && rest[tag.len()..].starts_with(|c: char| space(c) || c == '/' || c == '>'))
                .then_some(i)
            })
            .unwrap_or(self.0.len());
        let data = self.0[..end].replace('\0', "�");
        self.0 = &self.0[end..];
        if matches!(tag, "title" | "textarea") {
            decode(&data, false)
        } else {
            data
        }
    }
}

fn text(tokens: &mut Vec<Token>, s: String) {
    if s.is_empty() {
        return;
    }
    if let Some(Token::Text(last)) = tokens.last_mut() {
        last.push_str(&s);
    } else {
        tokens.push(Token::Text(s));
    }
}

/// Tokenize UTF-8 HTML, including text modes selected by HTML elements.
pub fn tokenize(input: &str) -> Vec<Token> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut c = Cursor(&normalized);
    let mut tokens = Vec::new();
    while !c.0.is_empty() {
        if !c.eat("<") {
            text(&mut tokens, decode(c.take(|v| v == '<'), false));
            continue;
        }
        if c.eat("!--") {
            tokens.push(c.comment());
            continue;
        }
        if c.0
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("!doctype"))
        {
            c.0 = &c.0[8..];
            c.skip_space();
            let n = name(c.take(|v| space(v) || v == '>'));
            let mut rest = Cursor(c.take(|v| v == '>').trim_start_matches(space));
            let (mut public_id, mut system_id) = (None, None);
            let keyword = rest.0.get(..6).unwrap_or("");
            let valid = if keyword.eq_ignore_ascii_case("public") {
                rest.0 = &rest.0[6..];
                rest.identifier(&mut public_id)
                    && (rest.0.is_empty() || rest.identifier(&mut system_id))
            } else if keyword.eq_ignore_ascii_case("system") {
                rest.0 = &rest.0[6..];
                rest.identifier(&mut system_id)
            } else {
                rest.0.is_empty()
            };
            // Garbage after a completed system ID switches to bogus DOCTYPE
            // without setting force-quirks, even when the input ends there.
            let bogus_tail = system_id.is_some() && !rest.0.is_empty();
            let force_quirks = (!c.eat(">") && !bogus_tail) || n.is_empty() || !valid;
            tokens.push(Token::Doctype {
                name: (!n.is_empty()).then_some(n),
                force_quirks,
                public_id,
                system_id,
            });
            continue;
        }
        if c.eat("?") {
            let raw = c.take(|v| v == '>');
            if !raw.is_empty() && !raw.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
                tokens.push(Token::Comment(format!("?{raw}").replace('\0', "�")));
                c.eat(">");
                continue;
            }
            if !c.eat(">") {
                break;
            }
            let data = raw.strip_suffix('?').unwrap_or(raw);
            let (target, value) = data.split_once(space).unwrap_or((data, ""));
            if target.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
                tokens.push(Token::Instruction(target.into(), value.replace('\0', "�")));
            } else {
                tokens.push(Token::Comment(format!("?{raw}")));
            }
            continue;
        }
        let end = c.eat("/");
        if c.0.starts_with(|v: char| v.is_ascii_alphabetic()) {
            let Some(token) = c.tag(end) else { break };
            let data = match &token {
                Token::Start { name, .. }
                    if matches!(
                        name.as_str(),
                        "script"
                            | "style"
                            | "title"
                            | "textarea"
                            | "iframe"
                            | "xmp"
                            | "noembed"
                            | "noframes"
                    ) =>
                {
                    Some(c.raw(name))
                }
                Token::Start { name, .. } if name == "plaintext" => {
                    Some(std::mem::take(&mut c.0).replace('\0', "�"))
                }
                _ => None,
            };
            tokens.push(token);
            if let Some(data) = data {
                text(&mut tokens, data);
            }
        } else if end && c.eat(">") {
            continue;
        } else if (end && !c.0.is_empty()) || c.eat("!") {
            tokens.push(Token::Comment(c.take(|v| v == '>').replace('\0', "�")));
            c.eat(">");
        } else {
            text(&mut tokens, if end { "</" } else { "<" }.into());
        }
    }
    tokens
}
