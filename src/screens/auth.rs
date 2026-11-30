use crate::net::DEFAULT_SYNC_URL;
use crate::prelude::*;
use crate::ui::*;

/// Switch the form mode, unless a request already owns the wire.
fn select_mode(s: &mut State, mode: AuthMode) {
    if matches!(s.sync_state, SyncState::SigningIn) {
        return;
    }
    s.auth_mode = mode;
    s.auth.error = None;
}

pub(crate) fn auth_screen(s: &State, p: Paint) -> El {
    let create = s.auth_mode == AuthMode::Create;
    let busy = matches!(s.sync_state, SyncState::SigningIn);
    let show_password = s.auth.show_password;
    let clear_error = |s: &mut State, _: &mut Tx| s.auth.error = None;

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
        .on_input_change(clear_error)
        .on_submit(|s: &mut State, _| s.submit_auth())
        .disabled(busy);
    let password = text_input(&s.auth.password, TextStyle::new(14.5, 400.0))
        .key("auth-password")
        .single_line()
        .secure()
        .revealed(show_password)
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
        .on_input_change(|s: &mut State, _| s.auth.error = None)
        .on_submit(|s: &mut State, _| s.submit_auth())
        .disabled(busy);
    let confirm = text_input(&s.auth.confirm, TextStyle::new(14.5, 400.0))
        .key("auth-password-confirm")
        .single_line()
        .secure()
        .revealed(show_password)
        .w_full()
        .h(46.0)
        .padding(13.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("repeat your password", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.confirm)
        .on_input_change(|s: &mut State, _| s.auth.error = None)
        .on_submit(|s: &mut State, _| s.submit_auth())
        .disabled(busy);
    let server = text_input(&s.auth.server, TextStyle::new(13.0, 400.0))
        .key("auth-server")
        .single_line()
        .w_full()
        .h(42.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder(DEFAULT_SYNC_URL, p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.auth.server)
        .on_input_change(|s: &mut State, _| s.auth.error = None)
        .on_submit(|s: &mut State, _| s.submit_auth())
        .disabled(busy);

    let field = |label: &str, input: El| {
        col()
            .w_full()
            .gap(7.0)
            .child(field_label(label, p))
            .child(input)
    };

    let password_toggle = el()
        .key("auth-password-toggle")
        .role("button")
        .label(if show_password {
            "Hide password"
        } else {
            "Show password"
        })
        .checked(show_password)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(radius::SM)
        .hover(p.t.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(|s: &mut State| s.auth.show_password = !s.auth.show_password)
        .child(
            text(if show_password { "Hide" } else { "Show" })
                .font(TextStyle::new(11.0, 550.0))
                .color(p.t.text_secondary),
        );
    let password_field = col()
        .w_full()
        .gap(7.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(field_label("Password", p))
                .child(password_toggle),
        )
        .child(password);

    let mut form = col()
        .w_full()
        .gap(if p.mobile { 18.0 } else { 16.0 })
        .child(
            text(if create {
                "Create account"
            } else {
                "Welcome back"
            })
            .font(title_font(30.0))
            .color(p.t.text),
        )
        .child(
            segmented(
                &[
                    ("Sign in", "mode-sign-in", AuthMode::SignIn),
                    ("Create account", "mode-create", AuthMode::Create),
                ],
                s.auth_mode,
                p,
                select_mode,
            )
            .disabled(busy),
        )
        .child(field("Username", username))
        .child(password_field);

    if create {
        form = form.child(field("Confirm password", confirm));
    }

    if let Some(error) = &s.auth.error {
        form = form.child(error_banner(error, p));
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
            quiet_button("Continue offline", "auth-offline", p, |s: &mut State| {
                if matches!(s.sync_state, SyncState::SigningIn) {
                    return;
                }
                s.screen = Screen::Library;
                s.sync_state = SyncState::Local;
            })
            .w_full()
            .disabled(busy),
        )
        .child(el().h(1.0).w_full().fill(p.line));

    let host = s.auth.server.text.trim();
    let host = if host.is_empty() {
        DEFAULT_SYNC_URL.trim_start_matches("https://")
    } else {
        host
    };
    let mut server_section = col().w_full().gap(10.0).child(
        el().key("auth-server-toggle")
            .role("button")
            .label("Server settings")
            .expanded(s.auth_advanced)
            .disabled(busy)
            .h(28.0)
            .w_full()
            .cursor(Cursor::Pointer)
            .hover(p.t.hover)
            .focusable(!busy)
            .on_press(|s: &mut State| {
                if matches!(s.sync_state, SyncState::SigningIn) {
                    return;
                }
                s.auth_advanced = !s.auth_advanced;
            })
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
                                text("Server settings")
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
                    .child(if s.auth_advanced {
                        glyph(&CHEVRON_UP, 13.0, p.t.text_secondary)
                    } else {
                        glyph(&CHEVRON_DOWN, 13.0, p.t.text_secondary)
                    }),
            ),
    );
    if s.auth_advanced {
        server_section = server_section.child(server);
    }
    form = form.child(server_section);

    let mut card = col()
        .padding(if p.mobile { 20.0 } else { 24.0 })
        .gap(if p.mobile { 18.0 } else { 16.0 })
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .shadow(0.0, 10.0, p.t.shadow_soft)
        .child(form);
    card = if p.mobile {
        card.w((p.width - 36.0).max(280.0)).max_w(p.width)
    } else {
        card.w_full().max_w(420.0)
    };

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

    let mut stack = col().w_full().max_w(420.0).gap(14.0);
    if let Some(notice) = &s.notice {
        stack = stack.child(notice_banner(notice, p));
    }
    stack = stack.child(card);

    // A short form stays centred; a tall one (error, confirmation, server field) scrolls
    // rather than clipping at a 600 pt window.
    let body = col()
        .w_full()
        .min_h((p.height - 56.0).max(0.0))
        .center()
        .child(stack);
    let right = col()
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .w_full()
        .fill(p.t.bg)
        .child(scroll_page_pad("auth-scroll", body, &s.scroll, 24.0));

    let mut root = row().w_full().h_full().fill(p.t.bg);
    // Below roughly 900 pt the split leaves too little room for both panels; the form
    // takes the full width there.
    if p.width >= 900.0 {
        root = root.child(auth_art(p));
    }
    root.child(right)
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
