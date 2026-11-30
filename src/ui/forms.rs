use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn field_label(label: &str, p: Paint) -> El {
    text(label)
        .font(TextStyle::new(11.5, 550.0))
        .color(p.t.text_secondary)
}

/// A segmented choice. Each option is a keyboard-reachable radio that exposes its label and
/// selected state, so Settings, Account, and the reader share one control.
pub(crate) fn segmented<T: Copy + PartialEq + 'static>(
    options: &[(&'static str, &'static str, T)],
    selected: T,
    p: Paint,
    on: fn(&mut State, T),
) -> El {
    let mut row = row()
        .w_full()
        .h(46.0)
        .min_h(44.0)
        .padding(1.0)
        .gap(2.0)
        .radius(radius::MD)
        .role("radiogroup")
        .fill(p.t.control_track);
    for &(label, key, value) in options {
        let active = value == selected;
        row = row.child(
            el().key(key)
                .role("radio")
                .label(label)
                .checked(active)
                .grow(1.0)
                .min_w(44.0)
                .h_full()
                .min_h(44.0)
                .center()
                .radius(radius::SM)
                .fill(if active {
                    p.t.card
                } else {
                    p.t.control_track.alpha(0.0)
                })
                .hover(p.t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| on(s, value))
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 550.0))
                        .color(if active { p.t.text } else { p.t.text_secondary }),
                ),
        );
    }
    row
}
