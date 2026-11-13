use crate::prelude::*;
use crate::ui::*;

pub(crate) fn detail(s: &State, p: Paint) -> El {
    let novel = s.novel();
    let index = s.selected;
    let progress = s.profile.progress.get(novel.id);
    let chapter = progress.map_or(0, |x| x.chapter.min(novel.chapters.len().saturating_sub(1)));
    let pct = progress.map(|x| percent(x, novel)).unwrap_or(0);
    let mut meta = row().gap(8.0).flex_wrap();
    meta = meta
        .child(pill(novel.genre, p))
        .child(pill(novel.status, p))
        .child(pill(&format!("{} chapters", novel.chapters.len()), p))
        .child(pill(&format!("{} words", novel.words()), p));

    let resume_label = if progress.is_some() {
        format!("Continue · Chapter {}", chapter + 1)
    } else {
        "Start reading".into()
    };
    let hero = if p.mobile {
        col()
            .w_full()
            .padding(18.0)
            .gap(12.0)
            .radius(18.0)
            .fill(p.t.card)
            .border(1.0, p.t.card_border)
            .shadow(1.0, 4.0, p.t.shadow_soft)
            .child(
                row()
                    .w_full()
                    .gap(14.0)
                    .center_y()
                    .child(cover(novel, p, 92.0, 128.0))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(5.0)
                            .child(
                                text(novel.genre.to_uppercase())
                                    .font(TextStyle::new(9.5, 700.0))
                                    .color(p.accent),
                            )
                            .child(
                                text(novel.title)
                                    .font(title_font(23.0))
                                    .color(p.t.text)
                                    .max_lines(3),
                            )
                            .child(
                                text(format!("by {}", novel.author))
                                    .font(TextStyle::new(12.0, 450.0))
                                    .color(p.t.text_secondary)
                                    .truncate(),
                            )
                            .child(meta),
                    ),
            )
            .child(
                text(novel.blurb)
                    .font(TextStyle::new(13.0, 400.0).lh(20.0))
                    .color(p.t.text)
                    .wrap()
                    .w_full(),
            )
            .child(primary_button(
                &resume_label,
                "detail-resume",
                p,
                true,
                move |s: &mut State| s.open_reader(index, chapter),
            ))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(if progress.is_some() {
                        quiet_button(
                            "Start over",
                            "detail-start-over",
                            p,
                            move |s: &mut State| {
                                let id = s.novel().id;
                                s.profile.progress.remove(id);
                                s.persist();
                                s.open_reader(index, 0);
                            },
                        )
                    } else {
                        quiet_button("About this serial", "detail-about", p, |_s: &mut State| {})
                    })
                    .child(
                        text(if progress.is_some() {
                            format!("{pct}% read · {}", novel.updated)
                        } else {
                            novel.updated.to_string()
                        })
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .max_lines(2),
                    ),
            )
    } else {
        row()
            .w_full()
            .padding(24.0)
            .gap(26.0)
            .radius(18.0)
            .fill(p.t.card)
            .border(1.0, p.t.card_border)
            .shadow(1.0, 4.0, p.t.shadow_soft)
            .child(cover(novel, p, 150.0, 208.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(10.0)
                    .justify_center()
                    .child(
                        text(novel.title)
                            .font(title_font(30.0))
                            .color(p.t.text)
                            .wrap()
                            .w_full(),
                    )
                    .child(
                        text(format!("by {}", novel.author))
                            .font(TextStyle::new(14.0, 450.0))
                            .color(p.t.text_secondary),
                    )
                    .child(meta)
                    .child(el().h(4.0))
                    .child(
                        text(novel.blurb)
                            .font(TextStyle::new(14.0, 400.0).lh(22.0))
                            .color(p.t.text)
                            .wrap()
                            .w_full(),
                    )
                    .child(el().h(6.0))
                    .child(
                        row()
                            .gap(10.0)
                            .center_y()
                            .child(primary_button_sized(
                                &resume_label,
                                "detail-resume",
                                p,
                                210.0,
                                move |s: &mut State| s.open_reader(index, chapter),
                            ))
                            .child(if progress.is_some() {
                                quiet_button(
                                    "Start over",
                                    "detail-start-over",
                                    p,
                                    move |s: &mut State| {
                                        let id = s.novel().id;
                                        s.profile.progress.remove(id);
                                        s.persist();
                                        s.open_reader(index, 0);
                                    },
                                )
                            } else {
                                quiet_button(
                                    "About this serial",
                                    "detail-about",
                                    p,
                                    |_s: &mut State| {},
                                )
                            })
                            .child(if progress.is_some() {
                                text(format!("{pct}% read · {}", novel.updated))
                                    .font(TextStyle::new(11.0, 400.0))
                                    .color(p.t.text_secondary)
                            } else {
                                text(novel.updated)
                                    .font(TextStyle::new(11.0, 400.0))
                                    .color(p.t.text_secondary)
                            }),
                    ),
            )
    };

    let mut chapters = col().w_full().gap(4.0);
    for (i, ch) in novel.chapters.iter().enumerate() {
        let read = progress.is_some_and(|x| i < x.chapter || (i == x.chapter && x.offset > 0.0));
        let current = progress.is_some_and(|x| i == x.chapter);
        let minutes = novel.minutes(i);
        chapters = chapters.child(
            row()
                .key(format!("chapter-{i}"))
                .role("button")
                .label(format!("Chapter {}: {}", i + 1, ch.title))
                .w_full()
                .min_h(52.0)
                .padding(12.0)
                .gap(14.0)
                .center_y()
                .radius(radius::MD)
                .fill(if current {
                    p.t.control_track
                } else {
                    p.t.card.alpha(0.0)
                })
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_reader(index, i))
                .child(
                    el().size(28.0, 28.0)
                        .radius(14.0)
                        .fill(if read { p.accent } else { p.t.control_track })
                        .center()
                        .child(
                            text(format!("{}", i + 1))
                                .font(TextStyle::new(11.0, 650.0))
                                .color(if read {
                                    p.accent_text
                                } else {
                                    p.t.text_secondary
                                }),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(ch.title)
                                .font(TextStyle::new(13.5, 550.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{minutes} min read · {} words",
                                novel.chapter_words(i)
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary),
                        ),
                )
                .child(if current {
                    text("Reading now")
                        .font(TextStyle::new(10.5, 600.0))
                        .color(p.accent)
                } else if read {
                    text("Read")
                        .font(TextStyle::new(10.5, 500.0))
                        .color(p.t.text_secondary)
                } else {
                    text("").font(TextStyle::new(10.5, 400.0))
                }),
        );
    }

    let content = col().w_full().gap(24.0).child(hero).child(
        col()
            .w_full()
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .mb(4.0)
                    .child(
                        text("Chapters")
                            .font(TextStyle::new(16.0, 650.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(novel.updated)
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary),
                    ),
            )
            .child(chapters),
    );
    scroll_page_pad(
        "detail-scroll",
        content,
        &s.scroll,
        if p.mobile { 16.0 } else { 28.0 },
    )
}
