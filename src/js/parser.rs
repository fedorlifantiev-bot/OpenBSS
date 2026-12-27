//! Tokenizer and precedence parser for the supported JavaScript subset.
use super::{Result, Value};
use std::rc::Rc;

#[derive(Debug, PartialEq)]
enum Token {
    Id(String),
    String(String),
    Number(f64),
    Op(String),
    End,
}

fn tokenize(s: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if tokens.len() >= 16384 {
            return Err("Лимит токенов JS".into());
        }
        let token = match c {
            c if c.is_whitespace() => continue,
            '/' if chars.next_if_eq(&'/').is_some() => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            '/' if chars.next_if_eq(&'*').is_some() => {
                loop {
                    let c = chars.next().ok_or("Незакрытый комментарий")?;
                    if c == '*' && chars.next_if_eq(&'/').is_some() {
                        break;
                    }
                }
                continue;
            }
            '\'' | '"' => {
                let mut text = String::new();
                loop {
                    let ch = chars.next().ok_or("Незакрытая строка JS")?;
                    if ch == c {
                        break;
                    }
                    text.push(if ch == '\\' {
                        match chars.next().ok_or("Ожидался символ")? {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            c => c,
                        }
                    } else {
                        ch
                    });
                }
                Token::String(text)
            }
            c if c.is_ascii_digit()
                || (c == '.' && chars.peek().is_some_and(char::is_ascii_digit)) =>
            {
                let mut number = c.to_string();
                while let Some(ch) = chars.next_if(|ch| ch.is_ascii_digit() || *ch == '.') {
                    number.push(ch);
                }
                Token::Number(number.parse().map_err(|_| "Некорректное число JS")?)
            }
            c if c.is_alphabetic() || matches!(c, '_' | '$') => {
                let mut name = c.to_string();
                while let Some(ch) =
                    chars.next_if(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '$'))
                {
                    name.push(ch);
                }
                Token::Id(name)
            }
            _ => {
                let mut op = c.to_string();
                if let Some(&next) = chars.peek()
                    && matches!(
                        (c, next),
                        ('!' | '=' | '>' | '<' | '+' | '-' | '*' | '/', '=')
                            | ('=', '>')
                            | ('+', '+')
                            | ('-', '-')
                            | ('&', '&')
                            | ('|', '|')
                    )
                {
                    op.push(next);
                    chars.next();
                    if matches!(op.as_str(), "==" | "!=") && chars.next_if_eq(&'=').is_some() {
                        op.push('=');
                    }
                }
                Token::Op(op)
            }
        };
        tokens.push(token);
    }
    tokens.push(Token::End);
    Ok(tokens)
}

#[derive(Debug)]
pub(super) struct Function {
    pub params: Vec<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug)]
pub(super) enum Expr {
    Literal(Value),
    Name(String),
    Function(Rc<Function>),
    Unary(String, Box<Expr>),
    Binary(Box<Expr>, String, Box<Expr>),
    Assign(Box<Expr>, String, Box<Expr>),
    Member(Box<Expr>, String),
    Call(Box<Expr>, Vec<Expr>),
}

#[derive(Debug)]
pub(super) enum Stmt {
    Declare(String, Expr, bool),
    Expression(Expr),
    Block(Vec<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    Loop(Option<Box<Stmt>>, Expr, Option<Expr>, Box<Stmt>),
    Return(Expr),
    Break,
    Continue,
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}
pub(super) fn parse(source: &str) -> Result<Vec<Stmt>> {
    let mut p = Parser {
        tokens: tokenize(source)?,
        pos: 0,
        depth: 0,
    };
    let mut body = vec![];
    while !matches!(p.current(), Token::End) {
        body.push(p.statement()?);
    }
    Ok(body)
}

impl Parser {
    fn current(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn is(&self, text: &str) -> bool {
        matches!(self.current(),Token::Op(s)|Token::Id(s) if s==text)
    }
    fn eat(&mut self, text: &str) -> bool {
        if self.is(text) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Result<()> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(format!("JS: ожидалось {text}, токен {}", self.pos))
        }
    }
    fn name(&mut self) -> Result<String> {
        let Token::Id(name) = self.current() else {
            return Err("Ожидалось имя JS".into());
        };
        let name = name.clone();
        self.pos += 1;
        Ok(name)
    }
    fn enter(&mut self) -> Result<()> {
        self.depth += 1;
        if self.depth > 48 {
            return Err("Лимит вложенности JS".into());
        }
        Ok(())
    }
    fn block(&mut self) -> Result<Vec<Stmt>> {
        self.expect("{")?;
        let mut stmts = vec![];
        while !self.eat("}") {
            stmts.push(self.statement()?);
        }
        Ok(stmts)
    }
    fn params(&mut self) -> Result<Vec<String>> {
        self.expect("(")?;
        let mut params = vec![];
        if !self.eat(")") {
            loop {
                params.push(self.name()?);
                if self.eat(")") {
                    break;
                }
                self.expect(",")?;
            }
        }
        Ok(params)
    }
    fn function(&mut self) -> Result<Expr> {
        Ok(Expr::Function(Rc::new(Function {
            params: self.params()?,
            body: self.block()?,
        })))
    }
    fn statement(&mut self) -> Result<Stmt> {
        self.enter()?;
        let result = if self.eat(";") {
            Stmt::Block(vec![])
        } else if self.is("{") {
            Stmt::Block(self.block()?)
        } else if self.eat("function") {
            Stmt::Declare(self.name()?, self.function()?, false)
        } else if self.eat("if") {
            self.expect("(")?;
            let condition = self.expression(1)?;
            self.expect(")")?;
            let yes = Box::new(self.statement()?);
            let no = if self.eat("else") {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            Stmt::If(condition, yes, no)
        } else if self.is("for") || self.is("while") {
            let is_for = self.eat("for");
            if !is_for {
                self.expect("while")?;
            }
            self.expect("(")?;
            let initial = if is_for {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            let condition = if is_for && self.is(";") {
                Expr::Literal(Value::Bool(true))
            } else {
                self.expression(1)?
            };
            if is_for {
                self.expect(";")?;
            }
            let step = if is_for && !self.is(")") {
                Some(self.expression(1)?)
            } else {
                None
            };
            self.expect(")")?;
            Stmt::Loop(initial, condition, step, Box::new(self.statement()?))
        } else {
            let simple = if self.is("var") || self.is("let") || self.is("const") {
                let constant = self.is("const");
                self.pos += 1;
                let key = self.name()?;
                let value = if self.eat("=") {
                    self.expression(1)?
                } else if constant {
                    return Err("const требует значения".into());
                } else {
                    Expr::Literal(Value::Undefined)
                };
                Stmt::Declare(key, value, constant)
            } else if self.eat("return") {
                Stmt::Return(if self.is(";") || self.is("}") {
                    Expr::Literal(Value::Undefined)
                } else {
                    self.expression(1)?
                })
            } else if self.eat("break") {
                Stmt::Break
            } else if self.eat("continue") {
                Stmt::Continue
            } else {
                Stmt::Expression(self.expression(1)?)
            };
            self.eat(";");
            simple
        };
        self.depth -= 1;
        Ok(result)
    }
    fn atom(&mut self) -> Result<Expr> {
        if self.eat("function") {
            if !self.is("(") {
                self.name()?;
            }
            return self.function();
        }
        if self.is("(") {
            let start = self.pos;
            if let Ok(params) = self.params()
                && self.eat("=>")
            {
                return self.arrow(params);
            }
            self.pos = start + 1;
            let expr = self.expression(1)?;
            self.expect(")")?;
            return Ok(expr);
        }
        let expr = match self.current() {
            Token::String(s) => Expr::Literal(Value::String(s.as_str().into())),
            Token::Number(n) => Expr::Literal(Value::Number(*n)),
            Token::Id(_) => {
                let name = self.name()?;
                if self.eat("=>") {
                    return self.arrow(vec![name]);
                }
                return Ok(match name.as_str() {
                    "true" | "false" => Expr::Literal(Value::Bool(name == "true")),
                    "null" => Expr::Literal(Value::Null),
                    "undefined" => Expr::Literal(Value::Undefined),
                    _ => Expr::Name(name),
                });
            }
            Token::Op(op) if matches!(op.as_str(), "!" | "-" | "+" | "++" | "--") => {
                let op = op.clone();
                self.pos += 1;
                let operand = Box::new(self.expression(8)?);
                return Ok(if op.len() == 2 {
                    Expr::Assign(operand, op, Box::new(Expr::Literal(Value::Number(1.))))
                } else {
                    Expr::Unary(op, operand)
                });
            }
            _ => return Err(format!("Ожидалось выражение JS, токен {}", self.pos)),
        };
        self.pos += 1;
        Ok(expr)
    }
    fn arrow(&mut self, params: Vec<String>) -> Result<Expr> {
        let body = if self.is("{") {
            self.block()?
        } else {
            vec![Stmt::Return(self.expression(1)?)]
        };
        Ok(Expr::Function(Rc::new(Function { params, body })))
    }
    fn expression(&mut self, min: u8) -> Result<Expr> {
        self.enter()?;
        let mut expr = self.atom()?;
        let mut chain = 0;
        while let Token::Op(op) = self.current() {
            chain += 1;
            if chain > 48 {
                return Err("Лимит длины выражения JS".into());
            }
            let op = op.clone();
            if self.eat(".") {
                expr = Expr::Member(Box::new(expr), self.name()?);
                continue;
            }
            if self.eat("(") {
                let mut args = vec![];
                if !self.eat(")") {
                    loop {
                        args.push(self.expression(1)?);
                        if self.eat(")") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                expr = Expr::Call(Box::new(expr), args);
                continue;
            }
            if self.eat("++") || self.eat("--") {
                expr = Expr::Assign(
                    Box::new(expr),
                    format!("post{op}"),
                    Box::new(Expr::Literal(Value::Number(1.))),
                );
                continue;
            }
            let prec = match op.as_str() {
                "=" | "+=" | "-=" | "*=" | "/=" => 1,
                "||" => 2,
                "&&" => 3,
                "==" | "===" | "!=" | "!==" => 4,
                "<" | ">" | "<=" | ">=" => 5,
                "+" | "-" => 6,
                "*" | "/" | "%" => 7,
                _ => break,
            };
            if prec < min {
                break;
            }
            self.pos += 1;
            let right = Box::new(self.expression(if prec == 1 { prec } else { prec + 1 })?);
            expr = if prec == 1 {
                Expr::Assign(Box::new(expr), op, right)
            } else {
                Expr::Binary(Box::new(expr), op, right)
            };
        }
        self.depth -= 1;
        Ok(expr)
    }
}
