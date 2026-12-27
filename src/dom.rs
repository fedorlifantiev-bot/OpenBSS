use crate::{Attributes, Token, tokenize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Document,
    Doctype(String),
    Comment(String),
    Instruction(String, String),
    Text(String),
    Element { name: String, attrs: Attributes },
}

#[derive(Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}
impl Node {
    pub fn tag(&self) -> Option<&str> {
        if let Kind::Element { name, .. } = &self.kind {
            Some(name)
        } else {
            None
        }
    }
    pub fn attr(&self, key: &str) -> Option<&str> {
        if let Kind::Element { attrs, .. } = &self.kind {
            attrs.get(&key.to_ascii_lowercase()).map(String::as_str)
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub struct Document {
    nodes: Vec<Node>,
}
impl Document {
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }
    /// Replace or remove an element attribute without changing the arena index.
    pub fn set_attr(&mut self, id: NodeId, key: &str, value: Option<&str>) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[id.0].kind {
            let key = key.to_ascii_lowercase();
            match value {
                Some(v) => {
                    attrs.insert(key, v.replace('\0', "�"));
                }
                None => {
                    attrs.remove(&key);
                }
            }
        }
    }
    pub fn ancestors(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(Some(id), |&i| self.node(i).parent)
    }
    pub fn walk(&self, root: NodeId) -> impl Iterator<Item = (NodeId, usize)> + '_ {
        let mut stack = vec![(root, 0)];
        std::iter::from_fn(move || {
            let (id, depth) = stack.pop()?;
            stack.extend(
                self.node(id)
                    .children
                    .iter()
                    .rev()
                    .map(|&child| (child, depth + 1)),
            );
            Some((id, depth))
        })
    }
    pub fn get_element_by_id(&self, key: &str) -> Option<NodeId> {
        self.walk(self.root())
            .find_map(|(id, _)| (self.node(id).attr("id") == Some(key)).then_some(id))
    }
    pub fn by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = NodeId> + 'a {
        self.walk(self.root()).filter_map(move |(id, _)| {
            self.node(id)
                .tag()
                .is_some_and(|n| n.eq_ignore_ascii_case(tag))
                .then_some(id)
        })
    }
    pub fn text_content(&self, id: NodeId) -> String {
        self.walk(id)
            .filter_map(|(child, _)| match &self.node(child).kind {
                Kind::Text(s) => Some(s.as_str()),
                _ => None,
            })
            .collect()
    }
    /// Replace children with a text node. Detached handles keep their original indices.
    pub fn set_text_content(&mut self, id: NodeId, text: &str) {
        if self.node(id).tag().is_none() {
            return;
        }
        let text = text.replace('\0', "�");
        if !text.is_empty()
            && let [child] = self.nodes[id.0].children.as_slice()
        {
            let child = *child;
            if let Kind::Text(v) = &mut self.nodes[child.0].kind {
                *v = text;
                return;
            }
        }
        for old in std::mem::take(&mut self.nodes[id.0].children) {
            self.nodes[old.0].parent = None;
        }
        if !text.is_empty() {
            self.append(id, Kind::Text(text));
        }
    }
    pub(crate) fn control_text(&self, id: NodeId) -> Option<String> {
        let node = self.node(id);
        let value = node.attr("value").unwrap_or("");
        let checked = node.attr("checked").is_some();
        Some(match node.tag()? {
            "input" => match node.attr("type").unwrap_or("text") {
                "checkbox" => {
                    if checked {
                        "✓".into()
                    } else {
                        String::new()
                    }
                }
                "radio" => {
                    if checked {
                        "●".into()
                    } else {
                        String::new()
                    }
                }
                "submit" if value.is_empty() => "Отправить".into(),
                _ if value.is_empty() => node.attr("placeholder").unwrap_or("").into(),
                "password" => "•".repeat(value.chars().count()),
                _ => value.into(),
            },
            "select" => self
                .selected(id)
                .map(|o| format!("{} ▾", self.text_content(o)))
                .unwrap_or_default(),
            "textarea" => node
                .attr("value")
                .map(str::to_owned)
                .unwrap_or_else(|| self.text_content(id)),
            _ => return None,
        })
    }
    pub(crate) fn selected(&self, id: NodeId) -> Option<NodeId> {
        self.walk(id)
            .map(|(i, _)| i)
            .filter(|&i| self.node(i).tag() == Some("option"))
            .max_by_key(|&i| {
                (
                    self.node(i).attr("selected").is_some(),
                    std::cmp::Reverse(i.0),
                )
            })
    }
    fn append(&mut self, parent: NodeId, kind: Kind) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            kind,
            parent: Some(parent),
            children: vec![],
        });
        self.nodes[parent.0].children.push(id);
        id
    }
    fn merge(&mut self, id: NodeId, new: Attributes) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[id.0].kind {
            for (k, v) in new {
                attrs.entry(k).or_insert(v);
            }
        }
    }
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (id, depth) in self.walk(self.root()) {
            write!(f, "{:width$}", "", width = depth * 2)?;
            match &self.node(id).kind {
                Kind::Document => writeln!(f, "#document")?,
                Kind::Doctype(s) => writeln!(f, "<!DOCTYPE {s}>")?,
                Kind::Comment(s) => writeln!(f, "<!--{s}-->")?,
                Kind::Instruction(k, v) => writeln!(f, "<?{k} {v}?>")?,
                Kind::Text(s) => writeln!(f, "{s:?}")?,
                Kind::Element { name, attrs } => {
                    write!(f, "<{name}")?;
                    for (k, v) in attrs {
                        write!(f, " {k}={v:?}")?;
                    }
                    writeln!(f, ">")?;
                }
            }
        }
        Ok(())
    }
}

fn void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
fn closes_p(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "div"
            | "dl"
            | "fieldset"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "ul"
    )
}

fn close(doc: &Document, stack: &mut Vec<NodeId>, name: &str) {
    for i in (1..stack.len()).rev() {
        let tag = doc.node(stack[i]).tag().unwrap();
        if tag == name {
            stack.truncate(i);
            return;
        }
        if name == "li" && matches!(tag, "ol" | "ul") {
            return;
        }
    }
}

/// Build a document with implicit html/head/body and basic HTML error recovery.
pub fn parse(input: &str) -> Document {
    let mut doc = Document {
        nodes: vec![Node {
            kind: Kind::Document,
            parent: None,
            children: vec![],
        }],
    };
    let mut tokens = tokenize(input).into_iter().peekable();
    while let Some(token) = tokens.peek() {
        match token {
            Token::Doctype { name, .. } => {
                doc.append(doc.root(), Kind::Doctype(name.clone().unwrap_or_default()));
            }
            Token::Instruction(k, v) => {
                doc.append(doc.root(), Kind::Instruction(k.clone(), v.clone()));
            }
            Token::Comment(s) => {
                doc.append(doc.root(), Kind::Comment(s.clone()));
            }
            Token::Text(s) if s.trim_ascii().is_empty() => (),
            _ => break,
        }
        tokens.next();
    }
    let element = |name: &str| Kind::Element {
        name: name.into(),
        attrs: Attributes::new(),
    };
    let html = doc.append(doc.root(), element("html"));
    let head = doc.append(html, element("head"));
    let body = doc.append(html, element("body"));
    let mut stack = vec![head];
    for token in tokens {
        match token {
            Token::Start { name, attrs, .. } => {
                match name.as_str() {
                    "html" => {
                        doc.merge(html, attrs);
                        continue;
                    }
                    "head" => {
                        doc.merge(head, attrs);
                        continue;
                    }
                    "body" => {
                        doc.merge(body, attrs);
                        if stack[0] == head {
                            stack = vec![body];
                        }
                        continue;
                    }
                    "title" | "style" | "link" | "meta" | "base" | "script" | "noscript" => (),
                    _ if stack[0] == head => stack = vec![body],
                    _ => (),
                }
                if closes_p(&name) {
                    close(&doc, &mut stack, "p");
                }
                if name == "li" {
                    close(&doc, &mut stack, "li");
                }
                if matches!(name.as_str(), "td" | "th" | "tr" | "option") {
                    for i in (1..stack.len()).rev() {
                        let tag = doc.node(stack[i]).tag().unwrap_or("");
                        if matches!(tag, "table" | "select") {
                            break;
                        }
                        if tag == name || matches!((name.as_str(), tag), ("td" | "th", "td" | "th"))
                        {
                            stack.truncate(i);
                            break;
                        }
                    }
                }
                let push = !void(&name) && stack.len() < 512;
                let id = doc.append(*stack.last().unwrap(), Kind::Element { name, attrs });
                if push {
                    stack.push(id);
                }
            }
            Token::End(name) if name == "head" && stack[0] == head => stack = vec![body],
            Token::End(name) => close(&doc, &mut stack, &name),
            Token::Text(s) => {
                if stack.as_slice() == [head] {
                    if s.trim_ascii().is_empty() {
                        continue;
                    }
                    stack[0] = body;
                }
                let parent = *stack.last().unwrap();
                let s = s.replace('\0', "");
                if s.is_empty() {
                    continue;
                }
                if let Some(&last) = doc.node(parent).children.last()
                    && let Kind::Text(prev) = &mut doc.nodes[last.0].kind
                {
                    prev.push_str(&s);
                } else {
                    doc.append(parent, Kind::Text(s));
                }
            }
            Token::Comment(s) => {
                doc.append(*stack.last().unwrap(), Kind::Comment(s));
            }
            Token::Doctype { .. } => (),
            Token::Instruction(k, v) => {
                doc.append(*stack.last().unwrap(), Kind::Instruction(k, v));
            }
        }
    }
    doc
}
