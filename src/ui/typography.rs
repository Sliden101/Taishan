//! Reader typography controls. The reader's Aa surface and the Settings/Account reading sections
//! build from these helpers so their values and option sets cannot drift.

use super::buttons::*;
use super::forms::*;
use super::icons::*;
use super::theme::*;
use crate::prelude::*;
use crate::reader_prefs::{Alignment, LineHeight, Measure, Typeface};
use crate::store::ThemeMode;

const PANEL_WIDTH: f32 = 316.0;
/// Tall enough for the full control set at 44 pt touch targets, including the theme row.
const MAX_SHEET_HEIGHT: f32 = 640.0;
const MIN_PANEL_HEIGHT: f32 = 240.0;
/// Minimum touch target height (Apple's 44 pt guideline), shared by the panel's controls.
const CONTROL_H: f32 = 44.0;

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
                .child(
                    size_step_button(
                        "A-",
                        "Smaller text",
                        "reader-typography-font-down",
                        p,
                        |s: &mut State| s.font_step(-0.05),
                    )
                    .autofocus(),
                )
                .child(size_step_button(
                    "A+",
                    "Larger text",
                    "reader-typography-font-up",
                    p,
                    |s: &mut State| s.font_step(0.05),
                )),
        )
}

fn choice_control<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &[(&'static str, &'static str, T)],
    selected: T,
    p: Paint,
    on: fn(&mut State, T),
) -> El {
    col()
        .w_full()
        .gap(7.0)
        .child(
            text(label)
                .font(TextStyle::new(12.5, 550.0))
                .color(p.t.text),
        )
        .child(segmented(options, selected, p, on))
}

/// Theme follows the same System/Light/Dark choice on the reader Aa sheet, Settings → Reading,
/// and Account & sync, and persists through `State::set_theme_mode`.
pub(crate) fn theme_control(s: &State, p: Paint) -> El {
    choice_control(
        "Theme",
        &[
            ("System", "reader-theme-system", ThemeMode::System),
            ("Light", "reader-theme-light", ThemeMode::Light),
            ("Dark", "reader-theme-dark", ThemeMode::Dark),
        ],
        s.profile.theme_mode(),
        p,
        |s, mode| s.set_theme_mode(mode),
    )
}

pub(crate) fn leading_control(s: &State, p: Paint) -> El {
    choice_control(
        "Leading",
        &[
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
        ],
        s.profile.reader_prefs.line_height,
        p,
        |s, line_height| s.set_line_height(line_height),
    )
}

pub(crate) fn typeface_control(s: &State, p: Paint) -> El {
    choice_control(
        "Typeface",
        &[
            ("Sans", "reader-typography-typeface-sans", Typeface::Sans),
            ("Serif", "reader-typography-typeface-serif", Typeface::Serif),
        ],
        s.profile.reader_prefs.typeface,
        p,
        |s, typeface| s.set_typeface(typeface),
    )
}

pub(crate) fn measure_control(s: &State, p: Paint) -> El {
    choice_control(
        "Measure",
        &[
            (
                "Narrow",
                "reader-typography-measure-narrow",
                Measure::Narrow,
            ),
            (
                "Standard",
                "reader-typography-measure-standard",
                Measure::Standard,
            ),
            ("Wide", "reader-typography-measure-wide", Measure::Wide),
        ],
        s.profile.reader_prefs.measure,
        p,
        |s, measure| s.set_measure(measure),
    )
}

pub(crate) fn alignment_control(s: &State, p: Paint) -> El {
    choice_control(
        "Alignment",
        &[
            (
                "Start",
                "reader-typography-alignment-start",
                Alignment::Start,
            ),
            (
                "Justify",
                "reader-typography-alignment-justify",
                Alignment::Justify,
            ),
        ],
        s.profile.reader_prefs.alignment,
        p,
        |s, alignment| s.set_alignment(alignment),
    )
}

/// The full control set shared by the reader Aa surface, Settings → Reading, and Account &
/// sync. Labels, option sets, and keys are identical so the three surfaces cannot drift.
pub(crate) fn typography_controls(s: &State, p: Paint) -> El {
    col()
        .w_full()
        .gap(14.0)
        .child(text_size_control(s, p))
        .child(theme_control(s, p))
        .child(leading_control(s, p))
        .child(typeface_control(s, p))
        .child(measure_control(s, p))
        .child(alignment_control(s, p))
        .child(
            quiet_button(
                "Reset to defaults",
                "reader-typography-reset",
                p,
                |s: &mut State| s.reset_reader_typography(),
            )
            .h(CONTROL_H),
        )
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
        (p.height - MAX_SHEET_HEIGHT - 12.0).max(top_h + 8.0)
    } else {
        top_h + 8.0
    };
    let panel_h = MAX_SHEET_HEIGHT.min((p.height - top - 12.0).max(MIN_PANEL_HEIGHT));
    let controls = typography_controls(s, p)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    col()
        .key("reader-typography-panel")
        .role("dialog")
        .label("Typography")
        .absolute(left, top)
        .w(width)
        .h(panel_h)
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
                .child(
                    reader_glyph_button(
                        "Close typography",
                        &CLOSE,
                        "reader-typography-close",
                        p,
                        |s: &mut State| s.typography_open = false,
                    )
                    .size(CONTROL_H, CONTROL_H),
                ),
        )
        .child(controls)
}

fn size_step_button(visible: &str, label: &str, key: &str, p: Paint, on: fn(&mut State)) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .w(52.0)
        .h(CONTROL_H)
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
