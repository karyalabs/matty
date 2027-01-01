//! The Markdown parser.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-markdown --test suite <file>::`.

mod ast;
mod broken_text;
mod entities;
mod from_html;
mod hostile;
mod view_parser;
mod webapp;
