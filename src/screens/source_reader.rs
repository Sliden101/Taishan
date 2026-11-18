use std::borrow::Cow;

use rune::{Live, Spring};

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
    let count = s
        .source
        .novel
        .as_ref()
        .map_or(1, |n| n.chapters.len().max(1));
    let top_h = if p.mobile { 52.0 } else { 56.0 };
    let bottom_h = if p.mobile { 56.0 } else { 58.0 };
    let chrome_hidden = s.reader_chrome_hidden.clone();
    let chrome_top = Live::new([0.0, if chrome_hidden.get() { -top_h } else { 0.0 }]);
    let chrome_bottom = Live::new([0.0, if chrome_hidden.get() { bottom_h } else { 0.0 }]);
    let key = format!("source-reader-scroll-{}", reader.chapter_index);
    let wheel_key = key.clone();
    let track_key = key.clone();
    let motion = s.scroll.clone();
    let frac = s.scroll_frac.clone();
    let restoring = s.reader_restoring.clone();
    let restore = s.restore.clone();
    let want = s.want_y.clone();
    let live = s.progress.clone();
    let live_bar = s.progress.clone();
    let top_motion = chrome_top.clone();
    let bottom_motion = chrome_bottom.clone();
    let last_offset = s.reader_last_offset.clone();
    let base = reader.chapter_index as f32 / count as f32;
    let span = 1.0 / count as f32;
    let page_w = if p.mobile {
        (p.width - 40.0).max(260.0)
    } else {
        700.0
    };
    let paragraph_gap = 20.0 * scale;
    let body_version = (
        reader.key.clone(),
        reader.chapter_index,
        scale.to_bits(),
        p.dark,
        page_w.to_bits(),
    );
    let body = rune::memo(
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
                    31.0 * scale + paragraph_gap,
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
                        col().w_full().pb(paragraph_gap).child(
                            text(para)
                                .key(text_key)
                                .font(if i == 0 {
                                    TextStyle::new(19.0 * scale, 450.0).lh(31.0 * scale)
                                } else {
                                    body_font(scale)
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
                                .selectable(true),
                        )
                    },
                )
                .on_visible_rows(|s: &mut State, range| {
                    s.reader_visible_start.set(range.start);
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
                        .font(title_font(30.0 * scale))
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
        // A layout that moves while the reader scrolls arms the one short wake that persists
        // the place once motion stops. No fixed interval runs while the tab is idle.
        s.reader_last_scroll.set(crate::store::now_ms() as f64);
        tx.wake_after(std::time::Duration::from_millis(250));
        tx.live_only();
    });
    let scroll = col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_wheel(move |s: &mut State, ev: WheelEvent, tx: &mut Tx| {
            s.kinetic_wheel(&wheel_key, ev, tx)
        })
        .on_scroll_offset(move |at: ScrollPos| {
            motion.borrow_mut().track(&track_key, at);
            let max = at.max[1].max(1.0);
            let next = (at.offset[1] / max).clamp(0.0, 1.0);
            frac.set(next);
            live.set((base + next * span).clamp(0.0, 1.0));
            if at.max[1] > 1.0 {
                if let Some(target) = restore.take() {
                    want.set(Some(target * at.max[1]));
                }
            }

            // Reading chrome rides above the page and slides away as the reader moves down.
            // Scrolling back up, or reaching the top, brings it back.
            let y = at.offset[1];
            let previous = last_offset.replace(y);
            let (by_hand, _, _) = rune::scroll_watch_state();
            let hidden = chrome_hidden.get();
            let restoring = restoring.replace(false);
            let at_start = y <= 2.0;
            let at_end = at.max[1] <= 0.0 || y >= at.max[1] - 2.0;
            let hide = if restoring || at_start || at_end {
                false
            } else if !by_hand {
                hidden
            } else if y < previous - 4.0 {
                false
            } else {
                hidden || (y > previous + 6.0 && y > top_h)
            };
            if hide != hidden {
                chrome_hidden.set(hide);
                top_motion.set([0.0, if hide { -top_h } else { 0.0 }]);
                bottom_motion.set([0.0, if hide { bottom_h } else { 0.0 }]);
            }
        })
        .on_layout_tx(|s: &mut State, _rect, tx| {
            if let Some(anchor) = s.reader_anchor_target.take()
                && let Some(reader) = s.source.reader.as_ref()
            {
                s.reader_restoring.set(true);
                tx.scroll_into_view(format!("{}-para-{anchor}", reader.key));
            }
        })
        .child(
            col()
                .w_full()
                .items_center()
                .pt(top_h + if p.mobile { 28.0 } else { 34.0 } * scale)
                .pb(bottom_h + if p.mobile { 28.0 } else { 34.0 } * scale)
                .px(if p.mobile { 20.0 } else { 28.0 })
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
            back_icon("source-reader-back", "Story", p, |s: &mut State| {
                s.leave_reader();
            })
        } else {
            back_button("Story", "source-reader-back", p, |s: &mut State| {
                s.leave_reader();
            })
        })
        .child(
            col()
                .gap(1.0)
                .items_center()
                .child(
                    text(reader.novel_title.clone())
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(reader.chapter_title.clone())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(reader_icon_button(
                    "A-",
                    "source-font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(reader_icon_button(
                    "A+",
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
                )),
        );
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
                .child(
                    text(if s.source.loading {
                        "Loading…".into()
                    } else {
                        format!("Chapter {} of {}", reader.chapter_index + 1, count)
                    })
                    .font(TextStyle::new(10.5, 450.0))
                    .color(p.t.text_secondary),
                ),
        )
        .child(chapter_nav_button(
            "Next chapter",
            &CHEVRON_RIGHT,
            "source-next-chapter",
            p,
            can_next,
            |s: &mut State| s.source_step_chapter(1),
        ));
    col()
        .w_full()
        .h_full()
        .fill(p.paper)
        .child(scroll)
        .child(
            top.absolute(0.0, 0.0)
                .w_full()
                .live_offset(chrome_top.smooth(Spring::new(0.24, 0.0)))
                .raise(),
        )
        .child(
            bottom
                .absolute(0.0, (p.height - bottom_h).max(0.0))
                .w_full()
                .live_offset(chrome_bottom.smooth(Spring::new(0.24, 0.0)))
                .raise(),
        )
}
