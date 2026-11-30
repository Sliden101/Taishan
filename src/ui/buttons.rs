use super::icons::*;
use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn primary_button(
    label: &str,
    key: &str,
    p: Paint,
    enabled: bool,
    on: impl Fn(&mut State) + 'static,
) -> El {
    let fill = if enabled { p.accent } else { p.t.control_off };
    el().key(key)
        .role("button")
        .label(label)
        .w_full()
        .h(46.0)
        .min_w(44.0)
        .center()
        .radius(radius::MD)
        .fill(fill)
        .hover(oklcha(1.0, 0.0, 0.0, 0.06))
        .press(oklcha(0.0, 0.0, 0.0, 0.08))
        .focusable(enabled)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State| {
            if enabled {
                on(s);
            }
        })
        .child(
            text(label)
                .font(TextStyle::new(13.5, 650.0))
                .color(if enabled {
                    p.accent_text
                } else {
                    p.t.text_secondary
                }),
        )
}

pub(crate) fn primary_button_sized(
    label: &str,
    key: &str,
    p: Paint,
    width: f32,
    on: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .w(width)
        .h(44.0)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .radius(radius::SM)
        .fill(p.accent)
        .hover(oklcha(1.0, 0.0, 0.0, 0.07))
        .press(oklcha(0.0, 0.0, 0.0, 0.09))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(12.0, 650.0))
                .color(p.accent_text),
        )
}

pub(crate) fn quiet_button(
    label: &str,
    key: &str,
    p: Paint,
    on: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .h(44.0)
        .min_w(44.0)
        .px(14.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(12.0, 550.0))
                .color(p.t.text),
        )
}

pub(crate) fn back_button(
    label: &str,
    key: &str,
    p: Paint,
    on: impl Fn(&mut State) + 'static,
) -> El {
    back_button_tx(label, key, p, move |s, _| on(s))
}

pub(crate) fn back_button_tx(
    label: &str,
    key: &str,
    p: Paint,
    on: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(44.0)
        .min_w(44.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::SM)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press_tx(on)
        .child(glyph(&BACK, 14.0, p.t.text_secondary))
        .child(
            text(label)
                .font(TextStyle::new(12.5, 550.0))
                .color(p.t.text_secondary),
        )
}

pub(crate) fn back_icon(key: &str, label: &str, p: Paint, on: impl Fn(&mut State) + 'static) -> El {
    back_icon_tx(key, label, p, move |s, _| on(s))
}

pub(crate) fn back_icon_tx(
    key: &str,
    label: &str,
    p: Paint,
    on: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .size(44.0, 44.0)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .radius(radius::SM)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press_tx(on)
        .child(glyph(&BACK, 16.0, p.t.text))
}

/// A reader toolbar button with visible text and an explicit accessible name.
/// The touch target stays at least 44 pt even though the glyph is visually small.
pub(crate) fn reader_text_button(
    visible: &str,
    label: &str,
    key: &str,
    p: Paint,
    on: fn(&mut State),
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .size(44.0, 44.0)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track.alpha(0.0))
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(visible)
                .font(TextStyle::new(12.0, 600.0))
                .color(p.t.text),
        )
}

pub(crate) fn reader_glyph_button(
    label: &str,
    icon: &'static rune::Icon,
    key: &str,
    p: Paint,
    on: impl Fn(&mut State) + 'static,
) -> El {
    reader_glyph_button_tx(label, icon, key, p, move |s, _| on(s))
}

pub(crate) fn reader_glyph_button_tx(
    label: &str,
    icon: &'static rune::Icon,
    key: &str,
    p: Paint,
    on: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .size(44.0, 44.0)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track.alpha(0.0))
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press_tx(on)
        .child(glyph(icon, 16.0, p.t.text))
}

pub(crate) fn chapter_nav_button(
    label: &str,
    icon: &'static rune::Icon,
    key: &str,
    p: Paint,
    enabled: bool,
    on: impl Fn(&mut State) + 'static,
) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .w(50.0)
        .h(44.0)
        .min_w(44.0)
        .min_h(44.0)
        .center()
        .radius(radius::MD)
        .fill(p.t.control_track.alpha(if enabled { 0.12 } else { 0.05 }))
        .hover(if enabled {
            p.t.hover
        } else {
            p.t.control_track.alpha(0.05)
        })
        .press(if enabled {
            p.t.press
        } else {
            p.t.control_track.alpha(0.05)
        })
        .cursor(if enabled {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .focusable(enabled)
        .disabled(!enabled)
        .on_press(move |s: &mut State| {
            if enabled {
                on(s);
            }
        })
        .child(glyph(
            icon,
            20.0,
            if enabled {
                p.t.text
            } else {
                p.t.text_secondary
            },
        ))
}
