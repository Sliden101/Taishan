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
    let reading_state = s.reading_with(&novel.key, novel.chapters.len());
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
    let start_label = if reading_state.started() {
        "Continue reading"
    } else {
        "Start reading"
    };
    let start_chapter = reading_state.place().map_or(0, |place| place.chapter());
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
                .child(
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
                        .child(if in_library {
                            let key = key.clone();
                            quiet_button(
                                "Remove from library",
                                "source-remove",
                                p,
                                move |s: &mut State| s.set_source_novel_membership(&key, false),
                            )
                        } else {
                            let key = key.clone();
                            quiet_button("Add to library", "source-add", p, move |s: &mut State| {
                                s.set_source_novel_membership(&key, true)
                            })
                        }),
                )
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
                                .child(primary_button_sized(
                                    start_label,
                                    "source-start",
                                    p,
                                    150.0,
                                    move |s: &mut State| s.open_source_chapter(start_chapter),
                                ))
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
                                    let key = key.clone();
                                    quiet_button(
                                        "Add to library",
                                        "source-add",
                                        p,
                                        move |s: &mut State| {
                                            s.set_source_novel_membership(&key, true)
                                        },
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
        let page = s.source.page.max(1);
        let can_prev = !s.source.loading && page > 1;
        let can_next = !s.source.loading && page < novel.total_pages.max(1);
        content = content.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(chapter_nav_button(
                    "Previous page",
                    &CHEVRON_LEFT,
                    "novel-prev-page",
                    p,
                    can_prev,
                    |s: &mut State| {
                        s.mark_all_confirm = false;
                        s.source_prev_page();
                    },
                ))
                .child(
                    text(format!("Page {page} of {}", novel.total_pages.max(1)))
                        .font(TextStyle::new(11.0, 500.0))
                        .color(p.t.text_secondary),
                )
                .child(chapter_nav_button(
                    "Next page",
                    &CHEVRON_RIGHT,
                    "novel-next-page",
                    p,
                    can_next,
                    |s: &mut State| {
                        s.mark_all_confirm = false;
                        s.source_next_page();
                    },
                )),
        );
    }
    let unread = reading_state.unread();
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
        let is_current = reading_state.is_current(i);
        let read = reading_state.is_read(i);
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
                .fill(if is_current {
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
                .child(if is_current {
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
                    row().key(format!("source-unread-{i}")).center_y().child(
                        text("Unread")
                            .font(TextStyle::new(10.0, 500.0))
                            .color(p.accent),
                    )
                }),
        );
    }
    if !query.is_empty() && matching_len == 0 {
        chapters = chapters.child(
            col()
                .w_full()
                .padding(20.0)
                .gap(10.0)
                .center()
                .child(
                    text("No chapters match that search")
                        .font(TextStyle::new(12.0, 450.0))
                        .color(p.t.text_secondary),
                )
                .child(quiet_button(
                    "Clear search",
                    "chapter-search-clear",
                    p,
                    |s: &mut State| s.source.chapter_query.clear(),
                )),
        );
    }
    let chapter_search = text_input(&s.source.chapter_query, TextStyle::new(13.0, 400.0))
        .key("chapter-search")
        .single_line()
        .w_full()
        .h(44.0)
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
        .flex_wrap()
        .gap(8.0)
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
        chapter_header = chapter_header.child(if s.mark_all_confirm {
            row()
                .gap(8.0)
                .center_y()
                .child(quiet_button(
                    "Cancel",
                    "source-mark-all-cancel",
                    p,
                    |s: &mut State| s.mark_all_confirm = false,
                ))
                .child(
                    primary_button_sized(
                        "Confirm",
                        "source-mark-all-confirm",
                        p,
                        96.0,
                        |s: &mut State| {
                            s.mark_all_chapters_read();
                            s.mark_all_confirm = false;
                        },
                    )
                    .label("Confirm mark all read"),
                )
        } else {
            row().child(quiet_button(
                "Mark all read",
                "source-mark-all-read",
                p,
                |s: &mut State| s.mark_all_confirm = true,
            ))
        });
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
