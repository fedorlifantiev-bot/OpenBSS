//! OpenBSS: HTML, DOM and CSS style computation.
#![forbid(unsafe_code)]
pub mod css;
mod dom;
mod entities;
pub mod events;
pub mod js;
pub mod layout;
pub mod net;
pub mod paint;
mod tokenizer;
pub use dom::{Document, Kind, Node, NodeId, parse};
pub use tokenizer::{Attributes, Token, tokenize};
