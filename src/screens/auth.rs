use crate::prelude::*;
use crate::ui::*;

pub(crate) fn auth_screen(s: &State, p: Paint) -> El {
    let create = s.auth_mode == AuthMode::Create;
    let busy = matches!(s.sync_state, SyncState::SigningIn);

    let username = text_input(&s.auth.username, TextStyle::new(14.5, 400.0))
        .key("auth-username")
        .single_line()
        .w_full()
        .h(46.0)
        .padding(13.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("your handle", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.username)
        .on_submit(|s: &mut State, _| s.submit_auth());
    let password = text_input(&s.auth.password, TextStyle::new(14.5, 400.0))
        .key("auth-password")
        .single_line()
        .secure()
        .w_full()
        .h(46.0)
        .padding(13.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder(
            if create {
                "8+ characters"
            } else {
                "your password"
            },
            p.t.text_secondary,
        )
        .on_edit(|s: &mut State| &mut s.auth.password)
        .on_submit(|s: &mut State, _| s.submit_auth());
    let server = text_input(&s.auth.server, TextStyle::new(13.0, 400.0))
        .key("auth-server")
        .single_line()
        .w_full()
        .h(42.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("http://127.0.0.1:8787", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.server);

    let field = |label: &str, input: El| {
        col()
            .w_full()
            .gap(7.0)
            .child(field_label(label, p))
            .child(input)
    };

    let mut form = col()
        .w_full()
        .gap(18.0)
        .child(
            text(if create {
                "Create account"
            } else {
                "Welcome back"
            })
            .font(title_font(30.0))
            .color(p.t.text),
        )
        .child(mode_switch(s.auth_mode, p))
        .child(field("Username", username))
        .child(field("Password", password));

    if let Some(error) = &s.auth.error {
        form = form.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(radius::SM)
                .gap(8.0)
                .fill(oklcha(0.55, 0.16, 30.0, 0.12))
                .child(
                    el().size(6.0, 6.0)
                        .radius(3.0)
                        .fill(oklcha(0.62, 0.18, 30.0, 0.95)),
                )
                .child(
                    text(error.clone())
                        .font(TextStyle::new(12.0, 450.0))
                        .color(if p.dark {
                            oklch(0.78, 0.1, 30.0)
                        } else {
                            oklch(0.48, 0.16, 30.0)
                        })
                        .wrap()
                        .grow(1.0),
                ),
        );
    }

    let submit_label = if busy {
        if create {
            "Creating…"
        } else {
            "Signing in…"
        }
        .to_string()
    } else if create {
        "Create account".to_string()
    } else {
        "Sign in".to_string()
    };
    form = form
        .child(primary_button(
            &submit_label,
            "auth-submit",
            p,
            !busy,
            |s: &mut State| s.submit_auth(),
        ))
        .child(
            el().key("auth-offline")
                .role("button")
                .label("Continue offline")
                .h(32.0)
                .center()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .on_press(|s: &mut State| {
                    s.screen = Screen::Library;
                    s.sync_state = SyncState::Local;
                })
                .child(
                    text("Continue offline")
                        .font(TextStyle::new(12.0, 500.0))
                        .color(p.t.text_secondary),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.line));

    let host = s.auth.server.text.trim();
    let host = if host.is_empty() {
        "127.0.0.1:8787"
    } else {
        host
    };
    let mut server_section = col().w_full().gap(10.0).child(
        el().key("auth-server-toggle")
            .role("button")
            .label("Sync server")
            .checked(s.auth_advanced)
            .h(28.0)
            .w_full()
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(|s: &mut State| s.auth_advanced = !s.auth_advanced)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(
                        row()
                            .gap(6.0)
                            .center_y()
                            .child(
                                text("Server")
                                    .font(TextStyle::new(11.5, 550.0))
                                    .color(p.t.text_secondary),
                            )
                            .child(
                                text(host)
                                    .font(TextStyle::new(11.5, 400.0))
                                    .color(p.t.text_secondary)
                                    .truncate(),
                            ),
                    )
                    .child(
                        text(if s.auth_advanced { "▴" } else { "▾" })
                            .font(TextStyle::new(11.0, 500.0))
                            .color(p.t.text_secondary),
                    ),
            ),
    );
    if s.auth_advanced {
        server_section = server_section.child(server);
    }
    form = form.child(server_section);

    let card = col()
        .w(if p.mobile {
            (p.width - 36.0).max(280.0)
        } else {
            420.0
        })
        .max_w(if p.mobile { p.width } else { 420.0 })
        .padding(if p.mobile { 20.0 } else { 24.0 })
        .gap(18.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .shadow(0.0, 10.0, p.t.shadow_soft)
        .child(form);

    if p.mobile {
        let mut content = col().w_full().gap(14.0);
        if let Some(notice) = &s.notice {
            content = content.child(notice_banner(notice, p));
        }
        content = content.child(card);
        return col()
            .w_full()
            .h_full()
            .fill(p.t.bg)
            .child(
                row()
                    .w_full()
                    .h(56.0)
                    .px(18.0)
                    .gap(10.0)
                    .center_y()
                    .child(brand_mark(30.0, 9.0, p))
                    .child(
                        text("Taishan")
                            .font(TextStyle::new(19.0, 700.0))
                            .color(p.t.text),
                    ),
            )
            .child(el().h(1.0).w_full().fill(p.line))
            .child(scroll_page_pad("auth-scroll", content, &s.scroll, 18.0));
    }

    let mut right = col()
        .grow(1.0)
        .h_full()
        .center()
        .gap(14.0)
        .padding(24.0)
        .fill(p.t.bg);
    if let Some(notice) = &s.notice {
        right = right.child(notice_banner(notice, p).w(420.0));
    }
    right = right.child(card);

    row()
        .w_full()
        .h_full()
        .fill(p.t.bg)
        .child(auth_art(p))
        .child(right)
}

fn notice_banner(notice: &str, p: Paint) -> El {
    row()
        .key("notice")
        .w_full()
        .padding(10.0)
        .radius(radius::SM)
        .gap(8.0)
        .fill(p.t.control_track)
        .child(
            text(notice.to_string())
                .font(TextStyle::new(11.0, 450.0))
                .color(p.t.text_secondary)
                .wrap()
                .grow(1.0),
        )
        .child(
            el().size(18.0, 18.0)
                .center()
                .cursor(Cursor::Pointer)
                .on_press(|s: &mut State| s.notice = None)
                .child(
                    text("×")
                        .font(TextStyle::new(14.0, 500.0))
                        .color(p.t.text_secondary),
                ),
        )
}

pub(crate) fn auth_art(p: Paint) -> El {
    let top = oklch(if p.dark { 0.32 } else { 0.48 }, 0.11, ACCENT_HUE - 8.0);
    let bottom = oklch(if p.dark { 0.20 } else { 0.30 }, 0.08, ACCENT_HUE + 24.0);
    col()
        .w_frac(0.42)
        .h_full()
        .padding(44.0)
        .justify_between()
        .linear_gradient(0.9, [(0.0, top), (1.0, bottom)])
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(brand_mark(34.0, 10.0, p))
                .child(
                    text("Taishan")
                        .font(TextStyle::new(21.0, 700.0))
                        .color(p.cover_ink),
                ),
        )
        .child(
            col()
                .gap(18.0)
                .w_full()
                .max_w(408.0)
                .child(
                    text("Every page,\nright where you left it.")
                        .font(TextStyle::new(36.0, 650.0).lh(40.0))
                        .color(p.cover_ink)
                        .wrap()
                        .w_full(),
                )
                .child(
                    text("Your shelf and reading position, synced across devices.")
                        .font(TextStyle::new(14.5, 400.0))
                        .color(oklcha(1.0, 0.0, 0.0, 0.78))
                        .wrap()
                        .w_full(),
                ),
        )
        .child(
            row()
                .w_full()
                .max_w(320.0)
                .padding(16.0)
                .gap(14.0)
                .radius(18.0)
                .fill(oklcha(1.0, 0.0, 0.0, 0.10))
                .border(1.0, oklcha(1.0, 0.0, 0.0, 0.14))
                .child(el().w(46.0).h(64.0).radius(9.0).linear_gradient(
                    0.9,
                    [
                        (0.0, oklcha(1.0, 0.0, 0.0, 0.26)),
                        (1.0, oklcha(1.0, 0.0, 0.0, 0.08)),
                    ],
                ))
                .child(
                    col()
                        .grow(1.0)
                        .gap(8.0)
                        .child(
                            el().w(130.0)
                                .h(7.0)
                                .radius(4.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.46)),
                        )
                        .child(
                            el().w(180.0)
                                .h(7.0)
                                .radius(4.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.22)),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(3.0)
                                .radius(2.0)
                                .fill(oklcha(1.0, 0.0, 0.0, 0.14))
                                .child(el().w(92.0).h(3.0).radius(2.0).fill(p.accent)),
                        ),
                ),
        )
}

pub(crate) fn mode_switch(mode: AuthMode, p: Paint) -> El {
    let seg = |label: &str, key: &str, selected: bool, target: AuthMode| {
        el().key(key)
            .role("segment")
            .label(label)
            .checked(selected)
            .grow(1.0)
            .h(32.0)
            .center()
            .radius(radius::SM)
            .fill(if selected {
                p.t.card
            } else {
                p.t.control_track.alpha(0.0)
            })
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| {
                s.auth_mode = target;
                s.auth.error = None;
            })
            .child(
                text(label)
                    .font(TextStyle::new(12.5, 600.0))
                    .color(if selected {
                        p.t.text
                    } else {
                        p.t.text_secondary
                    }),
            )
    };
    row()
        .w_full()
        .h(38.0)
        .padding(3.0)
        .gap(2.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .child(seg(
            "Sign in",
            "mode-signin",
            mode == AuthMode::SignIn,
            AuthMode::SignIn,
        ))
        .child(seg(
            "Create account",
            "mode-create",
            mode == AuthMode::Create,
            AuthMode::Create,
        ))
}
