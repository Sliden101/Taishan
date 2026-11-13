use crate::prelude::*;
use crate::ui::*;

pub(crate) fn reader(s: &State, p: Paint) -> El {
    let novel = s.novel();
    let chapter_index = s.chapter.min(novel.chapters.len().saturating_sub(1));
    let chapter = &novel.chapters[chapter_index];
    let scale = s.profile.font_scale;
    let key = s.scroll_key();
    let wheel_key = key.clone();
    let track_key = key.clone();
    let motion = s.scroll.clone();
    let total = novel.chapters.len().max(1);
    let frac = s.scroll_frac.clone();
    let restore = s.restore.clone();
    let want = s.want_y.clone();
    let live = s.progress.clone();
    let live_bar = s.progress.clone();
    let chapter_base = chapter_index as f32 / total as f32;
    let chapter_span = 1.0 / total as f32;

    let mut paragraphs = col().w_full().gap(20.0 * scale);
    for (i, para) in chapter
        .body
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .enumerate()
    {
        if i == 0 {
            paragraphs = paragraphs.child(
                text(para)
                    .font(TextStyle::new(19.0 * scale, 450.0).lh(31.0 * scale))
                    .color(if p.dark {
                        p.t.text
                    } else {
                        oklch(0.24, 0.008, 70.0)
                    })
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        } else {
            paragraphs = paragraphs.child(
                text(para)
                    .font(body_font(scale))
                    .color(if p.dark {
                        oklch(0.88, 0.004, 72.0)
                    } else {
                        oklch(0.30, 0.007, 70.0)
                    })
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        }
    }

    let page_w = if p.mobile {
        (p.width - 40.0).max(260.0)
    } else {
        700.0
    };
    let content = col()
        .w(page_w)
        .max_w(page_w)
        .gap(0.0)
        .child(
            text(novel.title.to_uppercase())
                .font(TextStyle::new(10.5, 700.0).tracking(1.1))
                .color(p.accent),
        )
        .child(el().h(10.0))
        .child(
            text(chapter.title)
                .font(title_font(30.0 * scale))
                .color(if p.dark {
                    p.t.text
                } else {
                    oklch(0.20, 0.008, 70.0)
                })
                .wrap()
                .w_full(),
        )
        .child(el().h(12.0))
        .child(
            text(format!(
                "Chapter {} of {} · {} min read",
                chapter_index + 1,
                total,
                novel.minutes(chapter_index)
            ))
            .font(TextStyle::new(11.5, 450.0))
            .color(p.t.text_secondary),
        )
        .child(el().h(22.0))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(el().h(28.0))
        .child(paragraphs)
        .child(el().h(36.0))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(el().h(24.0))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(if chapter_index > 0 {
                    quiet_button("← Previous", "reader-prev", p, |s: &mut State| {
                        s.step_chapter(-1)
                    })
                } else {
                    text("").font(TextStyle::new(12.0, 400.0))
                })
                .child(
                    text(format!("Chapter {} of {}", chapter_index + 1, total))
                        .font(TextStyle::new(11.0, 450.0))
                        .color(p.t.text_secondary),
                )
                .child(if chapter_index + 1 < total {
                    primary_button_sized(
                        "Next chapter →",
                        "reader-next",
                        p,
                        150.0,
                        |s: &mut State| s.step_chapter(1),
                    )
                } else {
                    text("The end, for now")
                        .font(TextStyle::new(11.0, 500.0))
                        .color(p.t.text_secondary)
                }),
        )
        .child(el().h(40.0));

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
            live.set((chapter_base + next * chapter_span).clamp(0.0, 1.0));
            if at.max[1] > 1.0 {
                if let Some(target) = restore.take() {
                    want.set(Some(target * at.max[1]));
                }
            }
        })
        .child(
            col()
                .w_full()
                .items_center()
                .py(if p.mobile { 32.0 } else { 46.0 } * scale)
                .px(if p.mobile { 20.0 } else { 28.0 })
                .child(content),
        );

    let top = row()
        .w_full()
        .h(if p.mobile { 52.0 } else { 56.0 })
        .px(if p.mobile { 10.0 } else { 20.0 })
        .gap(8.0)
        .center_y()
        .justify_between()
        .fill(p.paper)
        .child(if p.mobile {
            back_icon("reader-back", "Story", p, |s: &mut State| {
                s.save_reading_place();
                s.screen = Screen::Detail;
                s.request_sync();
            })
        } else {
            back_button("Story", "reader-back", p, |s: &mut State| {
                s.save_reading_place();
                s.screen = Screen::Detail;
                s.request_sync();
            })
        })
        .child(
            col()
                .gap(1.0)
                .items_center()
                .child(
                    text(novel.title)
                        .font(TextStyle::new(12.5, 600.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(format!("Chapter {}", chapter_index + 1))
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(
            row()
                .gap(4.0)
                .center_y()
                .child(reader_icon_button(
                    "A−",
                    "font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(reader_icon_button("A+", "font-up", p, |s: &mut State| {
                    s.font_step(0.05)
                }))
                .child(reader_icon_button(
                    if p.dark { "☾" } else { "☀" },
                    "theme-toggle",
                    p,
                    |s: &mut State| {
                        s.profile.dark = !s.profile.dark;
                        s.profile.theme_set = true;
                        s.persist();
                    },
                )),
        );

    let bottom = row()
        .w_full()
        .h(46.0)
        .px(if p.mobile { 12.0 } else { 20.0 })
        .gap(16.0)
        .center_y()
        .fill(p.paper)
        .child(
            el().key("reader-progress-track")
                .grow(1.0)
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
            text(format!("Chapter {} of {}", chapter_index + 1, total))
                .font(TextStyle::new(10.5, 450.0))
                .color(p.t.text_secondary),
        )
        .child(
            text(if p.dark { "Dark" } else { "Paper" })
                .font(TextStyle::new(10.5, 600.0))
                .color(p.t.text_secondary),
        );

    col()
        .w_full()
        .h_full()
        .fill(p.paper)
        .child(top)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(scroll)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(bottom)
}
