//! One module per screen; each exports a `screen(state, paint) -> El` view.

mod account;
mod auth;
mod detail;
mod discover;
mod library;
mod reader;
mod shell;
mod source_browse;
mod source_novel;
mod source_reader;

pub(crate) use account::*;
pub(crate) use auth::*;
pub(crate) use detail::*;
pub(crate) use discover::*;
pub(crate) use library::*;
pub(crate) use reader::*;
pub(crate) use shell::*;
pub(crate) use source_browse::*;
pub(crate) use source_novel::*;
pub(crate) use source_reader::*;
