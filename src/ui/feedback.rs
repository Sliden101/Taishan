use super::icons::*;
use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn empty_source(p: Paint, message: &str) -> El {
    col().w_full().center().padding(30.0).child(
        text(message)
            .font(TextStyle::new(13.0, 450.0))
            .color(p.t.text_secondary),
    )
}

pub(crate) fn loading_row(p: Paint, message: &str) -> El {
    row()
        .role("status")
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .center_y()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .child(el().size(6.0, 6.0).radius(3.0).fill(p.accent))
        .child(
            text(message.to_string())
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text_secondary),
        )
}

pub(crate) fn notice_banner(notice: &str, p: Paint) -> El {
    row()
        .key("notice")
        .w_full()
        .padding(10.0)
        .radius(radius::SM)
        .gap(8.0)
        .fill(p.t.control_track)
        .child(
            text(notice.to_string())
                .font(TextStyle::new(11.0, 450.0))
                .color(p.t.text_secondary)
                .wrap()
                .grow(1.0),
        )
        .child(
            el().key("notice-dismiss")
                .role("button")
                .label("Dismiss notice")
                .size(44.0, 44.0)
                .min_w(44.0)
                .min_h(44.0)
                .center()
                .radius(radius::SM)
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut State| {
                    s.notice = None;
                })
                .child(glyph(&CLOSE, 14.0, p.t.text_secondary)),
        )
}

pub(crate) fn error_banner(message: &str, p: Paint) -> El {
    row()
        .role("alert")
        .w_full()
        .padding(10.0)
        .radius(radius::SM)
        .gap(8.0)
        .fill(oklcha(0.55, 0.16, 30.0, 0.12))
        .child(
            el().size(6.0, 6.0)
                .radius(3.0)
                .fill(oklcha(0.62, 0.18, 30.0, 0.95)),
        )
        .child(
            text(message.to_string())
                .font(TextStyle::new(11.5, 450.0))
                .color(if p.dark {
                    oklch(0.78, 0.1, 30.0)
                } else {
                    oklch(0.48, 0.16, 30.0)
                })
                .wrap()
                .grow(1.0),
        )
}
