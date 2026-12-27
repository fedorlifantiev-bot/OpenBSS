//! Pointer and keyboard actions, DOM event targets and default actions.
use crate::{
    Document, NodeId,
    layout::{LayoutBox, Rect},
    paint::Page,
};
use url::Url;

/// One host input to [`Page::interact`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Activate the hit node and dispatch a bubbling click.
    Click(NodeId),
    /// Move focus through visible controls and links in tree order.
    Tab {
        /// Select the previous item, as for Shift+Tab.
        backwards: bool,
    },
    /// Activate, submit, or insert a newline in a textarea.
    Enter,
    /// Delete the last character in the focused editable control.
    Backspace,
    /// Append a printable character, or activate a non-text control with space.
    Character(char),
    /// Select the next enabled option.
    Next,
    /// Select the previous enabled option.
    Previous,
    /// Remove focus, committing outstanding edits.
    Blur,
}

/// An event emitted during input processing, before any default action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// `click`, `change`, or `submit`.
    pub name: &'static str,
    /// The original target, before bubbling.
    pub target: NodeId,
}

/// Effects returned to the host after synchronous event handling.
#[derive(Default, Debug)]
pub struct Update {
    /// Dispatched events, including those whose default action was cancelled.
    pub events: Vec<Event>,
    /// Requested navigation; the host decides whether to follow it.
    pub navigate: Option<Url>,
    /// Recompute layout and repaint when true.
    pub changed: bool,
    /// Script or default action failure, if any.
    pub error: Option<String>,
}

fn inside(r: Rect, x: f64, y: f64) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.bottom()
}

impl Document {
    fn focusable(&self, id: NodeId) -> bool {
        let n = self.node(id);
        if n.attr("disabled").is_some() || n.attr("hidden").is_some() {
            return false;
        }
        match n.tag() {
            Some("a") => n.attr("href").is_some(),
            Some("input") => n.attr("type") != Some("hidden"),
            Some("button" | "select" | "textarea") => true,
            _ => n.attr("tabindex").is_some(),
        }
    }
    fn form(&self, id: NodeId) -> Option<NodeId> {
        self.ancestors(id)
            .find(|&i| self.node(i).tag() == Some("form"))
    }

    pub(crate) fn field_value(&self, id: NodeId) -> String {
        let n = self.node(id);
        match n.tag() {
            Some("select") => self
                .selected(id)
                .map(|o| {
                    self.node(o)
                        .attr("value")
                        .map(str::to_owned)
                        .unwrap_or_else(|| self.text_content(o))
                })
                .unwrap_or_default(),
            Some("textarea") => self.control_text(id).unwrap_or_default(),
            Some("input") if matches!(n.attr("type"), Some("radio" | "checkbox")) => {
                n.attr("value").unwrap_or("on").into()
            }
            _ => n.attr("value").unwrap_or("").into(),
        }
    }
    fn fields(&self, form: NodeId, submitter: NodeId) -> Vec<(String, String)> {
        self.walk(form)
            .filter_map(|(id, _)| {
                let n = self.node(id);
                let key = n.attr("name")?;
                if key.is_empty() || n.attr("disabled").is_some() {
                    return None;
                }
                match n.tag()? {
                    "button" if id != submitter => return None,
                    "input" => match n.attr("type").unwrap_or("text") {
                        "checkbox" | "radio" if n.attr("checked").is_none() => return None,
                        "submit" if id != submitter => return None,
                        "button" | "reset" | "file" => return None,
                        _ => (),
                    },
                    "select" | "button" | "textarea" => (),
                    _ => return None,
                }
                Some((key.into(), self.field_value(id)))
            })
            .collect()
    }
}

impl Page {
    /// Topmost visible fragment at viewport `(x, y)` with the given vertical scroll offset.
    pub fn hit_test(&self, tree: &LayoutBox, x: f64, y: f64, scroll: f64) -> Option<NodeId> {
        tree.fragments(scroll)
            .filter(|(b, dy, clip)| {
                self.styles[&b.node]["visibility"] == "visible"
                    && inside(b.border_box(), x, y - dy)
                    && clip.is_none_or(|c| inside(c, x, y))
            })
            .map(|(b, ..)| b.node)
            .last()
    }
    /// Nearest focusable element starting at `id` and walking towards the root.
    pub fn action_target(&self, id: NodeId) -> Option<NodeId> {
        self.doc.ancestors(id).find(|&i| self.doc.focusable(i))
    }
    /// Current keyboard focus, if any.
    pub fn focused(&self) -> Option<NodeId> {
        self.focus
    }
    fn change_focus(&mut self, next: Option<NodeId>, out: &mut Update) {
        if self.focus != next {
            if let Some(old) = self.focus
                && self.edited
            {
                self.emit("change", old, out);
            }
            self.edited = false;
            self.focus = next;
            out.changed = true;
        }
    }
    fn emit(&mut self, name: &'static str, target: NodeId, out: &mut Update) -> bool {
        let event = Event { name, target };
        out.events.push(event);
        let result = self.scripts.dispatch(&mut self.doc, event);
        out.changed |= result.changed;
        if let Some(error) = result.error {
            out.error = Some(error);
        }
        !result.prevented
    }
    fn submit(&mut self, submitter: NodeId, out: &mut Update) {
        let Some(form) = self.doc.form(submitter) else {
            return;
        };
        if !self.emit("submit", form, out) {
            return;
        }
        let node = self.doc.node(form);
        if !node
            .attr("method")
            .unwrap_or("get")
            .eq_ignore_ascii_case("get")
        {
            out.error = Some("Поддерживается только отправка форм методом GET".into());
            return;
        }
        let mut url = match node.attr("action") {
            None | Some("") => self.url.clone(),
            Some(action) => match self.base.join(action) {
                Ok(u) => u,
                Err(e) => {
                    out.error = Some(e.to_string());
                    return;
                }
            },
        };
        url.query_pairs_mut()
            .clear()
            .extend_pairs(self.doc.fields(form, submitter));
        out.navigate = Some(url);
    }
    fn select_step(&mut self, id: NodeId, back: bool, out: &mut Update) {
        let options: Vec<_> = self
            .doc
            .walk(id)
            .map(|(i, _)| i)
            .filter(|&i| {
                self.doc.node(i).tag() == Some("option")
                    && self.doc.node(i).attr("disabled").is_none()
            })
            .collect();
        if options.is_empty() {
            return;
        }
        let old = self.doc.selected(id);
        let pos = options.iter().position(|i| Some(*i) == old).unwrap_or(0);
        let next = options[(pos + if back { options.len() - 1 } else { 1 }) % options.len()];
        if Some(next) != old {
            if let Some(old) = old {
                self.doc.set_attr(old, "selected", None);
            }
            self.doc.set_attr(next, "selected", Some(""));
            self.emit("change", id, out);
            out.changed = true;
        }
    }
    fn activate(&mut self, target: NodeId, out: &mut Update) {
        let id = self.action_target(target);
        self.change_focus(id, out);
        if !self.emit("click", target, out) {
            return;
        }
        let Some(id) = id else { return };
        let node = self.doc.node(id);
        let kind = node.attr("type").unwrap_or("");
        match node.tag() {
            Some("a") => match self.base.join(node.attr("href").unwrap_or("")) {
                Ok(url) => out.navigate = Some(url),
                Err(e) => out.error = Some(e.to_string()),
            },
            Some("input") if matches!(kind, "checkbox" | "radio") => {
                let checked = node.attr("checked").is_some();
                let radio = kind == "radio";
                if radio && checked {
                    return;
                }
                if radio && let Some(name) = node.attr("name") {
                    let others: Vec<_> = self
                        .doc
                        .by_tag("input")
                        .filter(|&i| {
                            self.doc.node(i).attr("type") == Some("radio")
                                && self.doc.node(i).attr("name") == Some(name)
                                && self.doc.form(i) == self.doc.form(id)
                        })
                        .collect();
                    for other in others {
                        self.doc.set_attr(other, "checked", None);
                    }
                }
                self.doc.set_attr(id, "checked", (!checked).then_some(""));
                self.emit("change", id, out);
                out.changed = true;
            }
            Some("select") => self.select_step(id, false, out),
            Some("button") if matches!(kind, "" | "submit") => self.submit(id, out),
            Some("input") if kind == "submit" => self.submit(id, out),
            _ => (),
        }
    }
    /// Apply an action and return browser-side effects. Reflow when `changed` is true.
    pub fn interact(&mut self, action: Action) -> Update {
        let mut out = Update::default();
        match action {
            Action::Click(id) => self.activate(id, &mut out),
            Action::Blur => self.change_focus(None, &mut out),
            Action::Tab { backwards } => {
                let mut order: Vec<_> = self
                    .doc
                    .walk(self.doc.root())
                    .map(|(id, _)| id)
                    .filter(|&id| {
                        self.doc.focusable(id)
                            && self.doc.node(id).attr("tabindex") != Some("-1")
                            && self.doc.ancestors(id).all(|i| {
                                self.styles.get(&i).is_none_or(|s| {
                                    s["display"] != "none" && s["visibility"] == "visible"
                                })
                            })
                    })
                    .collect();
                if backwards {
                    order.reverse();
                }
                let next = order
                    .iter()
                    .position(|i| Some(*i) == self.focus)
                    .and_then(|pos| order.get(pos + 1))
                    .or(order.first())
                    .copied();
                self.change_focus(next, &mut out);
            }
            _ => {
                if let Some(id) = self.focus {
                    let n = self.doc.node(id);
                    let textarea = n.tag() == Some("textarea");
                    let text = textarea
                        || (n.tag() == Some("input")
                            && !matches!(
                                n.attr("type"),
                                Some("button" | "submit" | "reset" | "checkbox" | "radio" | "file")
                            ));
                    match action {
                        Action::Next | Action::Previous if n.tag() == Some("select") => {
                            self.select_step(id, action == Action::Previous, &mut out)
                        }
                        Action::Enter if !text => self.activate(id, &mut out),
                        Action::Character(' ') if !text => self.activate(id, &mut out),
                        Action::Enter if !textarea => {
                            if self.edited {
                                self.edited = false;
                                self.emit("change", id, &mut out);
                            }
                            self.submit(id, &mut out);
                        }
                        Action::Character(_) | Action::Backspace | Action::Enter
                            if text && n.attr("readonly").is_none() =>
                        {
                            let mut value = self.doc.field_value(id);
                            let max = n
                                .attr("maxlength")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(4096)
                                .min(16384);
                            if action == Action::Backspace {
                                value.pop();
                            } else if value.chars().count() < max {
                                match action {
                                    Action::Character(c) if !c.is_control() => value.push(c),
                                    Action::Enter => value.push('\n'),
                                    _ => return out,
                                }
                            }
                            self.doc.set_attr(id, "value", Some(&value));
                            self.edited = true;
                            out.changed = true;
                        }
                        _ => (),
                    }
                }
            }
        }
        out
    }
}

impl LayoutBox {
    /// Border box of the first painted fragment for `id` at zero scroll.
    pub fn element_rect(&self, id: NodeId) -> Option<Rect> {
        self.fragments(0.)
            .find_map(|(b, ..)| (b.node == id).then(|| b.border_box()))
    }
}
