//! Pure qmodel-1 parser, semantic checker, canonical writer, and layout.

pub mod check;
pub mod codegen;
pub mod layout;
pub mod xml;

pub use check::check;
