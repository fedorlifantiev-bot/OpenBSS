use super::syntax::{
    Token::{self, *},
    trim,
};
use crate::{Document, NodeId};
use std::collections::HashSet;

#[derive(Clone, Debug)]
enum Test {
    Tag(String),
    Id(String),
    Class(String),
    Attribute(String, Option<String>),
    Pseudo(String),
}

#[derive(Clone, Debug)]
pub(super) struct Selector {
    parts: Vec<(char, Vec<Test>)>,
    pub specificity: [usize; 3],
}

fn siblings(doc: &Document, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    doc.node(id)
        .parent
        .into_iter()
        .flat_map(|p| doc.node(p).children.iter().copied())
        .filter(|&n| doc.node(n).tag().is_some())
}

impl Test {
    fn matches(&self, doc: &Document, id: NodeId) -> bool {
        let n = doc.node(id);
        match self {
            Self::Tag(t) => n.tag() == Some(t),
            Self::Id(s) => n.attr("id") == Some(s),
            Self::Class(s) => n
                .attr("class")
                .is_some_and(|v| v.split_ascii_whitespace().any(|c| c == s)),
            Self::Attribute(k, v) => n.attr(k).is_some_and(|a| v.as_ref().is_none_or(|b| a == b)),
            Self::Pseudo(s) => match s.as_str() {
                "root" => n.parent == Some(doc.root()),
                "first-child" => siblings(doc, id).next() == Some(id),
                "last-child" => siblings(doc, id).last() == Some(id),
                _ => false,
            },
        }
    }
}

impl Selector {
    pub fn parse(input: &[Token]) -> Option<Self> {
        let mut t = trim(input);
        let mut parts = vec![];
        let mut relation = ' ';
        let mut specificity = [0; 3];
        loop {
            let mut tests = vec![];
            let start = t.len();
            match t.first() {
                Some(Word(tag)) => {
                    tests.push(Test::Tag(tag.to_ascii_lowercase()));
                    specificity[2] += 1;
                    t = &t[1..];
                }
                Some(Symbol('*')) => t = &t[1..],
                _ => (),
            }
            loop {
                match t {
                    [Symbol('#'), Word(s), rest @ ..] => {
                        tests.push(Test::Id(s.clone()));
                        specificity[0] += 1;
                        t = rest;
                    }
                    [Symbol('.'), Word(s), rest @ ..] => {
                        tests.push(Test::Class(s.clone()));
                        specificity[1] += 1;
                        t = rest;
                    }
                    [Symbol(':'), Word(s), rest @ ..] => {
                        let s = s.to_ascii_lowercase();
                        if !matches!(s.as_str(), "root" | "first-child" | "last-child") {
                            return None;
                        }
                        tests.push(Test::Pseudo(s));
                        specificity[1] += 1;
                        t = rest;
                    }
                    [Symbol('['), rest @ ..] => {
                        let end = rest.iter().position(|v| *v == Symbol(']'))?;
                        let [Word(key), tail @ ..] = trim(&rest[..end]) else {
                            return None;
                        };
                        let value = match trim(tail) {
                            [] => None,
                            [Symbol('='), v @ ..] => match trim(v) {
                                [Word(s) | Quoted(s)] => Some(s.clone()),
                                _ => return None,
                            },
                            _ => return None,
                        };
                        tests.push(Test::Attribute(key.to_ascii_lowercase(), value));
                        specificity[1] += 1;
                        t = &rest[end + 1..];
                    }
                    _ => break,
                }
            }
            if start == t.len() {
                return None;
            }
            parts.push((relation, tests));
            if t.is_empty() {
                break;
            }
            let spaced = t.first() == Some(&Space);
            t = trim(t);
            if let [Symbol(c @ ('>' | '+' | '~')), rest @ ..] = t {
                relation = *c;
                t = trim(rest);
            } else if spaced {
                relation = ' ';
            } else {
                return None;
            }
        }
        Some(Self { parts, specificity })
    }
    pub fn matches(&self, doc: &Document, id: NodeId) -> bool {
        if let [(_, tests)] = self.parts.as_slice() {
            return doc.node(id).tag().is_some() && tests.iter().all(|test| test.matches(doc, id));
        }
        let mut candidates = vec![id];
        for (i, (relation, tests)) in self.parts.iter().enumerate().rev() {
            candidates.retain(|&n| {
                doc.node(n).tag().is_some() && tests.iter().all(|test| test.matches(doc, n))
            });
            if i == 0 || candidates.is_empty() {
                return !candidates.is_empty();
            }
            let mut next = HashSet::new();
            for n in candidates {
                let parent = doc.node(n).parent;
                match relation {
                    '>' => next.extend(parent),
                    '+' => next.extend(siblings(doc, n).take_while(|&v| v != n).last()),
                    '~' => next.extend(siblings(doc, n).take_while(|&v| v != n)),
                    _ => next.extend(std::iter::successors(parent, |&p| doc.node(p).parent)),
                }
            }
            candidates = next.into_iter().collect();
        }
        false
    }
}
