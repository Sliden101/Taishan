use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn field_label(label: &str, p: Paint) -> El {
    text(label)
        .font(TextStyle::new(11.5, 550.0))
        .color(p.t.text_secondary)
}
