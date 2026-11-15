use crate::prelude::*;
use crate::store::{LibraryFilter, LibrarySort, LibraryView, SourceRef};
use crate::ui::*;

pub(crate) fn library(s: &State, p: Paint) -> El {
    let query_active = !s.library_query.text.trim().is_empty();
    let members = filtered_members(s);
    let mut content = col()
        .w_full()
        .gap(if p.mobile { 18.0 } else { 22.0 })
        .child(library_search(s, p))
        .child(library_controls(s, p));
    if let Some(notice) = &s.notice {
        content = content.child(notice_banner(notice, p));
    }
    if let Some(rail) = continue_reading(s, p) {
        if !query_active && s.profile.library_filter == LibraryFilter::All {
            content = content.child(rail);
        }
    }
    if members.is_empty() && !query_active {
        content = content.child(empty_library(p));
    } else {
        content = content.child(shelf(s, p, &members));
    }
    content = content.child(library_sources(s, p));
    content = content.child(sync_strip(s, p));
    scroll_page_pad(
        "library-scroll",
        content,
        &s.scroll,
        if p.mobile { 16.0 } else { 28.0 },
    )
}

fn filtered_members(s: &State) -> Vec<&SourceRef> {
    let query = s.library_query.text.trim().to_lowercase();
    let mut refs = s
        .profile
        .source_refs
        .values()
        .filter(|reference| reference.in_library)
        .filter(|reference| {
            query.is_empty()
                || reference.title.to_lowercase().contains(&query)
                || reference
                    .author
                    .as_deref()
                    .is_some_and(|author| author.to_lowercase().contains(&query))
        })
        .filter(|reference| match s.profile.library_filter {
            LibraryFilter::All => true,
            LibraryFilter::Unread => unread_count(s, reference) > 0,
            LibraryFilter::Reading => s
                .profile
                .progress
                .get(&reference.key)
                .is_some_and(|progress| unread_count(s, reference) > 0 && progress.offset < 0.995),
            LibraryFilter::Finished => s
                .profile
                .progress
                .get(&reference.key)
                .is_some_and(|_| unread_count(s, reference) == 0),
        })
        .collect::<Vec<_>>();
    refs.sort_by(|a, b| match s.profile.library_sort {
        LibrarySort::Added => b
            .added_at
            .cmp(&a.added_at)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        LibrarySort::Title => a
            .title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| b.added_at.cmp(&a.added_at)),
        LibrarySort::Unread => unread_count(s, b)
            .cmp(&unread_count(s, a))
            .then_with(|| b.added_at.cmp(&a.added_at)),
    });
    refs
}

fn chapter_total(reference: &SourceRef) -> usize {
    reference.chapters.len().max(reference.chapter_count).max(1)
}

fn unread_count(s: &State, reference: &SourceRef) -> usize {
    let total = chapter_total(reference);
    if !reference.read_chapters.is_empty() {
        return total.saturating_sub(reference.read_chapters.len().min(total));
    }
    // Profiles written before per-chapter read state fall back to the last progress row.
    s.profile
        .progress
        .get(&reference.key)
        .map_or(total, |progress| {
            total.saturating_sub(progress.chapter.min(total.saturating_sub(1)))
        })
}

fn library_controls(s: &State, p: Paint) -> El {
    let mut bar = row().w_full().flex_wrap().gap(8.0).center_y();
    bar = bar
        .child(library_view_button(
            "Grid",
            &GRID,
            s.profile.library_view == LibraryView::Grid,
            "library-view-grid",
            p,
            |s: &mut State| {
                s.profile.library_view = LibraryView::Grid;
                s.persist();
            },
        ))
        .child(library_view_button(
            "List",
            &LIST,
            s.profile.library_view == LibraryView::List,
            "library-view-list",
            p,
            |s: &mut State| {
                s.profile.library_view = LibraryView::List;
                s.persist();
            },
        ));
    let sort = match s.profile.library_sort {
        LibrarySort::Added => "Recent",
        LibrarySort::Title => "Title",
        LibrarySort::Unread => "Unread",
    };
    let filter = match s.profile.library_filter {
        LibraryFilter::All => "All stories",
        LibraryFilter::Unread => "Unread",
        LibraryFilter::Reading => "Reading",
        LibraryFilter::Finished => "Finished",
    };
    bar.child(
        quiet_button(
            &format!("Sort: {sort}"),
            "library-sort",
            p,
            |s: &mut State| {
                s.profile.library_sort = match s.profile.library_sort {
                    LibrarySort::Added => LibrarySort::Title,
                    LibrarySort::Title => LibrarySort::Unread,
                    LibrarySort::Unread => LibrarySort::Added,
                };
                s.persist();
            },
        )
        .label(format!("Sort by {sort}; press to change")),
    )
    .child(
        quiet_button(
            &format!("Filter: {filter}"),
            "library-filter",
            p,
            |s: &mut State| {
                s.profile.library_filter = match s.profile.library_filter {
                    LibraryFilter::All => LibraryFilter::Unread,
                    LibraryFilter::Unread => LibraryFilter::Reading,
                    LibraryFilter::Reading => LibraryFilter::Finished,
                    LibraryFilter::Finished => LibraryFilter::All,
                };
                s.persist();
            },
        )
        .label(format!("Filter: {filter}; press to change")),
    )
}

fn library_view_button(
    label: &str,
    icon: &'static rune::Icon,
    selected: bool,
    key: &str,
    p: Paint,
    on: fn(&mut State),
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(34.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(radius::SM)
        .fill(if selected {
            p.t.control_track
        } else {
            p.t.control_track.alpha(0.0)
        })
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(glyph(
            icon,
            14.0,
            if selected {
                p.t.text
            } else {
                p.t.text_secondary
            },
        ))
        .child(
            text(label)
                .font(TextStyle::new(11.5, if selected { 600.0 } else { 450.0 }))
                .color(if selected {
                    p.t.text
                } else {
                    p.t.text_secondary
                }),
        )
}

fn continue_reading(s: &State, p: Paint) -> Option<El> {
    let (reference, progress) = s
        .profile
        .source_refs
        .values()
        .filter(|reference| reference.in_library)
        .filter_map(|reference| {
            s.profile
                .progress
                .get(&reference.key)
                .filter(|_| unread_count(s, reference) > 0)
                .map(|progress| (reference, progress))
        })
        .max_by_key(|(_, progress)| progress.updated_at)?;
    let total = chapter_total(reference);
    let key = reference.key.clone();
    let chapter = progress.chapter.min(total.saturating_sub(1)) + 1;
    let card = row()
        .key("library-continue")
        .role("button")
        .label(format!("Continue reading {}", reference.title))
        .w_full()
        .padding(12.0)
        .gap(12.0)
        .center_y()
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.continue_source_ref(&key))
        .child(book_cover(
            &reference.title,
            reference.cover.as_deref(),
            &reference.plugin_id,
            s,
            p,
            44.0,
            62.0,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text("Continue reading")
                        .font(TextStyle::new(10.5, 650.0))
                        .color(p.accent),
                )
                .child(
                    text(reference.title.clone())
                        .font(TextStyle::new(14.0, 650.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "Chapter {chapter} of {total} · {:.0}%",
                        (progress.chapter as f32 + progress.offset).min(total as f32)
                            / total as f32
                            * 100.0
                    ))
                    .font(TextStyle::new(10.5, 400.0))
                    .color(p.t.text_secondary)
                    .truncate(),
                ),
        )
        .child(
            el().size(30.0, 30.0)
                .radius(15.0)
                .fill(p.accent.alpha(0.14))
                .center()
                .child(glyph(&CHEVRON_RIGHT, 15.0, p.accent)),
        );
    Some(card)
}

fn empty_library(p: Paint) -> El {
    col()
        .key("library-empty")
        .w_full()
        .padding(24.0)
        .gap(8.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text("Your library is empty")
                .font(TextStyle::new(16.0, 650.0))
                .color(p.t.text),
        )
        .child(
            text("Browse sources, open a story, then add it to your shelf.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary)
                .wrap()
                .w_full(),
        )
        .child(
            primary_button(
                "Browse sources",
                "library-empty-browse",
                p,
                true,
                |s: &mut State| s.screen = Screen::Discover,
            )
            .w(178.0),
        )
}

fn library_search(s: &State, p: Paint) -> El {
    let clear = !s.library_query.text.is_empty();
    row()
        .w_full()
        .h(46.0)
        .px(12.0)
        .gap(9.0)
        .center_y()
        .radius(radius::LG)
        .fill(p.t.control_track)
        .child(glyph(&SEARCH, 17.0, p.t.text_secondary))
        .child(
            text_input(&s.library_query, TextStyle::new(14.0, 400.0))
                .key("library-search")
                .single_line()
                .grow(1.0)
                .h(42.0)
                .padding(10.0)
                .fill(p.t.control_track.alpha(0.0))
                .color(p.t.text)
                .placeholder("Search Library", p.t.text_secondary)
                .on_edit(|s: &mut State| &mut s.library_query),
        )
        .child(if clear {
            el().key("library-search-clear")
                .role("button")
                .label("Clear search")
                .size(24.0, 24.0)
                .center()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut State| s.library_query.clear())
                .child(glyph(&CLOSE, 15.0, p.t.text_secondary))
        } else {
            el().size(0.0, 0.0)
        })
}

fn sync_strip(s: &State, p: Paint) -> El {
    row()
        .w_full()
        .padding(13.0)
        .radius(radius::LG)
        .fill(p.t.control_track)
        .gap(10.0)
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .child(
                    text(if s.profile.signed_in() {
                        s.sync_label()
                    } else {
                        "Kept on this device".into()
                    })
                    .font(TextStyle::new(11.5, 600.0))
                    .color(p.t.text),
                )
                .child(
                    text(if s.profile.signed_in() {
                        "Your shelf and place follow you."
                    } else {
                        "Sign in to read across devices."
                    })
                    .font(TextStyle::new(10.5, 400.0))
                    .color(p.t.text_secondary)
                    .max_lines(2),
                ),
        )
        .child(if s.profile.signed_in() {
            quiet_button("Sync", "library-sync", p, |s: &mut State| s.request_sync())
        } else {
            quiet_button("Sign in", "library-signin", p, |s: &mut State| {
                s.screen = Screen::Auth
            })
        })
}

fn shelf(s: &State, p: Paint, refs: &[&SourceRef]) -> El {
    let gap = if p.mobile { 12.0 } else { 16.0 };
    let available = if p.mobile {
        (p.width - 32.0).max(240.0)
    } else {
        (p.width - 304.0).max(300.0)
    };
    let cols = if p.mobile {
        if p.width >= 600.0 { 4 } else { 3 }
    } else {
        ((available / 168.0).floor() as usize).clamp(3, 8)
    };
    let tile_w = ((available - gap * (cols - 1) as f32) / cols as f32).max(96.0);
    let mut body = if s.profile.library_view == LibraryView::List {
        let mut rows = col().w_full().gap(8.0);
        for reference in refs {
            rows = rows.child(source_book_row(s, p, reference));
        }
        rows
    } else {
        let mut grid = col().w_full().gap(if p.mobile { 16.0 } else { 22.0 });
        for chunk in refs.chunks(cols) {
            let mut line = row().w_full().gap(gap).items_start();
            for reference in chunk {
                line = line.child(source_book_tile(s, p, reference, tile_w));
            }
            for _ in chunk.len()..cols {
                line = line.child(el().w(tile_w).h(0.0));
            }
            grid = grid.child(line);
        }
        grid
    };
    if refs.is_empty() {
        body = body.child(empty_state(
            p,
            "No stories match that search",
            "Try a title or author on your shelf.",
        ));
    }
    col()
        .w_full()
        .gap(if p.mobile { 10.0 } else { 12.0 })
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text(if s.library_query.text.trim().is_empty() {
                        "On your shelf"
                    } else {
                        "Search results"
                    })
                    .font(TextStyle::new(if p.mobile { 16.0 } else { 17.0 }, 650.0))
                    .color(p.t.text),
                )
                .child(
                    text(format!(
                        "{} {}",
                        refs.len(),
                        if refs.len() == 1 { "story" } else { "stories" }
                    ))
                    .key("library-count")
                    .font(TextStyle::new(10.5, 450.0))
                    .color(p.t.text_secondary),
                ),
        )
        .child(body)
}

fn source_book_tile(s: &State, p: Paint, reference: &SourceRef, width: f32) -> El {
    let key = reference.key.clone();
    let unread = unread_count(s, reference);
    let cover_h = width * 1.42;
    let small = width < 130.0;
    let mut cover = book_cover(
        &reference.title,
        reference.cover.as_deref(),
        &reference.plugin_id,
        s,
        p,
        width,
        cover_h,
    );
    if unread > 0 {
        let badge = if unread > 99 {
            "99+".to_string()
        } else {
            unread.to_string()
        };
        cover = cover.child(
            el().key(format!("library-unread-{key}-{unread}"))
                .absolute(5.0, 5.0)
                .h(19.0)
                .min_w(21.0)
                .px(4.0)
                .center()
                .radius(4.0)
                .fill(oklch(if p.dark { 0.66 } else { 0.58 }, 0.16, 252.0))
                .child(
                    text(badge)
                        .font(TextStyle::new(10.5, 700.0))
                        .color(oklcha(1.0, 0.0, 0.0, 0.98)),
                ),
        );
    }
    col()
        .key(format!("library-book-{key}"))
        .role("button")
        .label(format!(
            "{} by {}",
            reference.title,
            reference.author.as_deref().unwrap_or("Unknown author")
        ))
        .w(width)
        .gap(6.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.open_source_ref(&key))
        .child(cover)
        .child(
            text(reference.title.clone())
                .font(
                    TextStyle::new(if small { 12.0 } else { 13.5 }, 600.0).lh(if small {
                        15.5
                    } else {
                        17.5
                    }),
                )
                .color(p.t.text)
                .max_lines(2)
                .w_full(),
        )
}

fn source_book_row(s: &State, p: Paint, reference: &SourceRef) -> El {
    let key = reference.key.clone();
    let total = chapter_total(reference);
    let unread = unread_count(s, reference);
    let progress = s.profile.progress.get(&key);
    let detail = match progress {
        Some(progress) => format!(
            "Chapter {} of {} · {}%",
            (progress.chapter.min(total.saturating_sub(1)) + 1),
            total,
            ((progress.chapter as f32 + progress.offset).min(total as f32) / total as f32 * 100.0)
                .round()
        ),
        None => format!("{total} chapters · Not started"),
    };
    row()
        .key(format!("library-book-{key}"))
        .role("button")
        .label(format!(
            "{} by {}",
            reference.title,
            reference.author.as_deref().unwrap_or("Unknown author")
        ))
        .w_full()
        .padding(10.0)
        .gap(12.0)
        .center_y()
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.open_source_ref(&key))
        .child(book_cover(
            &reference.title,
            reference.cover.as_deref(),
            &reference.plugin_id,
            s,
            p,
            44.0,
            62.0,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(reference.title.clone())
                        .font(TextStyle::new(14.0, 650.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(
                        reference
                            .author
                            .clone()
                            .unwrap_or_else(|| "Unknown author".into()),
                    )
                    .font(TextStyle::new(11.0, 450.0))
                    .color(p.t.text_secondary)
                    .truncate(),
                )
                .child(
                    text(detail)
                        .font(TextStyle::new(10.5, 450.0))
                        .color(if unread > 0 {
                            p.accent
                        } else {
                            p.t.text_secondary
                        })
                        .truncate(),
                ),
        )
        .child(
            text(if unread > 99 {
                "99+".to_string()
            } else if unread > 0 {
                unread.to_string()
            } else {
                "Read".into()
            })
            .font(TextStyle::new(10.5, 650.0))
            .color(if unread > 0 {
                oklcha(1.0, 0.0, 0.0, 0.98)
            } else {
                p.t.text_secondary
            })
            .padding(6.0)
            .radius(5.0)
            .fill(if unread > 0 {
                oklch(if p.dark { 0.66 } else { 0.58 }, 0.16, 252.0)
            } else {
                p.t.control_track
            }),
        )
}

fn empty_state(p: Paint, title: &str, body: &str) -> El {
    col()
        .key("library-no-results")
        .w_full()
        .padding(24.0)
        .gap(5.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text(title)
                .font(TextStyle::new(14.0, 650.0))
                .color(p.t.text),
        )
        .child(
            text(body)
                .font(TextStyle::new(11.5, 400.0))
                .color(p.t.text_secondary),
        )
}

pub(crate) fn library_sources(s: &State, p: Paint) -> El {
    let has_plugins = !s.profile.plugins.is_empty();
    let card_w = if p.mobile {
        ((p.width - 32.0 - 12.0) / 2.0).max(140.0)
    } else {
        250.0
    };
    let card_h = if p.mobile { 142.0 } else { 156.0 };
    let mut cards = row().w_full().flex_wrap().gap(12.0);
    for plugin in &s.profile.plugins {
        let id = plugin.id.clone();
        let open = plugin.clone();
        cards = cards.child(
            col()
                .key(format!("library-source-{id}"))
                .role("button")
                .label(format!("Browse {}", plugin.name))
                .w(card_w)
                .h(card_h)
                .padding(16.0)
                .gap(10.0)
                .radius(radius::LG)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source(open.clone()))
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(source_cover(&plugin.name, p, 40.0, 46.0))
                        .child(
                            el().size(26.0, 26.0)
                                .radius(13.0)
                                .fill(p.accent.alpha(0.14))
                                .center()
                                .child(glyph(&PLUS, 16.0, p.accent)),
                        ),
                )
                .child(el().grow(1.0))
                .child(
                    text(plugin.name.clone())
                        .font(TextStyle::new(if p.mobile { 13.5 } else { 15.0 }, 650.0))
                        .color(p.t.text)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text("Browse catalogue")
                        .font(TextStyle::new(11.5, 600.0))
                        .color(p.accent),
                ),
        );
    }
    let find = if p.mobile && !has_plugins {
        row()
            .key("library-find-sources")
            .role("button")
            .label("Find sources")
            .w(p.width - 32.0)
            .h(96.0)
            .padding(14.0)
            .gap(12.0)
            .center_y()
            .radius(radius::LG)
            .fill(p.t.control_track)
            .border(1.0, p.t.card_border)
            .hover(p.t.hover)
            .press(p.t.press)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(|s: &mut State| s.screen = Screen::Discover)
            .child(
                el().size(44.0, 44.0)
                    .radius(10.0)
                    .fill(p.t.card)
                    .border(1.0, p.t.card_border)
                    .center()
                    .child(glyph(&PLUS, 20.0, p.t.text_secondary)),
            )
            .child(
                col()
                    .grow(1.0)
                    .gap(3.0)
                    .child(
                        text("Find sources")
                            .font(TextStyle::new(14.0, 650.0))
                            .color(p.t.text),
                    )
                    .child(
                        text("Add a repository, then install a source.")
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary)
                            .max_lines(2),
                    ),
            )
    } else {
        col()
            .key("library-find-sources")
            .role("button")
            .label("Find sources")
            .w(card_w)
            .h(card_h)
            .padding(14.0)
            .gap(8.0)
            .radius(radius::LG)
            .fill(p.t.control_track)
            .border(1.0, p.t.card_border)
            .hover(p.t.hover)
            .press(p.t.press)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(|s: &mut State| s.screen = Screen::Discover)
            .child(
                el().size(40.0, 46.0)
                    .radius(8.0)
                    .fill(p.t.card)
                    .border(1.0, p.t.card_border)
                    .center()
                    .child(glyph(&PLUS, 20.0, p.t.text_secondary)),
            )
            .child(el().grow(1.0))
            .child(
                text(if has_plugins {
                    "Find more sources"
                } else {
                    "Find sources"
                })
                .font(TextStyle::new(if p.mobile { 13.5 } else { 15.0 }, 650.0))
                .color(p.t.text)
                .w_full(),
            )
            .child(
                text(if has_plugins {
                    "Add a repository or install a source."
                } else {
                    "Add a repository, then install a source."
                })
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text_secondary)
                .wrap()
                .w_full(),
            )
    };
    cards = cards.child(find);

    col()
        .w_full()
        .gap(12.0)
        .child(
            text(if has_plugins {
                "Add from your sources"
            } else {
                "Add novels from a source"
            })
            .font(TextStyle::new(15.0, 650.0))
            .color(p.t.text),
        )
        .child(cards)
}
