use crate::prelude::*;
use crate::store::{LibraryFilter, LibrarySort, LibraryView, ThemeMode};
use crate::ui::*;

pub(crate) fn settings(s: &State, p: Paint) -> El {
    let content = col()
        .w_full()
        .max_w(720.0)
        .gap(18.0)
        .child(appearance_card(s, p))
        .child(reading_card(s, p))
        .child(library_card(s, p))
        .child(about_card(s, p));

    let motion = s.scroll.clone();
    kinetic_wheel(
        col()
            .key("settings-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
        "settings-scroll",
    )
    .on_scroll_offset(move |at| motion.borrow_mut().track("settings-scroll", at))
    .child(
        col()
            .w_full()
            .items_center()
            .padding(if p.mobile { 16.0 } else { 28.0 })
            .child(content),
    )
}

fn appearance_card(s: &State, p: Paint) -> El {
    let options = [
        ("System", "settings-theme-system", ThemeMode::System),
        ("Light", "settings-theme-light", ThemeMode::Light),
        ("Dark", "settings-theme-dark", ThemeMode::Dark),
    ];
    card_section(
        p,
        "Appearance",
        col().w_full().gap(16.0).child(setting_block(
            "Theme",
            "Follow the system or choose a fixed appearance.",
            segmented(&options, s.profile.theme_mode(), p, |s, mode| {
                s.set_theme_mode(mode)
            }),
            p,
        )),
    )
}

fn reading_card(s: &State, p: Paint) -> El {
    card_section(
        p,
        "Reading",
        setting_block(
            "Text size",
            format!(
                "{:.0}% of the reader's base size.",
                s.profile.font_scale * 100.0
            ),
            row()
                .gap(6.0)
                .center_y()
                .child(reader_icon_button(
                    "A-",
                    "settings-font-down",
                    p,
                    |s: &mut State| s.font_step(-0.05),
                ))
                .child(reader_icon_button(
                    "A+",
                    "settings-font-up",
                    p,
                    |s: &mut State| s.font_step(0.05),
                )),
            p,
        ),
    )
}

fn library_card(s: &State, p: Paint) -> El {
    let views = [
        ("Grid", "settings-view-grid", LibraryView::Grid),
        ("List", "settings-view-list", LibraryView::List),
    ];
    let sorts = [
        ("Recent", "settings-sort-added", LibrarySort::Added),
        ("Title", "settings-sort-title", LibrarySort::Title),
        ("Unread", "settings-sort-unread", LibrarySort::Unread),
    ];
    let filters = [
        ("All", "settings-filter-all", LibraryFilter::All),
        ("Unread", "settings-filter-unread", LibraryFilter::Unread),
        ("Reading", "settings-filter-reading", LibraryFilter::Reading),
        (
            "Finished",
            "settings-filter-finished",
            LibraryFilter::Finished,
        ),
    ];
    card_section(
        p,
        "Library",
        col()
            .w_full()
            .gap(16.0)
            .child(setting_block(
                "Layout",
                "Choose how the shelf is presented.",
                segmented(&views, s.profile.library_view, p, |s, view| {
                    s.profile.set_library_view(view);
                    s.persist();
                }),
                p,
            ))
            .child(el().h(1.0).w_full().fill(p.line))
            .child(setting_block(
                "Sort",
                "Order stories by when they were added, title, or unread count.",
                segmented(&sorts, s.profile.library_sort, p, |s, sort| {
                    s.profile.set_library_sort(sort);
                    s.persist();
                }),
                p,
            ))
            .child(el().h(1.0).w_full().fill(p.line))
            .child(setting_block(
                "Filter",
                "Limit the shelf to stories you are reading or have finished.",
                segmented(&filters, s.profile.library_filter, p, |s, filter| {
                    s.profile.set_library_filter(filter);
                    s.persist();
                }),
                p,
            )),
    )
}

fn about_card(s: &State, p: Paint) -> El {
    card_section(
        p,
        "About",
        col()
            .w_full()
            .gap(12.0)
            .child(detail_row("Version", "Taishan 0.1 · local first", p))
            .child(detail_row("Device", s.profile.device_name.clone(), p))
            .child(detail_row("Sync server", s.profile.server.clone(), p))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        col()
                            .gap(2.0)
                            .child(
                                text("Account & sync")
                                    .font(TextStyle::new(12.5, 500.0))
                                    .color(p.t.text),
                            )
                            .child(
                                text(s.sync_label())
                                    .font(TextStyle::new(10.5, 400.0))
                                    .color(p.t.text_secondary),
                            ),
                    )
                    .child(quiet_button(
                        "Open",
                        "settings-account",
                        p,
                        |s: &mut State| s.screen = Screen::Account,
                    )),
            ),
    )
}

fn setting_block(label: &str, detail: impl Into<String>, control: El, p: Paint) -> El {
    let detail = detail.into();
    col()
        .w_full()
        .gap(8.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(label)
                        .font(TextStyle::new(12.5, 550.0))
                        .color(p.t.text),
                )
                .child(
                    text(detail)
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(control)
}

fn detail_row(label: &str, value: impl Into<String>, p: Paint) -> El {
    let value = value.into();
    row()
        .w_full()
        .justify_between()
        .gap(16.0)
        .center_y()
        .child(
            text(label)
                .font(TextStyle::new(11.0, 500.0))
                .color(p.t.text_secondary),
        )
        .child(
            text(value)
                .font(TextStyle::new(11.5, 450.0))
                .color(p.t.text)
                .truncate(),
        )
}

fn segmented<T: Copy + PartialEq + 'static>(
    options: &[(&'static str, &'static str, T)],
    selected: T,
    p: Paint,
    on: fn(&mut State, T),
) -> El {
    let mut row = row()
        .w_full()
        .h(38.0)
        .padding(3.0)
        .gap(2.0)
        .radius(radius::MD)
        .fill(p.t.control_track);
    for &(label, key, value) in options {
        let active = value == selected;
        row = row.child(
            el().key(key)
                .role("radio")
                .label(label)
                .checked(active)
                .grow(1.0)
                .h_full()
                .center()
                .radius(radius::SM)
                .fill(if active {
                    p.t.card
                } else {
                    p.t.control_track.alpha(0.0)
                })
                .hover(p.t.hover)
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(move |s: &mut State| on(s, value))
                .child(
                    text(label)
                        .font(TextStyle::new(11.5, 550.0))
                        .color(if active { p.t.text } else { p.t.text_secondary }),
                ),
        );
    }
    row
}
