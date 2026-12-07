//! A VBA interpreter for macros: modules are parsed once and run against a host application's object model.

pub mod ast;
mod builtins;
pub mod interp;
pub mod lex;
pub mod parse;
pub mod value;

pub use interp::{Host, Interp};
pub use value::{Handle, Res, Value, VbaError};
