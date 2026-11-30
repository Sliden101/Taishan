use std::borrow::Cow;

use rune::Spring;

use crate::prelude::*;
use crate::store::ThemeMode;
use crate::ui::*;

#[cfg(test)]
thread_local! {
    pub(crate) static READER_BODY_BUILDS: std::cell::Cell<u32> =
        const { std::cell::Cell::new(0) };
}

pub(crate) fn source_reader(s: &State, p: Paint) -> El {
    let Some(reader) = s.source.reader.as_ref() else {
        return empty_source(p, "Open a chapter from a source first.");
    };
    let scale = s.profile.font_scale;
    let prefs = s.profile.reader_prefs;
    let leading = prefs.line_height.multiplier();
    let family = prefs.typeface.family();
    let padding = prefs.measure.padding(p.mobile);
    let page_w = prefs.measure.column_width(p.width, p.mobile);
    let count = s
        .source
        .novel
        .as_ref()
        .map_or(1, |n| n.chapters.len().max(1));
    let top_h = if p.mobile { 52.0 } else { 56.0 };
    let bottom_h = if p.mobile { 56.0 } else { 58.0 };
    let session = s.reader.clone();
    session.layout(top_h, bottom_h);
    let key = format!("source-reader-scroll-{}", reader.chapter_index);
    let live_bar = session.progress();
    let top_motion = session.chrome_top();
    let bottom_motion = session.chrome_bottom();
    let percent = session.percent();
    let paragraph_gap = 20.0 * scale;
    let content_top = if s.focus_mode {
        16.0
    } else {
        top_h + if p.mobile { 28.0 } else { 34.0 } * scale
    };
    let content_bottom = if s.focus_mode {
        16.0
    } else {
        bottom_h + if p.mobile { 28.0 } else { 34.0 } * scale
    };
    let body_version = (
        reader.key.clone(),
        reader.chapter_index,
        scale.to_bits(),
        prefs.line_height,
        prefs.measure,
        prefs.alignment,
        prefs.typeface,
        p.dark,
        page_w.to_bits(),
    );
    let body_column = rune::memo(
        format!("reader-body-{}", reader.key),
        body_version,
        move || {
            #[cfg(test)]
            READER_BODY_BUILDS.with(|builds| builds.set(builds.get() + 1));
            let paragraph_count = reader.paragraph_count();
            let paragraphs = col()
                .key("reader-paragraphs")
                .w_full()
                .growth(rune::GrowthSpec::default())
                .virtual_rows(
                    paragraph_count,
                    17.0 * scale * leading + 2.0 * scale + paragraph_gap,
                    move |s: &State, i| {
                        let chapter = s
                            .source
                            .reader
                            .as_ref()
                            .map_or("none", |reader| reader.key.as_str());
                        Cow::Owned(format!("{chapter}-para-{i}"))
                    },
                    move |s: &State, i| {
                        let Some(reader) = s.source.reader.as_ref() else {
                            return el().w_full().h(1.0);
                        };
                        let para = reader.paragraph(i).to_string();
                        let text_key = format!("{}-text-{i}", reader.key);
                        let mut body = text(para)
                            .key(text_key)
                            .font(if i == 0 {
                                body_font_at_for(19.0 * scale, 450.0, leading, family)
                            } else {
                                body_font_for(scale, leading, family)
                            })
                            .color(if i == 0 {
                                p.t.text
                            } else if p.dark {
                                oklch(0.88, 0.004, 72.0)
                            } else {
                                oklch(0.30, 0.007, 70.0)
                            })
                            .w_full()
                            .wrap()
                            .selectable(true);
                        if prefs.alignment.justifies() {
                            body = body.justify();
                        }
                        col().w_full().pb(paragraph_gap).child(body)
                    },
                )
                .on_visible_rows(|s: &mut State, range| {
                    s.reader.visible_rows(range.start);
                    false
                });
            col()
                .w(page_w)
                .max_w(page_w)
                .gap(0.0)
                .child(
                    text(reader.novel_title.to_uppercase())
                        .font(TextStyle::new(10.5, 700.0).tracking(1.1))
                        .color(p.accent),
                )
                .child(el().h(10.0))
                .child(
                    text(reader.chapter_title.clone())
                        .key("reader-chapter-title")
                        .font(title_font_for(30.0 * scale, family))
                        .color(p.t.text)
                        .wrap()
                        .w_full(),
                )
                .child(el().h(12.0))
                .child(
                    text(format!("Chapter {} of {}", reader.chapter_index + 1, count))
                        .font(TextStyle::new(11.5, 450.0))
                        .color(p.t.text_secondary),
                )
                .child(el().h(22.0))
                .child(el().h(1.0).w_full().fill(p.line))
                .child(el().h(28.0))
                .child(paragraphs)
                .child(el().h(40.0))
        },
    )
    .on_layout_tx(|s: &mut State, _rect, tx| {
        s.reader.layout_moved(tx);
    });
    let body = col()
        .key("reader-body-column")
        .w(page_w)
        .max_w(page_w)
        .child(body_column);
    let scroll = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(|s: &mut State, ev: WheelEvent, tx: &mut Tx| s.reader.wheel(ev, tx))
        .on_scroll_offset({
            let session = session.clone();
            move |at: ScrollPos| session.scroll(at)
        })
        .on_layout_tx(|s: &mut State, _rect, tx| {
            if let Some((key, anchor)) = s.reader.take_anchor() {
                tx.scroll_into_view(format!("{key}-para-{anchor}"));
            }
        })
        .child(
            col()
                .w_full()
                .items_center()
                .pt(content_top)
                .pb(content_bottom)
                .px(padding)
                .child(body),
        );
    let top = row()
        .w_full()
        .h(top_h)
        .px(if p.mobile { 10.0 } else { 20.0 })
        .gap(8.0)
        .center_y()
        .justify_between()
        .fill(p.paper)
        .child(if p.mobile {
            back_icon_tx("source-reader-back", "Story", p, |s: &mut State, tx| {
                s.leave_reader_request(tx);
            })
        } else {
            back_button_tx("Story", "source-reader-back", p, |s: &mut State, tx| {
                s.leave_reader_request(tx);
            })
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .items_center()
                .child(
                    text(reader.novel_title.clone())
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .truncate()
                        .w_full()
                        .align(rune::Align::Center),
                )
                .child(
                    text(reader.chapter_title.clone())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate()
                        .w_full()
                        .align(rune::Align::Center),
                ),
        )
        .child({
            let mut controls = row().gap(4.0).center_y();
            if !p.mobile {
                controls = controls
                    .child(reader_text_button(
                        "A-",
                        "Smaller text",
                        "source-font-down",
                        p,
                        |s: &mut State| s.font_step(-0.05),
                    ))
                    .child(reader_text_button(
                        "A+",
                        "Larger text",
                        "source-font-up",
                        p,
                        |s: &mut State| s.font_step(0.05),
                    ))
                    .child(reader_glyph_button(
                        if p.dark {
                            "Use light theme"
                        } else {
                            "Use dark theme"
                        },
                        if p.dark { &SUN } else { &MOON },
                        "source-theme",
                        p,
                        {
                            let target = if p.dark {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            };
                            move |s: &mut State| s.set_theme_mode(target)
                        },
                    ));
            }
            // Phones keep the toolbar to focus and Aa; the rest lives in the sheet.
            controls = controls.child(reader_glyph_button_tx(
                "Enter focus mode",
                &FOCUS,
                "source-focus",
                p,
                |s: &mut State, tx| s.toggle_focus_mode(tx),
            ));
            controls.child(
                el().key("source-typography")
                    .role("button")
                    .label("Typography settings")
                    .checked(s.typography_open)
                    .expanded(s.typography_open)
                    .size(44.0, 44.0)
                    .center()
                    .radius(radius::SM)
                    .fill(p.t.control_track.alpha(0.0))
                    .hover(p.t.hover)
                    .press(p.t.press)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(|s: &mut State| s.typography_open = !s.typography_open)
                    .child(text("Aa").font(TextStyle::new(12.0, 650.0)).color(p.t.text)),
            )
        });
    let can_prev = reader.chapter_index > 0;
    let can_next = reader.chapter_index + 1 < count;
    let bottom = row()
        .w_full()
        .h(bottom_h)
        .px(if p.mobile { 8.0 } else { 14.0 })
        .gap(10.0)
        .center_y()
        .fill(p.paper)
        .child(chapter_nav_button(
            "Previous chapter",
            &CHEVRON_LEFT,
            "source-prev-chapter",
            p,
            can_prev,
            |s: &mut State| s.source_step_chapter(-1),
        ))
        .child(
            col()
                .grow(1.0)
                .gap(5.0)
                .items_center()
                .child(
                    el().key("source-progress-track")
                        .w_full()
                        .h(3.0)
                        .radius(1.5)
                        .fill(p.t.control_off)
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(p.accent)
                                .origin(0.0, 0.5)
                                .live_scale(&live_bar),
                        ),
                )
                .child({
                    let mut readout = row().gap(2.0).center_y().child(
                        text(if s.source.loading {
                            "Loading…".into()
                        } else {
                            format!("Chapter {} of {}", reader.chapter_index + 1, count)
                        })
                        .font(TextStyle::new(10.5, 450.0))
                        .color(p.t.text_secondary),
                    );
                    if !s.source.loading {
                        readout = readout
                            .child(
                                text(" · ")
                                    .font(TextStyle::new(10.5, 450.0))
                                    .color(p.t.text_secondary),
                            )
                            .child(
                                text("100%")
                                    .key("source-chapter-percent")
                                    .font(TextStyle::new(10.5, 450.0))
                                    .color(p.t.text_secondary)
                                    .live_text(&percent),
                            );
                    }
                    readout
                }),
        )
        .child(chapter_nav_button(
            "Next chapter",
            &CHEVRON_RIGHT,
            "source-next-chapter",
            p,
            can_next,
            |s: &mut State| s.source_step_chapter(1),
        ));
    let mut root = col().w_full().h_full().fill(p.paper).child(scroll);
    if s.focus_mode {
        root = root.child(
            reader_glyph_button_tx(
                "Exit focus mode",
                &EXIT_FOCUS,
                "reader-focus-exit",
                p,
                |s: &mut State, tx| s.toggle_focus_mode(tx),
            )
            .absolute((p.width - 54.0).max(10.0), 10.0)
            .fill(p.t.card)
            .border(1.0, p.t.card_border)
            .shadow(0.0, 12.0, p.t.shadow_soft)
            .raise(),
        );
    } else {
        root = root
            .child(
                top.absolute(0.0, 0.0)
                    .w_full()
                    .live_offset(top_motion.smooth(Spring::new(0.24, 0.0)))
                    .raise(),
            )
            .child(
                bottom
                    .absolute(0.0, (p.height - bottom_h).max(0.0))
                    .w_full()
                    .live_offset(bottom_motion.smooth(Spring::new(0.24, 0.0)))
                    .raise(),
            );
    }
    if s.typography_open {
        let scrim = el()
            .key("reader-typography-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(oklcha(0.0, 0.0, 0.0, if p.dark { 0.32 } else { 0.18 }))
            .a11y_hidden()
            .raise()
            .on_press(|s: &mut State| s.typography_open = false);
        // One modal root contains the scrim and the panel, so the dialog stays reachable while
        // the background is inert, and a scrim press still dismisses it.
        root = root.child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .modal(true, |s: &mut State| s.typography_open = false)
                .child(scrim)
                .child(reader_typography_panel(s, p, top_h)),
        );
    }
    root
}
