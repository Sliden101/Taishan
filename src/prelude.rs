//! Common imports for screens and components. Kept small on purpose.

pub(crate) use std::cell::RefCell;
pub(crate) use std::rc::Rc;

pub(crate) use rune::tok::{motion, radius};
pub(crate) use rune::{
    Color, Cursor, El, ScrollPos, ScrollSpec, TextStyle, Tx, WheelEvent, col, el, oklch, oklcha,
    row, text, text_input,
};

pub(crate) use crate::catalog::{NOVELS, Novel};
pub(crate) use crate::progress::{ago, continue_entry, percent, source_percent};
pub(crate) use crate::store::Progress;
pub(crate) use crate::{AuthMode, Screen, ScrollKinetics, State, SyncState};
