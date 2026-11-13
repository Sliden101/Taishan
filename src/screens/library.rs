use crate::prelude::*;
use crate::ui::*;

pub(crate) fn library(s: &State, p: Paint) -> El {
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

pub(crate) fn library_sources(s: &State, p: Paint) -> El {
    let has_plugins = !s.profile.plugins.is_empty();
    let mut cards = row().w_full().flex_wrap().gap(12.0);
    for plugin in &s.profile.plugins {
        let id = plugin.id.clone();
        let open = plugin.clone();
        cards = cards.child(
            col()
                .key(format!("library-source-{id}"))
                .role("button")
                .label(format!("Browse {}", plugin.name))
                .w(250.0)
                .h(156.0)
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
                        .font(TextStyle::new(15.0, 650.0))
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
    cards = cards.child(
        col()
            .key("library-find-sources")
            .role("button")
            .label("Find sources")
            .w(250.0)
            .h(156.0)
            .padding(16.0)
            .gap(10.0)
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
                .font(TextStyle::new(15.0, 650.0))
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
            ),
    );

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
