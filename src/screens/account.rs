use crate::prelude::*;
use crate::store::ThemeMode;
use crate::ui::*;

pub(crate) fn account(s: &State, p: Paint) -> El {
    let signed_in = s.profile.signed_in();
    let deleting = signed_in && s.deleting();
    let user = s
        .profile
        .username
        .clone()
        .unwrap_or_else(|| "Reader".into());
    let initial = user.chars().next().unwrap_or('R').to_ascii_uppercase();
    let themes = [
        ("System", "account-theme-system", ThemeMode::System),
        ("Light", "account-theme-light", ThemeMode::Light),
        ("Dark", "account-theme-dark", ThemeMode::Dark),
    ];
    let actions = if signed_in {
        let mut actions = row().gap(8.0).child(primary_button_sized(
            if matches!(s.sync_state, SyncState::Syncing | SyncState::SigningIn) {
                "Syncing…"
            } else {
                "Sync now"
            },
            "account-sync",
            p,
            120.0,
            |s: &mut State| s.request_sync(),
        ));
        if s.sign_out_confirm {
            actions = actions
                .child(quiet_button(
                    "Sign out",
                    "account-signout-confirm",
                    p,
                    |s: &mut State| {
                        s.sign_out_confirm = false;
                        s.sign_out();
                    },
                ))
                .child(quiet_button(
                    "Cancel",
                    "account-signout-cancel",
                    p,
                    |s: &mut State| s.sign_out_confirm = false,
                ));
        } else {
            actions = actions.child(quiet_button(
                "Sign out",
                "account-signout",
                p,
                |s: &mut State| {
                    s.delete_confirm = false;
                    s.sign_out_confirm = true;
                },
            ));
        }
        actions
    } else {
        row().gap(8.0).child(primary_button_sized(
            "Sign in",
            "account-signin",
            p,
            120.0,
            |s: &mut State| s.screen = Screen::Auth,
        ))
    };
    let delete_row = if signed_in && !deleting && !s.sign_out_confirm {
        let mut controls = row().gap(8.0);
        if s.delete_confirm {
            controls = controls
                .child(quiet_button(
                    "Delete account",
                    "account-delete-confirm",
                    p,
                    |s: &mut State| {
                        s.delete_confirm = false;
                        s.sign_out_confirm = false;
                        s.delete_account();
                    },
                ))
                .child(quiet_button(
                    "Cancel",
                    "account-delete-cancel",
                    p,
                    |s: &mut State| s.delete_confirm = false,
                ));
        } else {
            controls = controls.child(quiet_button(
                "Delete account",
                "account-delete",
                p,
                |s: &mut State| {
                    s.sign_out_confirm = false;
                    s.delete_confirm = true;
                },
            ));
        }
        Some(controls)
    } else {
        None
    };

    let mut identity = row()
        .gap(14.0)
        .center_y()
        .child(
            el().size(48.0, 48.0)
                .radius(24.0)
                .fill(p.accent)
                .center()
                .child(
                    text(initial.to_string())
                        .font(TextStyle::new(19.0, 700.0))
                        .color(p.accent_text),
                ),
        )
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(if signed_in {
                        format!("@{user}")
                    } else {
                        "Reading offline".into()
                    })
                    .font(TextStyle::new(18.0, 650.0))
                    .color(p.t.text)
                    .truncate(),
                )
                .child(
                    text(if signed_in {
                        format!("{} · {}", s.profile.device_name, s.profile.server)
                    } else {
                        "Sign in to sync your shelf and place".into()
                    })
                    .font(TextStyle::new(11.5, 400.0))
                    .color(p.t.text_secondary)
                    .truncate(),
                ),
        );
    if signed_in {
        identity = identity.child(el().size(8.0, 8.0).radius(4.0).fill(status_color(s, p)));
    }

    let mut account_card = col()
        .key("account-panel")
        .w_full()
        .padding(22.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(identity);
    if signed_in {
        account_card = account_card
            .child(el().h(1.0).w_full().fill(p.line))
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .child(sync_stat(
                        "Last sync",
                        match s.profile.last_sync_at {
                            Some(at) => ago(at),
                            None => "Never".into(),
                        },
                        p.t.text,
                        p,
                    ))
                    .child(sync_stat(
                        "From",
                        s.profile
                            .last_sync_device
                            .clone()
                            .unwrap_or_else(|| "—".into()),
                        p.t.text,
                        p,
                    ))
                    .child(sync_stat("Status", s.sync_label(), status_color(s, p), p)),
            )
            .child(el().h(1.0).w_full().fill(p.line))
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text("Sync server")
                            .font(TextStyle::new(10.5, 600.0))
                            .color(p.t.text_secondary),
                    )
                    .child(
                        text(s.profile.server.clone())
                            .font(TextStyle::new(12.0, 450.0).mono())
                            .color(p.t.text)
                            .truncate(),
                    ),
            );
    }
    account_card = account_card.child(actions);
    if signed_in {
        account_card = account_card.child(text("Progress is merged last-write-wins per story, so two devices can read the same serial without losing a chapter.").font(TextStyle::new(10.5, 400.0)).color(p.t.text_secondary).wrap().w_full());
    }
    if let Some(delete_row) = delete_row {
        account_card = account_card.child(delete_row);
    }
    if deleting {
        account_card = account_card.child(
            text("Deleting your account…")
                .font(TextStyle::new(10.5, 500.0))
                .color(p.t.text_secondary),
        );
    }
    if signed_in && s.delete_confirm {
        account_card = account_card.child(
            text("Deleting the account removes the signed-in profile and every synced shelf and reading position. This cannot be undone.")
                .font(TextStyle::new(10.5, 450.0))
                .color(if p.dark {
                    oklch(0.78, 0.1, 30.0)
                } else {
                    oklch(0.48, 0.16, 30.0)
                })
                .wrap()
                .w_full(),
        );
    }

    let prefs = col()
        .w_full()
        .padding(22.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            text("Reading preferences")
                .font(TextStyle::new(15.0, 650.0))
                .color(p.t.text),
        )
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(
                    col()
                        .w_full()
                        .gap(2.0)
                        .child(
                            text("Theme")
                                .font(TextStyle::new(12.5, 500.0))
                                .color(p.t.text),
                        )
                        .child(
                            text("Follow the system or choose a fixed appearance.")
                                .font(TextStyle::new(10.5, 400.0))
                                .color(p.t.text_secondary)
                                .wrap(),
                        ),
                )
                .child(segmented(&themes, s.profile.theme_mode(), p, |s, mode| {
                    s.set_theme_mode(mode)
                })),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(typography_controls(s, p));

    let mut content = col().w_full().max_w(720.0).gap(20.0);
    if let Some(notice) = &s.notice {
        content = content.child(notice_banner(notice, p));
    }
    if let SyncState::Error(message) = &s.sync_state {
        content = content.child(error_banner(message, p));
    }
    let content = content.child(account_card).child(prefs);
    let motion = s.scroll.clone();
    kinetic_wheel(
        col()
            .key("account-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
        "account-scroll",
    )
    .on_scroll_offset(move |at| motion.borrow_mut().track("account-scroll", at))
    .child(
        col()
            .w_full()
            .items_center()
            .padding(if p.mobile { 16.0 } else { 28.0 })
            .child(content),
    )
}

/// One equal-width sync stat. The grow/min_w pair lets a long device name truncate instead of
/// pushing the row past the card on a phone.
fn sync_stat(label: &str, value: String, color: Color, p: Paint) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(
            text(label)
                .font(TextStyle::new(10.5, 600.0))
                .color(p.t.text_secondary),
        )
        .child(
            text(value)
                .font(TextStyle::new(12.0, 450.0))
                .color(color)
                .truncate(),
        )
}
