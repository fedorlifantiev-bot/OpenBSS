//! OpenBSS: HTML tokenizer and arena-backed document tree.
#![forbid(unsafe_code)]
mod dom;
mod entities;
mod tokenizer;
pub use dom::{Document, Kind, Node, NodeId, parse};
pub use tokenizer::{Attributes, Token, tokenize};
