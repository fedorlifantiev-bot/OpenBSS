//! A small, bounded interpreter. Programs have no system or network primitives.
mod bindings;
mod parser;
use crate::{Document, NodeId};
pub(crate) use bindings::Scripts;
use parser::{Expr, Function, Stmt};
use std::{
    collections::HashMap,
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone)]
enum Value {
    Undefined,
    Null,
    Number(f64),
    String(Rc<str>),
    Bool(bool),
    Function(Rc<Function>),
    Console,
    Document,
    Element(NodeId),
    Style(NodeId),
    ClassList(NodeId),
    Event,
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(s) => write!(f, "{s}"),
            Self::Number(n) => write!(f, "{n}"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Function(_) => f.write_str("[function]"),
            Self::Undefined => f.write_str("undefined"),
            Self::Null => f.write_str("null"),
            Self::Console => f.write_str("[console]"),
            Self::Element(_) => f.write_str("[element]"),
            Self::Document => f.write_str("[document]"),
            Self::Style(_) | Self::ClassList(_) | Self::Event => f.write_str("[object]"),
        }
    }
}
impl Value {
    fn truth(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(v) => *v,
            Self::Number(n) => *n != 0. && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            _ => true,
        }
    }
    fn number(&self) -> f64 {
        match self {
            Self::Bool(b) => u8::from(*b) as f64,
            Self::Null => 0.,
            Self::Number(n) => *n,
            Self::String(s) if s.trim().is_empty() => 0.,
            Self::String(s) => s.trim().parse().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }
    fn equal(&self, other: &Value, strict: bool) -> bool {
        match (self, other) {
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Null, Self::Null)
            | (Self::Undefined, Self::Undefined)
            | (Self::Console, Self::Console) => true,
            (Self::Null, Self::Undefined) | (Self::Undefined, Self::Null) => !strict,
            (Self::Function(a), Self::Function(b)) => Rc::ptr_eq(a, b),
            (Self::Element(a), Self::Element(b)) => a == b,
            (Self::Document, Self::Document) | (Self::Event, Self::Event) => true,
            (Self::Null | Self::Undefined, _) | (_, Self::Null | Self::Undefined) => false,
            _ => !strict && self.number() == other.number(),
        }
    }
}

/// Limits are applied to one execution. Size limits include source and generated strings.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Operation budget, capped at 1,000,000.
    pub steps: usize,
    /// Wall-clock budget checked between operations, capped at one second.
    pub timeout: Duration,
    /// Interpreter allocation budget, capped at 8 MiB; not a process RSS limit.
    pub bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            steps: 100_000,
            timeout: Duration::from_millis(100),
            bytes: 2 * 1024 * 1024,
        }
    }
}

/// Result of a successful standalone script evaluation.
#[derive(Debug)]
pub struct Output {
    /// String representation of the last result, including `undefined`.
    pub value: String,
    /// Messages from `console.log` in evaluation order.
    pub log: Vec<String>,
}

/// Run a standalone program in a fresh scope without a document.
/// Syntax errors, runtime errors and exhausted budgets return a diagnostic.
pub fn evaluate(source: &str, limits: Limits) -> Result<Output> {
    let mut state = Scripts::default();
    let mut runtime = Runtime::new(limits, &mut state, None);
    let value = runtime.run(source)?;
    Ok(Output {
        value: value.to_string(),
        log: runtime.log,
    })
}

enum Flow {
    Normal(Value),
    Return(Value),
    Break,
    Continue,
}
type Scope = HashMap<String, (Value, bool)>;

struct Runtime<'a> {
    state: &'a mut Scripts,
    doc: Option<&'a mut Document>,
    event: Option<crate::events::Event>,
    current: Option<NodeId>,
    prevented: bool,
    changed: bool,
    log: Vec<String>,
    steps: usize,
    bytes: usize,
    deadline: Instant,
    depth: usize,
}

impl<'a> Runtime<'a> {
    fn new(limits: Limits, state: &'a mut Scripts, doc: Option<&'a mut Document>) -> Self {
        Self {
            state,
            doc,
            event: None,
            current: None,
            prevented: false,
            changed: false,
            log: vec![],
            steps: limits.steps.min(1_000_000),
            bytes: limits.bytes.min(8 * 1024 * 1024),
            deadline: Instant::now() + limits.timeout.min(Duration::from_secs(1)),
            depth: 0,
        }
    }
    fn run(&mut self, source: &str) -> Result<Value> {
        if source.len() > 65536 {
            return Err("Лимит исходного кода JS".into());
        }
        self.allocate(source.len())?;
        let statements = parser::parse(source)?;
        let flow = self.block(&statements)?;
        self.tick()?;
        match flow {
            Flow::Normal(v) => Ok(v),
            _ => Err("Недопустимый переход вне функции или цикла".into()),
        }
    }
    fn tick(&mut self) -> Result<()> {
        self.steps = self.steps.checked_sub(1).ok_or("Лимит операций JS")?;
        if Instant::now() >= self.deadline {
            return Err("Лимит времени JS".into());
        }
        Ok(())
    }
    fn allocate(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(bytes).ok_or("Лимит памяти JS")?;
        Ok(())
    }
    fn string(&mut self, text: String) -> Result<Value> {
        if text.len() > 65536 {
            return Err("Лимит длины строки JS".into());
        }
        self.allocate(text.len())?;
        Ok(Value::String(text.into()))
    }
    fn declare(&mut self, name: &str, value: Value, constant: bool) -> Result<()> {
        self.allocate(name.len() + 48)?;
        let scope = self
            .state
            .scopes
            .last_mut()
            .ok_or("Нет области видимости")?;
        if scope.get(name).is_some_and(|(_, fixed)| *fixed) {
            return Err(format!("Повторная запись const {name}"));
        }
        scope.insert(name.into(), (value, constant));
        Ok(())
    }
    fn lookup(&self, name: &str) -> Result<Value> {
        if let Some((value, _)) = self.state.scopes.iter().rev().find_map(|s| s.get(name)) {
            return Ok(value.clone());
        }
        match name {
            "console" => Ok(Value::Console),
            "document" if self.doc.is_some() => Ok(Value::Document),
            "event" if self.event.is_some() => Ok(Value::Event),
            "this" if self.current.is_some() => {
                Ok(self.current.map_or(Value::Null, Value::Element))
            }
            _ => Err(format!("Неизвестное имя JS: {name}")),
        }
    }
    fn block(&mut self, body: &[Stmt]) -> Result<Flow> {
        let mut last = Value::Undefined;
        for stmt in body {
            match self.statement(stmt)? {
                Flow::Normal(v) => last = v,
                other => return Ok(other),
            }
        }
        Ok(Flow::Normal(last))
    }
    fn statement(&mut self, stmt: &Stmt) -> Result<Flow> {
        self.tick()?;
        if self.depth >= 64 {
            return Err("Лимит вложенности JS".into());
        }
        self.depth += 1;
        let flow = self.execute(stmt);
        self.depth -= 1;
        flow
    }
    fn execute(&mut self, stmt: &Stmt) -> Result<Flow> {
        match stmt {
            Stmt::Block(stmts) => return self.block(stmts),
            Stmt::Declare(name, expr, constant) => {
                let v = self.expr(expr)?;
                self.declare(name, v, *constant)?;
            }
            Stmt::Return(expr) => return Ok(Flow::Return(self.expr(expr)?)),
            Stmt::Expression(expr) => return Ok(Flow::Normal(self.expr(expr)?)),
            Stmt::If(cond, yes, no) => {
                if self.expr(cond)?.truth() {
                    return self.statement(yes);
                }
                if let Some(no) = no {
                    return self.statement(no);
                }
            }
            Stmt::Loop(init, cond, step, body) => {
                if let Some(stmt) = init {
                    self.statement(stmt)?;
                }
                while self.expr(cond)?.truth() {
                    match self.statement(body)? {
                        r @ Flow::Return(_) => return Ok(r),
                        Flow::Break => break,
                        _ => (),
                    }
                    if let Some(step) = step {
                        self.expr(step)?;
                    }
                }
            }
            Stmt::Break => return Ok(Flow::Break),
            Stmt::Continue => return Ok(Flow::Continue),
        }
        Ok(Flow::Normal(Value::Undefined))
    }
    fn call(&mut self, f: &Function, args: Vec<Value>) -> Result<Value> {
        if self.state.scopes.len() >= 24 {
            return Err("Лимит вызовов JS".into());
        }
        self.state.scopes.push(Scope::new());
        let result = (|| {
            let mut args = args.into_iter();
            for param in &f.params {
                self.declare(param, args.next().unwrap_or(Value::Undefined), false)?;
            }
            match self.block(&f.body)? {
                Flow::Return(v) => Ok(v),
                Flow::Normal(_) => Ok(Value::Undefined),
                _ => Err("break/continue вне цикла".into()),
            }
        })();
        self.state.scopes.pop();
        result
    }
    fn binary(&mut self, left: Value, op: &str, right: Value) -> Result<Value> {
        use Value::*;
        let (a, b) = (left.number(), right.number());
        Ok(match op {
            "+" if matches!(left, String(_)) || matches!(right, String(_)) => {
                return self.string(format!("{left}{right}"));
            }
            "+" => Number(a + b),
            "-" => Number(a - b),
            "*" => Number(a * b),
            "/" => Number(a / b),
            "%" => Number(a % b),
            "<" | ">" | "<=" | ">=" => {
                let order = if let (String(x), String(y)) = (&left, &right) {
                    x.partial_cmp(y)
                } else {
                    a.partial_cmp(&b)
                };
                Bool(order.is_some_and(|v| match op {
                    "<" => v.is_lt(),
                    ">" => v.is_gt(),
                    "<=" => v.is_le(),
                    _ => v.is_ge(),
                }))
            }
            "==" | "===" | "!=" | "!==" => {
                Bool(left.equal(&right, op.len() == 3) != op.starts_with('!'))
            }
            "||" | "&&" => right,
            _ => return Err("Неизвестный оператор".into()),
        })
    }
    fn expr(&mut self, e: &Expr) -> Result<Value> {
        self.tick()?;
        if self.depth >= 64 {
            return Err("Лимит глубины выражений JS".into());
        }
        self.depth += 1;
        let value = self.eval(e);
        self.depth -= 1;
        value
    }
    fn eval(&mut self, e: &Expr) -> Result<Value> {
        match e {
            Expr::Literal(v) => Ok(v.clone()),
            Expr::Name(name) => self.lookup(name),
            Expr::Function(f) => Ok(Value::Function(f.clone())),
            Expr::Unary(op, a) => {
                let v = self.expr(a)?;
                Ok(match op.as_str() {
                    "!" => Value::Bool(!v.truth()),
                    "-" => Value::Number(-v.number()),
                    _ => Value::Number(v.number()),
                })
            }
            Expr::Binary(a, op, b) => {
                let a = self.expr(a)?;
                if (op == "&&" && !a.truth()) || (op == "||" && a.truth()) {
                    return Ok(a);
                }
                let b = self.expr(b)?;
                self.binary(a, op, b)
            }
            Expr::Assign(target, op, rhs) => {
                let old = if op == "=" {
                    Value::Undefined
                } else {
                    self.expr(target)?
                };
                let rhs = self.expr(rhs)?;
                let next = if op == "=" {
                    rhs
                } else {
                    let operator = op.trim_start_matches("post");
                    let lhs = if matches!(operator, "++" | "--") {
                        Value::Number(old.number())
                    } else {
                        old.clone()
                    };
                    self.binary(lhs, &operator[..1], rhs)?
                };
                self.assign(target, next.clone())?;
                Ok(if op.starts_with("post") { old } else { next })
            }
            Expr::Member(object, name) => {
                let receiver = self.expr(object)?;
                self.get(receiver, name)
            }
            Expr::Call(callee, args) => {
                let (target, member) = match callee.as_ref() {
                    Expr::Member(obj, name) => (self.expr(obj)?, Some(name.as_str())),
                    _ => (self.expr(callee)?, None),
                };
                let args = args
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<Result<Vec<_>>>()?;
                match (target, member) {
                    (Value::Function(f), None) => self.call(&f, args),
                    (receiver, Some(name)) => self.method(receiver, name, args),
                    _ => Err("Значение не является функцией".into()),
                }
            }
        }
    }
    fn assign(&mut self, target: &Expr, next: Value) -> Result<()> {
        match target {
            Expr::Name(name) => {
                let (value, fixed) = self
                    .state
                    .scopes
                    .iter_mut()
                    .rev()
                    .find_map(|s| s.get_mut(name))
                    .ok_or("Необъявленная переменная")?;
                if *fixed {
                    return Err(format!("Нельзя изменить const {name}"));
                }
                *value = next;
                Ok(())
            }
            Expr::Member(obj, name) => {
                let receiver = self.expr(obj)?;
                self.dom_set(receiver, name, next)
            }
            _ => Err("Недопустимая цель присваивания".into()),
        }
    }
    fn get(&mut self, receiver: Value, name: &str) -> Result<Value> {
        match (receiver, name) {
            (Value::String(s), "length") => Ok(Value::Number(s.encode_utf16().count() as f64)),
            (obj, _) => self.dom_get(obj, name),
        }
    }
    fn method(&mut self, receiver: Value, name: &str, args: Vec<Value>) -> Result<Value> {
        match (receiver, name) {
            (Value::Console, "log") => {
                if self.log.len() >= 128 {
                    return Err("Лимит сообщений JS".into());
                }
                let mut line = String::new();
                for v in args {
                    let value = v.to_string();
                    self.allocate(value.len() + 1)?;
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(&value);
                }
                self.log.push(line);
                Ok(Value::Undefined)
            }
            (obj, _) => self.dom_call(obj, name, args),
        }
    }
}
