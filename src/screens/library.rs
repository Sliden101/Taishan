use crate::prelude::*;
use crate::ui::*;

pub(crate) fn library(s: &State, p: Paint) -> El {
    if p.mobile {
        mobile_library(s, p)
    } else {
        desktop_library(s, p)
    }
}

fn desktop_library(s: &State, p: Paint) -> El {
    let mut content = col().w_full().gap(26.0);
    if !NOVELS.is_empty() {
        if let Some((index, progress)) = continue_entry(s) {
            content = content.child(continue_card(s, p, index, &progress));
        }
        content = content.child(shelf(s, p));
    }
    if !s.profile.source_refs.is_empty() {
        content = content.child(source_shelf(s, p));
    }
    content = content.child(library_sources(s, p));
    content = content.child(
        row()
            .w_full()
            .padding(14.0)
            .radius(radius::LG)
            .fill(p.t.control_track)
            .gap(12.0)
            .center_y()
            .child(
                col()
                    .gap(2.0)
                    .grow(1.0)
                    .child(
                        text("Your place is kept on this device")
                            .font(TextStyle::new(12.0, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(if s.profile.signed_in() {
                            "Changes sync after every chapter. Reading offline is always fine."
                        } else {
                            "Sign in to carry your shelf and reading position to another device."
                        })
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary),
                    ),
            )
            .child(if s.profile.signed_in() {
                quiet_button("Sync now", "library-sync", p, |s: &mut State| {
                    s.request_sync()
                })
            } else {
                quiet_button("Sign in", "library-signin", p, |s: &mut State| {
                    s.screen = Screen::Auth
                })
            }),
    );
    scroll_page("library-scroll", content, &s.scroll)
}

fn mobile_library(s: &State, p: Paint) -> El {
    let query_active = !s.library_query.text.trim().is_empty();
    let indices = filtered_novels(s);
    let mut content = col().w_full().gap(18.0).child(library_search(s, p));
    if !query_active && let Some((index, progress)) = continue_entry(s) {
        content = content.child(continue_card(s, p, index, &progress));
    }
    if !NOVELS.is_empty() || query_active {
        content = content.child(shelf_mobile(s, p, &indices));
    }
    if !query_active && !s.profile.source_refs.is_empty() {
        content = content.child(source_shelf(s, p));
    }
    content = content.child(library_sources(s, p));
    content = content.child(mobile_sync_strip(s, p));
    scroll_page_pad("library-scroll", content, &s.scroll, 16.0)
}

fn filtered_novels(s: &State) -> Vec<usize> {
    let query = s.library_query.text.trim().to_lowercase();
    NOVELS
        .iter()
        .enumerate()
        .filter(|(_, novel)| {
            query.is_empty()
                || novel.title.to_lowercase().contains(&query)
                || novel.author.to_lowercase().contains(&query)
                || novel.genre.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect()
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
        .child(
            text("⌕")
                .font(TextStyle::new(17.0, 500.0))
                .color(p.t.text_secondary),
        )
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
                .child(
                    text("×")
                        .font(TextStyle::new(16.0, 500.0))
                        .color(p.t.text_secondary),
                )
        } else {
            el().size(0.0, 0.0)
        })
}

fn mobile_sync_strip(s: &State, p: Paint) -> El {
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

fn shelf_mobile(s: &State, p: Paint, indices: &[usize]) -> El {
    let cols = if p.width >= 360.0 { 3 } else { 2 };
    let gap = 12.0;
    let tile_w = ((p.width - 32.0 - gap * (cols - 1) as f32) / cols as f32).max(96.0);
    let mut grid = col().w_full().gap(16.0);
    for chunk in indices.chunks(cols) {
        let mut line = row().w_full().gap(gap).items_start();
        for index in chunk {
            line = line.child(book_tile(s, p, *index, tile_w));
        }
        for _ in chunk.len()..cols {
            line = line.child(el().w(tile_w).h(0.0));
        }
        grid = grid.child(line);
    }
    if indices.is_empty() {
        grid = grid.child(empty_state(
            p,
            "No stories match that search",
            "Try a title, author, or genre.",
        ));
    }
    col()
        .w_full()
        .gap(10.0)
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
                    .font(TextStyle::new(16.0, 650.0))
                    .color(p.t.text),
                )
                .child(
                    text(format!(
                        "{} {}",
                        indices.len(),
                        if indices.len() == 1 {
                            "serial"
                        } else {
                            "serials"
                        }
                    ))
                    .font(TextStyle::new(10.5, 450.0))
                    .color(p.t.text_secondary),
                ),
        )
        .child(grid)
}

fn book_tile(s: &State, p: Paint, index: usize, width: f32) -> El {
    let novel = &NOVELS[index];
    let progress = s.profile.progress.get(novel.id);
    let cover_h = width * 1.36;
    let small = width < 130.0;
    let initials: String = novel
        .title
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect();
    let mut body = col()
        .w(width)
        .gap(6.0)
        .child(
            cover_art(novel, p, width, cover_h).center().child(
                text(initials)
                    .font(TextStyle::new(width * 0.24, 800.0))
                    .color(oklcha(1.0, 0.0, 0.0, 0.5)),
            ),
        )
        .child(
            text(novel.title)
                .font(TextStyle::new(if small { 11.5 } else { 13.0 }, 650.0))
                .color(p.t.text)
                .max_lines(2)
                .w_full(),
        )
        .child(
            text(novel.author)
                .font(TextStyle::new(if small { 9.5 } else { 10.5 }, 400.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    if let Some(progress) = progress {
        let pct = percent(progress, novel);
        body = body.child(
            el().key("tile-track")
                .w_full()
                .h(4.0)
                .radius(2.0)
                .fill(p.t.control_off)
                .child(
                    el().w_frac(pct as f32 / 100.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(p.accent),
                ),
        );
        body = body.child(
            text(format!(
                "Ch. {} · {pct}%",
                progress.chapter.min(novel.chapters.len().saturating_sub(1)) + 1
            ))
            .font(TextStyle::new(9.5, 500.0))
            .color(p.t.text_secondary),
        );
    } else {
        body = body.child(
            text(format!(
                "{} chapters · {}",
                novel.chapters.len(),
                novel.status
            ))
            .font(TextStyle::new(9.5, 500.0))
            .color(p.t.text_secondary)
            .truncate(),
        );
    }
    col()
        .key(format!("book-{}", novel.id))
        .role("button")
        .label(format!("{} by {}", novel.title, novel.author))
        .w(width)
        .gap(0.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.open_detail(index))
        .child(body)
}

fn empty_state(p: Paint, title: &str, body: &str) -> El {
    col()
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
                                .child(text("+").font(TextStyle::new(16.0, 600.0)).color(p.accent)),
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
                    text("Browse catalogue →")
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
                    .child(
                        text("+")
                            .font(TextStyle::new(20.0, 500.0))
                            .color(p.t.text_secondary),
                    ),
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
                    .child(
                        text("+")
                            .font(TextStyle::new(20.0, 500.0))
                            .color(p.t.text_secondary),
                    ),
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

pub(crate) fn source_shelf(s: &State, p: Paint) -> El {
    let mut refs = s.profile.source_refs.values().cloned().collect::<Vec<_>>();
    refs.sort_by_key(|r| {
        std::cmp::Reverse(
            s.profile
                .progress
                .get(&r.key)
                .map_or(r.updated_at, |p| p.updated_at),
        )
    });
    let mut list = col().w_full().gap(4.0);
    for (i, reference) in refs.iter().enumerate() {
        let progress = s.profile.progress.get(&reference.key);
        let chapter = progress.map_or(0, |p| {
            p.chapter.min(reference.chapters.len().saturating_sub(1))
        });
        let pct = progress.map_or(0, |p| source_percent(p, reference.chapters.len()));
        let key = reference.key.clone();
        let plugin_name = s
            .profile
            .plugins
            .iter()
            .find(|p| p.id == reference.plugin_id)
            .map_or_else(|| reference.plugin_id.clone(), |p| p.name.clone());
        list = list.child(
            row()
                .key(format!("source-ref-{i}"))
                .role("button")
                .label(reference.title.clone())
                .w_full()
                .h(58.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.card)
                .border(1.0, p.t.card_border)
                .hover(p.t.hover)
                .press(p.t.press)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| s.open_source_ref(&key))
                .child(source_cover(&reference.title, p, 34.0, 38.0))
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(reference.title.clone())
                                .font(TextStyle::new(12.5, 600.0))
                                .color(p.t.text)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "Chapter {} · {pct}% · {}",
                                chapter + 1,
                                plugin_name
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        ),
                )
                .child(
                    text("Continue →")
                        .font(TextStyle::new(11.0, 600.0))
                        .color(p.accent),
                ),
        );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Continue reading")
                        .font(TextStyle::new(15.0, 650.0))
                        .color(p.t.text),
                )
                .child(
                    text(if refs.len() == 1 {
                        "1 story".to_string()
                    } else {
                        format!("{} stories", refs.len())
                    })
                    .font(TextStyle::new(11.0, 450.0))
                    .color(p.t.text_secondary),
                ),
        )
        .child(list)
}

pub(crate) fn continue_card(s: &State, p: Paint, index: usize, progress: &Progress) -> El {
    if p.mobile {
        return continue_card_mobile(s, p, index, progress);
    }
    let novel = &NOVELS[index];
    let chapter = progress.chapter.min(novel.chapters.len().saturating_sub(1));
    let pct = percent(progress, novel);
    let total = novel.chapters.len().max(1) as f32;
    let width_frac = ((chapter as f32 + progress.offset.clamp(0.0, 1.0)) / total).clamp(0.0, 1.0);
    let mut bar = el()
        .key("continue-track")
        .grow(1.0)
        .h(4.0)
        .radius(2.0)
        .fill(p.t.control_off);
    bar = bar.child(el().w_frac(width_frac).h(4.0).radius(2.0).fill(p.accent));
    row()
        .key("continue-card")
        .w_full()
        .h(188.0)
        .padding(18.0)
        .gap(22.0)
        .radius(16.0)
        .fill(p.t.card)
        .border(1.0 / s.profile.font_scale, p.t.card_border)
        .shadow(1.0, 3.0, p.t.shadow_soft)
        .child(cover(novel, p, 110.0, 152.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(7.0)
                .child(
                    text("CONTINUE READING")
                        .font(TextStyle::new(10.0, 700.0))
                        .color(p.accent),
                )
                .child(
                    text(novel.title)
                        .font(title_font(24.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "Chapter {} · {} · {}% through",
                        chapter + 1,
                        novel.chapters[chapter].title,
                        pct
                    ))
                    .font(TextStyle::new(12.5, 400.0))
                    .color(p.t.text_secondary)
                    .truncate(),
                )
                .child(el().h(6.0))
                .child(
                    row().w_full().gap(12.0).center_y().child(bar).child(
                        text(format!("{pct}%"))
                            .font(TextStyle::new(10.5, 600.0))
                            .color(p.t.text_secondary),
                    ),
                )
                .child(el().h(4.0))
                .child(
                    row()
                        .gap(8.0)
                        .child(primary_button_sized(
                            "Resume reading",
                            "resume",
                            p,
                            150.0,
                            move |s: &mut State| s.open_reader(index, chapter),
                        ))
                        .child(quiet_button(
                            "Story details",
                            "continue-details",
                            p,
                            move |s: &mut State| s.open_detail(index),
                        )),
                ),
        )
}

fn continue_card_mobile(s: &State, p: Paint, index: usize, progress: &Progress) -> El {
    let novel = &NOVELS[index];
    let chapter = progress.chapter.min(novel.chapters.len().saturating_sub(1));
    let pct = percent(progress, novel);
    let total = novel.chapters.len().max(1) as f32;
    let width_frac = ((chapter as f32 + progress.offset.clamp(0.0, 1.0)) / total).clamp(0.0, 1.0);
    let mut bar = el()
        .key("continue-track")
        .grow(1.0)
        .h(4.0)
        .radius(2.0)
        .fill(p.t.control_off);
    bar = bar.child(el().w_frac(width_frac).h(4.0).radius(2.0).fill(p.accent));
    col()
        .key("continue-card")
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(16.0)
        .fill(p.t.card)
        .border(1.0 / s.profile.font_scale, p.t.card_border)
        .shadow(1.0, 3.0, p.t.shadow_soft)
        .child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .child(cover(novel, p, 76.0, 104.0))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text("CONTINUE READING")
                                .font(TextStyle::new(9.5, 700.0))
                                .color(p.accent),
                        )
                        .child(
                            text(novel.title)
                                .font(title_font(20.0))
                                .color(p.t.text)
                                .max_lines(2),
                        )
                        .child(
                            text(format!(
                                "Chapter {} · {}",
                                chapter + 1,
                                novel.chapters[chapter].title
                            ))
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        )
                        .child(
                            row().w_full().gap(8.0).center_y().child(bar).child(
                                text(format!("{pct}%"))
                                    .font(TextStyle::new(9.5, 600.0))
                                    .color(p.t.text_secondary),
                            ),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(primary_button_sized(
                    "Resume reading",
                    "resume",
                    p,
                    158.0,
                    move |s: &mut State| s.open_reader(index, chapter),
                ))
                .child(quiet_button(
                    "Details",
                    "continue-details",
                    p,
                    move |s: &mut State| s.open_detail(index),
                )),
        )
}

pub(crate) fn shelf(s: &State, p: Paint) -> El {
    let mut grid = col().w_full().gap(14.0);
    for pair in NOVELS.chunks(2) {
        let mut r = row().w_full().gap(14.0);
        for novel in pair {
            if let Some(index) = NOVELS.iter().position(|n| n.id == novel.id) {
                r = r.child(book_card(s, p, index));
            }
        }
        if pair.len() == 1 {
            r = r.child(el().grow(1.0));
        }
        grid = grid.child(r);
    }
    col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("On your shelf")
                        .font(TextStyle::new(15.0, 650.0))
                        .color(p.t.text),
                )
                .child(
                    text(format!("{} serials", NOVELS.len()))
                        .font(TextStyle::new(11.0, 450.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(grid)
}

pub(crate) fn book_card(s: &State, p: Paint, index: usize) -> El {
    let novel = &NOVELS[index];
    let progress = s.profile.progress.get(novel.id);
    let (line, pct) = match progress {
        Some(progress) => {
            let pct = percent(progress, novel);
            (
                format!(
                    "Chapter {} of {} · {pct}%",
                    progress.chapter.min(novel.chapters.len().saturating_sub(1)) + 1,
                    novel.chapters.len()
                ),
                Some(pct),
            )
        }
        None => (
            format!("{} chapters · {}", novel.chapters.len(), novel.status),
            None,
        ),
    };
    let mut bar = el()
        .key("card-track")
        .w_full()
        .h(3.0)
        .radius(1.5)
        .fill(p.t.control_off);
    if let Some(pct) = pct {
        bar = bar.child(
            el().w_frac(pct as f32 / 100.0)
                .h(3.0)
                .radius(1.5)
                .fill(p.accent),
        );
    }
    row()
        .key(format!("book-{}", novel.id))
        .role("button")
        .label(format!("{} by {}", novel.title, novel.author))
        .grow(1.0)
        .min_w(0.0)
        .h(132.0)
        .padding(12.0)
        .gap(14.0)
        .radius(14.0)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.open_detail(index))
        .child(cover(novel, p, 72.0, 108.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .justify_center()
                .child(
                    text(novel.genre.to_uppercase())
                        .font(TextStyle::new(9.5, 700.0))
                        .color(p.accent),
                )
                .child(
                    text(novel.title)
                        .font(TextStyle::new(14.5, 650.0))
                        .color(p.t.text)
                        .truncate(),
                )
                .child(
                    text(novel.author)
                        .font(TextStyle::new(11.5, 400.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                )
                .child(el().h(5.0))
                .child(bar)
                .child(
                    text(line)
                        .font(TextStyle::new(10.5, 450.0))
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        )
        .child(
            text("›")
                .font(TextStyle::new(20.0, 400.0))
                .color(p.t.text_secondary)
                .self_center(),
        )
}
