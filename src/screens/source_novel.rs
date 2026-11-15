use crate::prelude::*;
use crate::ui::*;

pub(crate) fn source_novel(s: &State, p: Paint) -> El {
    let Some(novel) = s.source.novel.as_ref() else {
        return empty_source(p, "Open a story from a source first.");
    };
    let mut content = col().w_full().gap(18.0);
    if let Some(error) = &s.source.error {
        content = content.child(error_banner(error, p));
    }
    if let Some(notice) = &s.notice {
        content = content.child(notice_banner(notice, p));
    }
    let key = novel.key.clone();
    let in_library = s
        .profile
        .source_refs
        .get(&key)
        .is_some_and(|r| r.in_library);
    let mut meta = row().gap(8.0).flex_wrap();
    if let Some(genres) = &novel.meta.genres {
        meta = meta.child(pill(genres, p));
    }
    if let Some(status) = &novel.meta.status {
        meta = meta.child(pill(status, p));
    }
    meta = meta.child(pill(&format!("{} chapters", novel.chapters.len()), p));
    if novel.total_pages > 1 {
        meta = meta.child(pill(&format!("{} pages", novel.total_pages), p));
    }
    if in_library {
        meta = meta.child(pill("In library", p));
    }
    let summary = novel.meta.summary.clone().unwrap_or_default();
    let author = novel
        .meta
        .author
        .clone()
        .unwrap_or_else(|| "Unknown author".into());
    let start_label = if s.profile.progress.contains_key(&novel.key) {
        "Continue reading"
    } else {
        "Start reading"
    };
    let start_chapter = s.profile.progress.get(&novel.key).map_or(0, |p| p.chapter);
    if p.mobile {
        content = content.child(
            col()
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .radius(16.0)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .child(
                    row()
                        .w_full()
                        .gap(14.0)
                        .center_y()
                        .child(book_cover(
                            &novel.meta.name,
                            novel.meta.cover.as_deref(),
                            &novel.plugin_id,
                            s,
                            p,
                            88.0,
                            122.0,
                        ))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(5.0)
                                .child(
                                    text(novel.meta.name.clone())
                                        .font(title_font(21.0))
                                        .color(p.t.text)
                                        .max_lines(3),
                                )
                                .child(
                                    text(author)
                                        .font(TextStyle::new(12.0, 450.0))
                                        .color(p.t.text_secondary)
                                        .truncate(),
                                )
                                .child(meta),
                        ),
                )
                .child(
                    text(summary)
                        .font(TextStyle::new(13.0, 400.0).lh(20.0))
                        .color(p.t.text)
                        .wrap()
                        .w_full(),
                )
                .child(if in_library {
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(primary_button(
                            start_label,
                            "source-start",
                            p,
                            true,
                            move |s: &mut State| s.open_source_chapter(start_chapter),
                        ))
                        .child({
                            let key = key.clone();
                            quiet_button(
                                "Remove from library",
                                "source-remove",
                                p,
                                move |s: &mut State| s.set_source_novel_membership(&key, false),
                            )
                        })
                } else {
                    col()
                        .w_full()
                        .gap(8.0)
                        .child({
                            let key = key.clone();
                            primary_button(
                                "Add to library",
                                "source-add",
                                p,
                                true,
                                move |s: &mut State| s.set_source_novel_membership(&key, true),
                            )
                        })
                        .child(quiet_button(
                            start_label,
                            "source-start",
                            p,
                            move |s: &mut State| s.open_source_chapter(start_chapter),
                        ))
                })
                .child(if s.source.loading {
                    text("Loading…")
                        .font(TextStyle::new(11.0, 500.0))
                        .color(p.accent)
                } else {
                    text("").font(TextStyle::new(11.0, 400.0))
                }),
        );
    } else {
        content = content.child(
            row()
                .w_full()
                .padding(20.0)
                .gap(20.0)
                .radius(16.0)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .child(book_cover(
                    &novel.meta.name,
                    novel.meta.cover.as_deref(),
                    &novel.plugin_id,
                    s,
                    p,
                    96.0,
                    132.0,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(7.0)
                        .justify_center()
                        .child(
                            text(novel.meta.name.clone())
                                .font(title_font(25.0))
                                .color(p.t.text)
                                .wrap()
                                .w_full(),
                        )
                        .child(
                            text(author)
                                .font(TextStyle::new(12.5, 450.0))
                                .color(p.t.text_secondary),
                        )
                        .child(meta)
                        .child(
                            text(summary)
                                .font(TextStyle::new(13.0, 400.0).lh(19.0))
                                .color(p.t.text)
                                .wrap()
                                .w_full(),
                        )
                        .child(
                            row()
                                .gap(8.0)
                                .center_y()
                                .child(if in_library {
                                    primary_button_sized(
                                        start_label,
                                        "source-start",
                                        p,
                                        150.0,
                                        move |s: &mut State| s.open_source_chapter(start_chapter),
                                    )
                                } else {
                                    let key = key.clone();
                                    primary_button_sized(
                                        "Add to library",
                                        "source-add",
                                        p,
                                        150.0,
                                        move |s: &mut State| {
                                            s.set_source_novel_membership(&key, true)
                                        },
                                    )
                                })
                                .child(if in_library {
                                    let key = key.clone();
                                    quiet_button(
                                        "Remove from library",
                                        "source-remove",
                                        p,
                                        move |s: &mut State| {
                                            s.set_source_novel_membership(&key, false)
                                        },
                                    )
                                } else {
                                    quiet_button(
                                        start_label,
                                        "source-start",
                                        p,
                                        move |s: &mut State| s.open_source_chapter(start_chapter),
                                    )
                                })
                                .child(if s.source.loading {
                                    text("Loading…")
                                        .font(TextStyle::new(11.0, 500.0))
                                        .color(p.accent)
                                } else {
                                    text("").font(TextStyle::new(11.0, 400.0))
                                }),
                        ),
                ),
        );
    }
    if novel.total_pages > 1 {
        content = content.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(quiet_button(
                    "Previous page",
                    "novel-prev-page",
                    p,
                    |s: &mut State| s.source_prev_page(),
                ))
                .child(
                    text(format!(
                        "Chapter page {} of {}",
                        s.source.page, novel.total_pages
                    ))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(p.t.text_secondary),
                )
                .child(quiet_button(
                    "Next page",
                    "novel-next-page",
                    p,
                    |s: &mut State| s.source_next_page(),
                )),
        );
    }
    let read_chapters = s
        .profile
        .source_refs
        .get(&novel.key)
        .map(|reference| reference.read_chapters.clone())
        .unwrap_or_default();
    let unread = novel
        .chapters
        .len()
        .saturating_sub(read_chapters.len().min(novel.chapters.len()));
    let query = s.source.chapter_query.text.trim().to_lowercase();
    let matching = novel
        .chapters
        .iter()
        .enumerate()
        .filter(|(_, chapter)| query.is_empty() || chapter.name.to_lowercase().contains(&query))
        .collect::<Vec<_>>();
    let matching_len = matching.len();
    let mut chapters = col().w_full().gap(3.0);
    for (i, chapter) in matching {
        let reading = s
            .profile
            .progress
            .get(&novel.key)
            .is_some_and(|p| p.chapter == i);
        let read = read_chapters.contains(&i);
        chapters = chapters.child(
            row()
                .key(format!("source-chapter-{i}"))
                .role("button")
                .label(chapter.name.clone())
                .w_full()
                .min_h(44.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::SM)
                .fill(if reading {
                    p.t.control_track
                } else {
                    p.t.card.alpha(0.0)
                })
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source_chapter(i))
                .child(
                    text(format!("{}", i + 1))
                        .font(TextStyle::new(11.0, 600.0))
                        .color(p.t.text_secondary)
                        .w(24.0),
                )
                .child(
                    text(chapter.name.clone())
                        .font(TextStyle::new(12.5, 500.0))
                        .color(p.t.text)
                        .truncate()
                        .grow(1.0),
                )
                .child(if reading {
                    text("Reading now")
                        .font(TextStyle::new(10.0, 600.0))
                        .color(p.accent)
                } else if read {
                    row()
                        .key(format!("source-read-{i}"))
                        .gap(4.0)
                        .center_y()
                        .child(glyph(&CHECK, 11.0, p.t.text_secondary))
                        .child(
                            text("Read")
                                .font(TextStyle::new(10.0, 500.0))
                                .color(p.t.text_secondary),
                        )
                } else {
                    el().size(7.0, 7.0).radius(3.5).fill(p.accent.alpha(0.85))
                }),
        );
    }
    let chapter_search = text_input(&s.source.chapter_query, TextStyle::new(13.0, 400.0))
        .key("chapter-search")
        .single_line()
        .w_full()
        .h(42.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("Search chapters", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.source.chapter_query);
    let mut chapter_header = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            text("Chapters")
                .font(TextStyle::new(if p.mobile { 16.0 } else { 15.0 }, 650.0))
                .color(p.t.text),
        )
        .child(
            text(format!(
                "{} of {} chapters",
                matching_len,
                novel.chapters.len()
            ))
            .font(TextStyle::new(11.0, 450.0))
            .color(p.t.text_secondary),
        );
    if unread > 0 {
        chapter_header = chapter_header.child(quiet_button(
            "Mark all read",
            "source-mark-all-read",
            p,
            |s: &mut State| s.mark_all_chapters_read(),
        ));
    }
    content = content.child(chapter_search);
    content = content.child(chapter_header);
    content = content.child(chapters);
    scroll_page_pad(
        "source-novel-scroll",
        content,
        &s.scroll,
        if p.mobile { 16.0 } else { 28.0 },
    )
}
