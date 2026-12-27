//! Only explicit DOM capabilities are exposed to programs. No raw Rust or GTK handles.
use super::{Function, Limits, Result, Runtime, Scope, Value, parser};
use crate::{Document, NodeId, events::Event};
use std::rc::Rc;

struct Handler {
    node: NodeId,
    name: String,
    callback: Rc<Function>,
    property: bool,
}

pub(crate) struct Scripts {
    pub(super) scopes: Vec<Scope>,
    handlers: Vec<Handler>,
    pub messages: Vec<String>,
    remaining: usize,
    pub dirty_styles: Vec<NodeId>,
}

impl Default for Scripts {
    fn default() -> Self {
        Self {
            scopes: vec![Scope::new()],
            handlers: vec![],
            messages: vec![],
            remaining: 8 * 1024 * 1024,
            dirty_styles: vec![],
        }
    }
}

pub(crate) struct Dispatch {
    pub prevented: bool,
    pub changed: bool,
    pub error: Option<String>,
}

impl Scripts {
    pub fn start(&mut self, doc: &mut Document) {
        let ids: Vec<_> = doc
            .by_tag("script")
            .filter(|&id| {
                let n = doc.node(id);
                n.attr("src").is_none()
                    && matches!(
                        n.attr("type")
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase()
                            .as_str(),
                        "" | "text/javascript" | "application/javascript"
                    )
            })
            .take(32)
            .collect();
        if ids.is_empty() {
            return;
        }
        let mut rt = Runtime::new(Limits::default(), self, Some(doc));
        for id in ids {
            let source = doc_text(&rt, id);
            if let Err(e) = rt.run(&source) {
                rt.log.push(e);
            }
            if rt.tick().is_err() {
                break;
            }
        }
        rt.finish();
    }
    pub fn dispatch(&mut self, doc: &mut Document, event: Event) -> Dispatch {
        let path: Vec<_> = doc.ancestors(event.target).collect();
        let mut rt = Runtime::new(Limits::default(), self, Some(doc));
        rt.event = Some(event);
        let mut error = None;
        for id in path {
            rt.current = Some(id);
            if let Err(e) = rt.listeners(id, event.name) {
                error = Some(e);
                break;
            }
        }
        let out = Dispatch {
            prevented: rt.prevented,
            changed: rt.changed,
            error,
        };
        rt.finish();
        out
    }
}

fn doc_text(rt: &Runtime<'_>, id: NodeId) -> String {
    rt.doc
        .as_ref()
        .map(|d| d.text_content(id))
        .unwrap_or_default()
}
fn arg(args: &[Value], i: usize) -> Result<String> {
    args.get(i)
        .map(ToString::to_string)
        .ok_or_else(|| "Нет аргумента DOM".into())
}
fn node_value(id: Option<NodeId>) -> Value {
    id.map_or(Value::Null, Value::Element)
}
fn css_key(name: &str) -> String {
    let mut result = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            result.push('-');
        }
        result.push(c.to_ascii_lowercase());
    }
    result
}

impl Runtime<'_> {
    fn finish(self) {
        self.state.messages.extend(self.log);
        if self.state.messages.len() > 128 {
            self.state.messages.drain(..self.state.messages.len() - 128);
        }
    }
    fn listeners(&mut self, id: NodeId, name: &str) -> Result<()> {
        let callbacks: Vec<_> = self
            .state
            .handlers
            .iter()
            .filter(|h| h.node == id && h.name == name)
            .map(|h| (h.property, h.callback.clone()))
            .collect();
        if !callbacks.iter().any(|(prop, _)| *prop)
            && let Some(src) = self.document()?.node(id).attr(&format!("on{name}"))
        {
            if src.len() > 16384 {
                return Err("Лимит длины обработчика JS".into());
            }
            let src = src.to_owned();
            self.allocate(src.len())?;
            let f = Function {
                params: vec![],
                body: parser::parse(&src)?,
            };
            if matches!(self.call(&f, vec![])?, Value::Bool(false)) {
                self.prevented = true;
            }
        }
        for (property, callback) in callbacks {
            let result = self.call(&callback, vec![Value::Event])?;
            if property && matches!(result, Value::Bool(false)) {
                self.prevented = true;
            }
        }
        Ok(())
    }
    fn register(&mut self, id: NodeId, name: &str, value: Value, property: bool) -> Result<()> {
        if !matches!(name, "click" | "change" | "submit") {
            return Err(format!("Нет события {name}"));
        }
        if property {
            self.state
                .handlers
                .retain(|h| !h.property || h.node != id || h.name != name);
        }
        if matches!(value, Value::Null) {
            return Ok(());
        }
        let Value::Function(callback) = value else {
            return Err("Ожидалась функция обработчика".into());
        };
        if self.state.handlers.len() >= 128 {
            return Err("Лимит обработчиков".into());
        }
        self.state.handlers.push(Handler {
            node: id,
            name: name.into(),
            callback,
            property,
        });
        Ok(())
    }
    fn document(&self) -> Result<&Document> {
        self.doc.as_deref().ok_or_else(|| "Нет документа".into())
    }
    fn mutation(&mut self, size: usize) -> Result<&mut Document> {
        self.allocate(size + 64)?;
        self.state.remaining = self
            .state
            .remaining
            .checked_sub(size + 64)
            .ok_or("Лимит изменений DOM")?;
        self.changed = true;
        self.doc
            .as_deref_mut()
            .ok_or_else(|| "Нет документа".into())
    }
    fn set_attribute(&mut self, id: NodeId, key: &str, value: Option<&str>) -> Result<()> {
        if key.len() > 256 || key.is_empty() || key.chars().any(char::is_whitespace) {
            return Err("Недопустимый атрибут".into());
        }
        self.mutation(key.len() + value.map_or(0, str::len))?
            .set_attr(id, key, value);
        Ok(())
    }
    pub(super) fn dom_get(&mut self, obj: Value, key: &str) -> Result<Value> {
        let doc = self.document()?;
        let text = match (obj, key) {
            (Value::Document, "body" | "head") => return Ok(node_value(doc.by_tag(key).next())),
            (Value::Document, "documentElement") => {
                return Ok(node_value(doc.by_tag("html").next()));
            }
            (Value::Document, "title") => doc
                .by_tag("title")
                .next()
                .map(|i| doc.text_content(i))
                .unwrap_or_default(),
            (Value::Event, "target") => return Ok(node_value(self.event.map(|e| e.target))),
            (Value::Event, "currentTarget") => return Ok(node_value(self.current)),
            (Value::Event, "type") => self.event.map(|e| e.name).unwrap_or_default().into(),
            (Value::Element(id), "textContent" | "innerText") => doc.text_content(id),
            (Value::Element(id), "tagName") => {
                doc.node(id).tag().unwrap_or("").to_ascii_uppercase()
            }
            (Value::Element(id), "style") => return Ok(Value::Style(id)),
            (Value::Element(id), "classList") => return Ok(Value::ClassList(id)),
            (Value::Element(id), "value") => doc.field_value(id),
            (Value::Element(id), "disabled" | "checked" | "hidden") => {
                return Ok(Value::Bool(doc.node(id).attr(key).is_some()));
            }
            (Value::Element(id), "className" | "id" | "href" | "src" | "title") => doc
                .node(id)
                .attr(if key == "className" { "class" } else { key })
                .unwrap_or("")
                .into(),
            (Value::Style(id), _) => {
                let name = css_key(key);
                doc.node(id)
                    .attr("style")
                    .unwrap_or("")
                    .split(';')
                    .rev()
                    .filter_map(|s| s.split_once(':'))
                    .find(|(k, _)| k.trim() == name)
                    .map(|(_, v)| v.trim().to_owned())
                    .unwrap_or_default()
            }
            _ => return Err(format!("Нет свойства DOM: {key}")),
        };
        self.string(text)
    }
    pub(super) fn dom_set(&mut self, obj: Value, key: &str, value: Value) -> Result<()> {
        if let Value::Element(id) = obj
            && let Some(name) = key.strip_prefix("on")
        {
            return self.register(id, name, value, true);
        }
        let text = value.to_string();
        match (obj, key) {
            (Value::Element(id), "textContent" | "innerText") => {
                if self.document()?.node(id).tag() == Some("style") {
                    self.state.dirty_styles.push(id);
                }
                self.mutation(text.len())?.set_text_content(id, &text);
                Ok(())
            }
            (Value::Element(id), "checked" | "disabled" | "hidden") => {
                self.set_attribute(id, key, value.truth().then_some(""))
            }
            (Value::Element(id), "className" | "id" | "value" | "title" | "href" | "src") => self
                .set_attribute(
                    id,
                    if key == "className" { "class" } else { key },
                    Some(&text),
                ),
            (Value::Style(id), _) => {
                let name = css_key(key);
                let old = self.document()?.node(id).attr("style").unwrap_or("");
                let mut updated = old
                    .split(';')
                    .filter(|v| {
                        !v.is_empty() && v.split_once(':').is_none_or(|(k, _)| k.trim() != name)
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                if !text.is_empty() {
                    updated.push_str(&format!(";{name}:{text}"));
                }
                self.set_attribute(id, "style", Some(&updated))
            }
            _ => Err(format!("Запись свойства {key} недоступна")),
        }
    }
    pub(super) fn dom_call(&mut self, obj: Value, name: &str, args: Vec<Value>) -> Result<Value> {
        let doc = self.document()?;
        match (obj, name) {
            (Value::Document, "getElementById") => {
                return Ok(node_value(doc.get_element_by_id(&arg(&args, 0)?)));
            }
            (Value::Document, "querySelector") => {
                return Ok(node_value(doc.query_selector(&arg(&args, 0)?)));
            }
            (Value::Element(id), "querySelector") => {
                return Ok(node_value(doc.query_from(id, &arg(&args, 0)?)));
            }
            (Value::Element(id), "getAttribute") => {
                let Some(text) = doc.node(id).attr(&arg(&args, 0)?) else {
                    return Ok(Value::Null);
                };
                return self.string(text.into());
            }
            (Value::Element(id), "hasAttribute") => {
                return Ok(Value::Bool(doc.node(id).attr(&arg(&args, 0)?).is_some()));
            }
            (Value::Element(id), "setAttribute") => {
                self.set_attribute(id, &arg(&args, 0)?, Some(&arg(&args, 1)?))?
            }
            (Value::Element(id), "removeAttribute") => {
                self.set_attribute(id, &arg(&args, 0)?, None)?
            }
            (Value::ClassList(id), "add" | "remove" | "toggle" | "contains") => {
                let value = arg(&args, 0)?;
                let mut classes: Vec<_> = doc
                    .node(id)
                    .attr("class")
                    .unwrap_or("")
                    .split_ascii_whitespace()
                    .collect();
                let has = classes.contains(&value.as_str());
                if name == "contains" {
                    return Ok(Value::Bool(has));
                }
                let add = name == "add" || (name == "toggle" && !has);
                if add && !has {
                    classes.push(&value);
                } else if !add {
                    classes.retain(|s| *s != value);
                }
                self.set_attribute(id, "class", Some(&classes.join(" ")))?;
                if name == "toggle" {
                    return Ok(Value::Bool(add));
                }
            }
            (obj @ (Value::Document | Value::Element(_)), "addEventListener") => {
                let id = if let Value::Element(i) = obj {
                    i
                } else {
                    doc.root()
                };
                self.register(
                    id,
                    &arg(&args, 0)?,
                    args.get(1).cloned().ok_or("Нет обработчика")?,
                    false,
                )?;
            }
            (Value::Event, "preventDefault") => self.prevented = true,
            _ => return Err(format!("Нет метода DOM: {name}")),
        }
        Ok(Value::Undefined)
    }
}
