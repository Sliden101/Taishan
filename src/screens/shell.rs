use crate::prelude::*;
use crate::screens::{
    account, discover, library, settings, source_browse, source_novel, source_reader,
};
use crate::ui::*;

pub(crate) fn shell(s: &State, p: Paint) -> El {
    if p.mobile {
        mobile_shell(s, p)
    } else {
        desktop_shell(s, p)
    }
}

pub(crate) fn desktop_shell(s: &State, p: Paint) -> El {
    row()
        .key("desktop-shell")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .child(sidebar(s, p))
        .child(main(s, p))
}

fn came_from_library(s: &State) -> bool {
    s.screen == Screen::SourceNovel && s.source.origin == Some(Screen::Library)
}

fn mobile_shell(s: &State, p: Paint) -> El {
    col()
        .key("mobile-shell")
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .child(mobile_header(s, p))
        .child(el().h(1.0).w_full().fill(p.line))
        .child(mobile_body(s, p))
        .child(mobile_tabs(s, p))
}

fn mobile_header(s: &State, p: Paint) -> El {
    let (title, leading) = match s.screen {
        Screen::Library => ("My library".to_string(), None),
        Screen::Account => ("Account & sync".to_string(), None),
        Screen::Settings => ("Settings".to_string(), None),
        Screen::Discover => ("Discover sources".to_string(), None),
        Screen::SourceBrowse => (
            s.source
                .plugin
                .as_ref()
                .map_or("Source".to_string(), |p| p.name.clone()),
            Some(back_icon("header-back", "Discover", p, |s: &mut State| {
                s.screen = Screen::Discover
            })),
        ),
        Screen::SourceNovel => {
            let back = s.source.origin.unwrap_or(Screen::SourceBrowse);
            let label = if back == Screen::Library {
                "Library"
            } else {
                "Source"
            };
            (
                s.source
                    .novel
                    .as_ref()
                    .map_or("Story".to_string(), |n| n.meta.name.clone()),
                Some(back_icon("header-back", label, p, move |s: &mut State| {
                    s.screen = back
                })),
            )
        }
        Screen::SourceReader | Screen::Auth => (String::new(), None),
    };
    let mut left = row().min_w(0.0).grow(1.0).gap(8.0).center_y();
    if let Some(leading) = leading {
        left = left.child(leading);
    } else if s.screen == Screen::Library {
        left = left.child(brand_mark(24.0, 7.0, p));
    }
    left = left.child(
        text(title)
            .font(TextStyle::new(17.5, 680.0))
            .color(p.t.text)
            .truncate(),
    );
    let dot = el()
        .key("sync-chip")
        .role("button")
        .label(format!("Sync: {}", s.sync_label()))
        .size(24.0, 24.0)
        .center()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| s.request_sync())
        .child(el().size(8.0, 8.0).radius(4.0).fill(status_color(s, p)));
    row()
        .w_full()
        .h(56.0)
        .px(16.0)
        .gap(10.0)
        .center_y()
        .fill(p.t.bg)
        .child(left)
        .child(reader_glyph_button(
            "Settings",
            &SETTINGS,
            "header-settings",
            p,
            |s: &mut State| s.screen = Screen::Settings,
        ))
        .child(dot)
        .child(avatar_button(s, p))
}

fn mobile_body(s: &State, p: Paint) -> El {
    let body = match s.screen {
        Screen::Library => library(s, p),
        Screen::Account => account(s, p),
        Screen::Settings => settings(s, p),
        Screen::Discover => discover(s, p),
        Screen::SourceBrowse => source_browse(s, p),
        Screen::SourceNovel => source_novel(s, p),
        _ => library(s, p),
    };
    col().w_full().grow(1.0).min_h(0.0).child(body)
}

fn mobile_tabs(s: &State, p: Paint) -> El {
    let from_library = came_from_library(s);
    let library_active = s.screen == Screen::Library || from_library;
    let discover_active = matches!(
        s.screen,
        Screen::Discover | Screen::SourceBrowse | Screen::SourceNovel
    ) && !from_library;
    let account_active = s.screen == Screen::Account;
    row()
        .key("mobile-tabs")
        .w_full()
        .h(64.0)
        .px(8.0)
        .pt(7.0)
        .pb(7.0)
        .gap(4.0)
        .fill(p.t.card)
        .child(mobile_tab(
            "Library",
            &LIBRARY,
            "nav-library",
            library_active,
            p,
            |s: &mut State| s.screen = Screen::Library,
        ))
        .child(mobile_tab(
            "Discover",
            &DISCOVER,
            "nav-discover",
            discover_active,
            p,
            |s: &mut State| {
                s.screen = Screen::Discover;
                if s.profile.sources.view().available().next().is_none()
                    && !s.profile.sources.repositories().is_empty()
                {
                    s.request_manifest();
                }
            },
        ))
        .child(mobile_tab(
            "Account",
            &ACCOUNT,
            "nav-account",
            account_active,
            p,
            |s: &mut State| s.screen = Screen::Account,
        ))
}

fn mobile_tab(
    label: &str,
    icon: &'static rune::Icon,
    key: &str,
    selected: bool,
    p: Paint,
    on: fn(&mut State),
) -> El {
    col()
        .key(key)
        .role("tab")
        .label(label)
        .checked(selected)
        .grow(1.0)
        .h_full()
        .center()
        .gap(3.0)
        .radius(radius::MD)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            el().h(26.0)
                .px(12.0)
                .center()
                .radius(13.0)
                .fill(if selected {
                    p.t.control_track
                } else {
                    p.t.card.alpha(0.0)
                })
                .child(glyph(
                    icon,
                    16.0,
                    if selected {
                        p.accent
                    } else {
                        p.t.text_secondary
                    },
                )),
        )
        .child(
            text(label)
                .font(TextStyle::new(9.5, if selected { 650.0 } else { 450.0 }))
                .color(if selected {
                    p.t.text
                } else {
                    p.t.text_secondary
                }),
        )
}

pub(crate) fn sidebar(s: &State, p: Paint) -> El {
    let from_library = came_from_library(s);
    let signed_in = s.profile.signed_in();
    let initial = s
        .profile
        .username
        .as_deref()
        .and_then(|u| u.chars().next())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let mut nav = col().w_full().gap(2.0);
    nav = nav.child(nav_row(
        "Library",
        "nav-library",
        s.screen == Screen::Library || from_library,
        p,
        |s: &mut State| s.screen = Screen::Library,
    ));
    nav = nav.child(nav_row(
        "Discover sources",
        "nav-discover",
        matches!(
            s.screen,
            Screen::Discover | Screen::SourceBrowse | Screen::SourceNovel
        ) && !from_library,
        p,
        |s: &mut State| {
            s.screen = Screen::Discover;
            if s.profile.sources.view().available().next().is_none()
                && !s.profile.sources.repositories().is_empty()
            {
                s.request_manifest();
            }
        },
    ));
    nav = nav.child(nav_row(
        "Account & sync",
        "nav-account",
        s.screen == Screen::Account,
        p,
        |s: &mut State| s.screen = Screen::Account,
    ));
    nav = nav.child(nav_row(
        "Settings",
        "nav-settings",
        s.screen == Screen::Settings,
        p,
        |s: &mut State| s.screen = Screen::Settings,
    ));

    let account = if signed_in {
        row()
            .key("account-card")
            .w_full()
            .padding(10.0)
            .gap(10.0)
            .center_y()
            .radius(radius::MD)
            .fill(p.t.control_track)
            .hover(p.t.hover)
            .press(p.t.press)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut State| s.screen = Screen::Account)
            .child(
                el().size(30.0, 30.0)
                    .radius(15.0)
                    .fill(p.accent)
                    .center()
                    .child(
                        text(initial.to_string())
                            .font(TextStyle::new(13.0, 700.0))
                            .color(p.accent_text),
                    ),
            )
            .child(
                col()
                    .grow(1.0)
                    .gap(1.0)
                    .child(
                        text(s.profile.username.clone().unwrap_or_default())
                            .font(TextStyle::new(12.5, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text(s.sync_label())
                            .font(TextStyle::new(11.0, 400.0))
                            .color(status_color(s, p)),
                    ),
            )
    } else {
        el().key("account-card")
            .w_full()
            .padding(12.0)
            .radius(radius::MD)
            .fill(p.t.control_track)
            .hover(p.t.hover)
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut State| s.screen = Screen::Auth)
            .child(
                col()
                    .gap(3.0)
                    .child(
                        text("Sign in to sync")
                            .font(TextStyle::new(12.5, 600.0))
                            .color(p.t.text),
                    )
                    .child(
                        text("Keep your place on every device")
                            .font(TextStyle::new(11.0, 400.0))
                            .color(p.t.text_secondary),
                    ),
            )
    };

    col()
        .key("desktop-sidebar")
        .w(248.0)
        .h_full()
        .padding(16.0)
        .gap(18.0)
        .fill(if p.dark {
            p.t.bg
        } else {
            oklch(0.945, 0.006, 80.0)
        })
        .child(
            row()
                .w_full()
                .h(34.0)
                .gap(10.0)
                .center_y()
                .padding(6.0)
                .child(brand_mark(28.0, 8.0, p))
                .child(
                    text("Taishan")
                        .font(TextStyle::new(17.0, 700.0))
                        .color(p.t.text),
                ),
        )
        .child(nav)
        .child(el().grow(1.0))
        .child(
            col()
                .w_full()
                .gap(10.0)
                .child(el().h(1.0).w_full().fill(p.line))
                .child(account)
                .child(
                    text("Taishan 0.1 · local first")
                        .font(TextStyle::new(10.5, 400.0))
                        .color(p.t.text_secondary)
                        .ml(4.0),
                ),
        )
}

pub(crate) fn nav_row(label: &str, key: &str, selected: bool, p: Paint, on: fn(&mut State)) -> El {
    row()
        .key(key)
        .role("link")
        .label(label)
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(radius::SM)
        .fill(if selected {
            p.t.control_track
        } else {
            p.t.bg.alpha(0.0)
        })
        .hover(p.t.hover)
        .press(p.t.press)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(on)
        .child(
            text(label)
                .font(TextStyle::new(13.0, if selected { 600.0 } else { 450.0 }))
                .color(if selected {
                    p.t.text
                } else {
                    p.t.text_secondary
                }),
        )
}

pub(crate) fn main(s: &State, p: Paint) -> El {
    let (title, leading) = match s.screen {
        Screen::Library => ("My library".to_string(), None),
        Screen::Account => (
            "Account & sync".to_string(),
            Some(back_button("Library", "header-back", p, |s: &mut State| {
                s.screen = Screen::Library
            })),
        ),
        Screen::Settings => ("Settings".to_string(), None),
        Screen::Discover => ("Discover sources".to_string(), None),
        Screen::SourceBrowse => (
            s.source
                .plugin
                .as_ref()
                .map_or("Source".to_string(), |p| p.name.clone()),
            Some(back_button(
                "Discover",
                "header-back",
                p,
                |s: &mut State| s.screen = Screen::Discover,
            )),
        ),
        Screen::SourceNovel => {
            let back = s.source.origin.unwrap_or(Screen::SourceBrowse);
            let label = if back == Screen::Library {
                "Library"
            } else {
                "Source"
            };
            (
                s.source
                    .novel
                    .as_ref()
                    .map_or("Story".to_string(), |n| n.meta.name.clone()),
                Some(back_button(
                    label,
                    "header-back",
                    p,
                    move |s: &mut State| s.screen = back,
                )),
            )
        }
        Screen::SourceReader => return source_reader(s, p),
        Screen::Auth => ("Sign in".to_string(), None),
    };
    let mut bar = row()
        .w_full()
        .h(64.0)
        .px(28.0)
        .gap(12.0)
        .center_y()
        .justify_between();
    let mut left = row().gap(12.0).center_y();
    if let Some(leading) = leading {
        left = left.child(leading);
    }
    left = left.child(
        text(title)
            .font(TextStyle::new(21.0, 650.0))
            .color(p.t.text)
            .truncate(),
    );
    bar = bar.child(left).child(
        row()
            .gap(8.0)
            .center_y()
            .child(sync_chip(s, p))
            .child(avatar_button(s, p)),
    );

    let body = match s.screen {
        Screen::Library => library(s, p),
        Screen::Account => account(s, p),
        Screen::Settings => settings(s, p),
        Screen::Discover => discover(s, p),
        Screen::SourceBrowse => source_browse(s, p),
        Screen::SourceNovel => source_novel(s, p),
        _ => library(s, p),
    };
    col()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .child(bar)
        .child(el().h(1.0).w_full().fill(p.line))
        .child(body)
}

pub(crate) fn avatar_button(s: &State, p: Paint) -> El {
    let signed_in = s.profile.signed_in();
    let initial = s
        .profile
        .username
        .as_deref()
        .and_then(|u| u.chars().next())
        .unwrap_or('?')
        .to_ascii_uppercase();
    let text_value = if signed_in {
        initial.to_string()
    } else {
        "+".to_string()
    };
    el().key("header-avatar")
        .role("button")
        .label(if signed_in { "Account" } else { "Sign in" })
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .fill(if signed_in {
            p.accent
        } else {
            p.t.control_track
        })
        .hover(p.t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| {
            s.screen = if s.profile.signed_in() {
                Screen::Account
            } else {
                Screen::Auth
            }
        })
        .child(
            text(text_value)
                .font(TextStyle::new(12.5, 700.0))
                .color(if signed_in { p.accent_text } else { p.t.text }),
        )
}

pub(crate) fn sync_chip(s: &State, p: Paint) -> El {
    let label = s.sync_label();
    let color = status_color(s, p);
    el().key("sync-chip")
        .role("button")
        .label(format!("Sync: {label}"))
        .h(28.0)
        .px(10.0)
        .gap(7.0)
        .center_y()
        .radius(14.0)
        .fill(p.t.control_track)
        .hover(p.t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| s.request_sync())
        .child(el().size(7.0, 7.0).radius(3.5).fill(color))
        .child(
            text(label)
                .font(TextStyle::new(11.0, 500.0))
                .color(p.t.text_secondary),
        )
}
