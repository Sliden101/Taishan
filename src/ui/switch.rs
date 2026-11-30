use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn switch(
    key: &str,
    label: &str,
    checked: bool,
    p: Paint,
    on: impl Fn(&mut State) + 'static,
) -> El {
    let (w, h, k) = (38.0, 22.0, 18.0);
    let inset = (h - k) / 2.0;
    let knob_key = format!("{key}-knob");
    // The control keeps its compact visual track, but the whole row is a 44 pt touch target and
    // carries the switch semantics.
    el().key(key)
        .role("switch")
        .label(label)
        .checked(checked)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            el().size(w, h)
                .radius(h / 2.0)
                .fill(if checked { p.accent } else { p.t.control_off })
                .motion(motion::SNAPPY)
                .child(
                    el().key(knob_key)
                        .size(k, k)
                        .absolute(if checked { w - k - inset } else { inset }, inset)
                        .radius(k / 2.0)
                        .fill(p.t.knob)
                        .shadow(1.0, 3.0, p.t.knob_shadow),
                ),
        )
}
