//! Reader typography controls. The reader's Aa surface and the Settings/Account reading sections
//! build from these helpers so their values and option sets cannot drift.

use super::buttons::*;
use super::forms::*;
use super::icons::*;
use super::theme::*;
use crate::prelude::*;
use crate::reader_prefs::LineHeight;

const PANEL_WIDTH: f32 = 316.0;
const SHEET_HEIGHT: f32 = 286.0;

pub(crate) fn text_size_control(s: &State, p: Paint) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Text size")
                        .font(TextStyle::new(12.5, 550.0))
                        .color(p.t.text),
                )
                .child(
                    text(format!("{:.0}%", s.profile.font_scale * 100.0))
                        .key("reader-typography-size-value")
                        .font(TextStyle::new(11.5, 600.0))
                        .color(p.accent),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(6.0)
                .center_y()
                .child(size_step_button(
                    "A-",
                    "Smaller text",
                    "reader-typography-font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(size_step_button(
                    "A+",
                    "Larger text",
                    "reader-typography-font-up",
                    p,
                    |s: &mut State| s.font_step(0.05),
                )),
        )
}

pub(crate) fn leading_control(s: &State, p: Paint) -> El {
    let options = [
        (
            "Compact",
            "reader-typography-leading-compact",
            LineHeight::Compact,
        ),
        (
            "Standard",
            "reader-typography-leading-standard",
            LineHeight::Standard,
        ),
        (
            "Relaxed",
            "reader-typography-leading-relaxed",
            LineHeight::Relaxed,
        ),
    ];
    col()
        .w_full()
        .gap(7.0)
        .child(
            text("Leading")
                .font(TextStyle::new(12.5, 550.0))
                .color(p.t.text),
        )
        .child(segmented(
            &options,
            s.profile.reader_prefs.line_height,
            p,
            |s, line_height| s.set_line_height(line_height),
        ))
}

/// The reader's dismissible Aa surface: an anchored panel on desktop and a bottom sheet on
/// phones. It floats above the reader chrome and the page.
pub(crate) fn reader_typography_panel(s: &State, p: Paint, top_h: f32) -> El {
    let width = if p.mobile {
        (p.width - 24.0).max(260.0)
    } else {
        PANEL_WIDTH
    };
    let left = if p.mobile {
        12.0
    } else {
        (p.width - width - 20.0).max(12.0)
    };
    let top = if p.mobile {
        (p.height - SHEET_HEIGHT - 12.0).max(top_h + 8.0)
    } else {
        top_h + 8.0
    };
    let mut panel = col()
        .key("reader-typography-panel")
        .role("dialog")
        .label("Typography")
        .absolute(left, top)
        .w(width)
        .padding(16.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .shadow(0.0, 18.0, p.t.shadow_soft)
        .raise()
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Typography")
                        .key("reader-typography-title")
                        .font(TextStyle::new(14.0, 650.0))
                        .color(p.t.text),
                )
                .child(reader_glyph_button(
                    "Close typography",
                    &CLOSE,
                    "reader-typography-close",
                    p,
                    |s: &mut State| s.typography_open = false,
                )),
        )
        .child(text_size_control(s, p))
        .child(leading_control(s, p))
        .child(quiet_button(
            "Reset to defaults",
            "reader-typography-reset",
            p,
            |s: &mut State| s.reset_reader_typography(),
        ));
    if p.mobile {
        panel = panel.h(SHEET_HEIGHT);
    }
    panel
}

fn size_step_button(visible: &str, label: &str, key: &str, p: Paint, on: fn(&mut State)) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .w(46.0)
        .h(36.0)
        .center()
        .radius(radius::SM)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(visible)
                .font(TextStyle::new(12.0, 650.0))
                .color(p.t.text),
        )
}
