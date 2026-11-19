use crate::prelude::*;
use crate::source_session::Ask;
use crate::store::{SourceFilter, SourceSort};
use crate::ui::*;

pub(crate) fn source_browse(s: &State, p: Paint) -> El {
    let Some(plugin) = s.source.plugin.as_ref() else {
        return empty_source(p, "Choose a source from Discover.");
    };
    let mut content = col().w_full().gap(16.0);
    let search = text_input(&s.source.query, TextStyle::new(13.0, 400.0))
        .key("source-query")
        .single_line()
        .grow(1.0)
        .h(40.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("Search this source", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.source.query)
        .on_submit(|s: &mut State, _| {
            s.source.page = 1;
            s.source.ask(Ask::Search);
        });
    if p.mobile {
        content = content.child(search).child(
            row()
                .w_full()
                .gap(8.0)
                .child(primary_button_sized(
                    "Search",
                    "source-search",
                    p,
                    92.0,
                    |s: &mut State| {
                        s.source.page = 1;
                        s.source.ask(Ask::Search);
                    },
                ))
                .child(feed_button(s, p)),
        );
    } else {
        content = content.child(
            row()
                .w_full()
                .gap(8.0)
                .child(search)
                .child(primary_button_sized(
                    "Search",
                    "source-search",
                    p,
                    84.0,
                    |s: &mut State| {
                        s.source.page = 1;
                        s.source.ask(Ask::Search);
                    },
                ))
                .child(feed_button(s, p)),
        );
    }
    let prefs = s.source_prefs(&plugin.id);
    let sort_label = match prefs.sort {
        SourceSort::Source => "Source order",
        SourceSort::Title => "Title",
    };
    let filter_label = match prefs.filter {
        SourceFilter::All => "All",
        SourceFilter::InLibrary => "In library",
        SourceFilter::NotInLibrary => "Not in library",
    };
    let sort_plugin = plugin.id.clone();
    let filter_plugin = plugin.id.clone();
    content = content.child(
        row()
            .w_full()
            .flex_wrap()
            .gap(8.0)
            .center_y()
            .child(
                quiet_button(
                    &format!("Sort: {sort_label}"),
                    "source-sort",
                    p,
                    move |s: &mut State| {
                        s.update_source_prefs(&sort_plugin, |prefs| {
                            prefs.sort = match prefs.sort {
                                SourceSort::Source => SourceSort::Title,
                                SourceSort::Title => SourceSort::Source,
                            };
                        });
                    },
                )
                .label(format!("Source sort: {sort_label}; press to change")),
            )
            .child(
                quiet_button(
                    &format!("Filter: {filter_label}"),
                    "source-filter",
                    p,
                    move |s: &mut State| {
                        s.update_source_prefs(&filter_plugin, |prefs| {
                            prefs.filter = match prefs.filter {
                                SourceFilter::All => SourceFilter::InLibrary,
                                SourceFilter::InLibrary => SourceFilter::NotInLibrary,
                                SourceFilter::NotInLibrary => SourceFilter::All,
                            };
                        });
                    },
                )
                .label(format!("Source filter: {filter_label}; press to change")),
            ),
    );
    if let Some(error) = &s.source.error {
        content = content.child(error_banner(error, p));
    }
    if s.source.loading && s.source.browse.is_empty() {
        content = content.child(loading_row(p, "Loading source…"));
    }
    let mut indices = s
        .source
        .browse
        .iter()
        .enumerate()
        .filter(|(_, novel)| {
            let key = crate::source_key(&plugin.id, &novel.path);
            let in_library = s
                .profile
                .source_refs
                .get(&key)
                .is_some_and(|reference| reference.in_library);
            match prefs.filter {
                SourceFilter::All => true,
                SourceFilter::InLibrary => in_library,
                SourceFilter::NotInLibrary => !in_library,
            }
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if prefs.sort == SourceSort::Title {
        indices.sort_by(|a, b| {
            s.source.browse[*a]
                .name
                .to_lowercase()
                .cmp(&s.source.browse[*b].name.to_lowercase())
        });
    }
    let mut grid = col().w_full().gap(12.0);
    for pair in indices.chunks(if p.mobile { 1 } else { 2 }) {
        let mut row_el = row().w_full().gap(12.0);
        for index in pair {
            let index = *index;
            let novel = &s.source.browse[index];
            let plugin_id = plugin.id.clone();
            let path = novel.path.clone();
            let key = crate::source_key(&plugin.id, &novel.path);
            let in_library = s
                .profile
                .source_refs
                .get(&key)
                .is_some_and(|r| r.in_library);
            let mut cover = book_cover(
                &novel.name,
                novel.cover.as_deref(),
                &plugin.id,
                s,
                p,
                48.0,
                58.0,
            );
            if in_library {
                cover = cover.opacity(0.55).child(
                    el().key(format!("source-in-library-{index}"))
                        .absolute(4.0, 4.0)
                        .h(16.0)
                        .px(5.0)
                        .center()
                        .radius(4.0)
                        .fill(p.accent)
                        .child(
                            text("In library")
                                .font(TextStyle::new(8.5, 700.0))
                                .color(p.accent_text),
                        ),
                );
            }
            row_el = row_el.child(
                row()
                    .key(format!("source-item-{index}"))
                    .role("button")
                    .label(novel.name.clone())
                    .grow(1.0)
                    .min_w(0.0)
                    .h(if p.mobile { 76.0 } else { 82.0 })
                    .padding(12.0)
                    .gap(12.0)
                    .radius(radius::MD)
                    .fill(p.t.card)
                    .border(1.0, p.t.card_border)
                    .hover(p.t.hover)
                    .press(p.t.press)
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .on_press(move |s: &mut State| {
                        s.open_source_novel(plugin_id.clone(), path.clone())
                    })
                    .child(cover)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .justify_center()
                            .child(
                                text(novel.name.clone())
                                    .font(TextStyle::new(13.5, 600.0))
                                    .color(p.t.text)
                                    .truncate(),
                            )
                            .child(
                                text(novel.path.clone())
                                    .font(TextStyle::new(10.5, 400.0))
                                    .color(p.t.text_secondary)
                                    .truncate(),
                            ),
                    )
                    .child({
                        let plugin_id = plugin.id.clone();
                        let path = novel.path.clone();
                        let title = novel.name.clone();
                        let cover = novel.cover.clone();
                        el().key(format!("source-library-toggle-{index}"))
                            .role("switch")
                            .label("In library")
                            .checked(in_library)
                            .size(28.0, 28.0)
                            .center()
                            .radius(8.0)
                            .fill(if in_library {
                                p.accent
                            } else {
                                p.t.control_track
                            })
                            .hover(p.t.hover)
                            .press(p.t.press)
                            .cursor(Cursor::Pointer)
                            .focusable(true)
                            .on_press(move |s: &mut State| {
                                s.toggle_source_library(&plugin_id, &path, &title, cover.as_deref())
                            })
                            .child(if in_library {
                                glyph(&CHECK, 15.0, p.accent_text)
                            } else {
                                glyph(&PLUS, 15.0, p.t.text_secondary)
                            })
                    }),
            );
        }
        if pair.len() == 1 && !p.mobile {
            row_el = row_el.child(el().grow(1.0));
        }
        grid = grid.child(row_el);
    }
    if !s.source.loading && s.source.browse.is_empty() {
        grid = grid.child(
            text("No novels returned. Try another page or search.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    content = content.child(grid);
    content = content.child(
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(quiet_button(
                "Previous",
                "source-prev",
                p,
                |s: &mut State| {
                    if s.source.page > 1 {
                        s.source.page -= 1;
                        if s.source.query.text.trim().is_empty() {
                            s.source.ask(Ask::Popular);
                        } else {
                            s.source.ask(Ask::Search);
                        }
                    }
                },
            ))
            .child(
                text(format!("Page {}", s.source.page.max(1)))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(p.t.text_secondary),
            )
            .child(quiet_button("Next", "source-next", p, |s: &mut State| {
                s.source.page += 1;
                if s.source.query.text.trim().is_empty() {
                    s.source.ask(Ask::Popular);
                } else {
                    s.source.ask(Ask::Search);
                }
            })),
    );
    scroll_page_pad(
        "source-browse-scroll",
        content,
        &s.scroll,
        if p.mobile { 16.0 } else { 28.0 },
    )
}

fn feed_button(s: &State, p: Paint) -> El {
    let Some(plugin) = s.source.plugin.as_ref() else {
        return el().size(0.0, 0.0);
    };
    let id = plugin.id.clone();
    let latest = s.source_prefs(&id).latest;
    quiet_button(
        if latest { "Latest" } else { "Popular" },
        "source-popular",
        p,
        move |s: &mut State| {
            let next = !s.source_prefs(&id).latest;
            s.update_source_prefs(&id, |prefs| prefs.latest = next);
            s.source.latest = next;
            s.source.query.clear();
            s.source.page = 1;
            s.source.ask(Ask::Popular);
        },
    )
    .label(if latest {
        "Showing latest; press for popular"
    } else {
        "Showing popular; press for latest"
    })
}
