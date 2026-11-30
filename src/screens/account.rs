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
    let actions = row()
        .gap(8.0)
        .child(primary_button_sized(
            if matches!(s.sync_state, SyncState::Syncing | SyncState::SigningIn) {
                "Syncing…"
            } else {
                "Sync now"
            },
            "account-sync",
            p,
            120.0,
            |s: &mut State| s.request_sync(),
        ))
        .child(if signed_in {
            quiet_button("Sign out", "account-signout", p, |s: &mut State| {
                s.sign_out()
            })
        } else {
            quiet_button("Sign in", "account-signin", p, |s: &mut State| {
                s.screen = Screen::Auth
            })
        });
    let delete_row = if signed_in && !deleting {
        let mut controls = row().gap(8.0);
        if s.delete_confirm {
            controls = controls
                .child(quiet_button(
                    "Delete account",
                    "account-delete-confirm",
                    p,
                    |s: &mut State| s.delete_account(),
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
                |s: &mut State| s.delete_confirm = true,
            ));
        }
        Some(controls)
    } else {
        None
    };

    let mut account_card = col()
        .key("account-panel")
        .w_full()
        .padding(22.0)
        .gap(14.0)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .child(
            row().gap(14.0).center_y()
                .child(el().size(48.0, 48.0).radius(24.0).fill(p.accent).center()
                    .child(text(initial.to_string()).font(TextStyle::new(19.0, 700.0)).color(p.accent_text)))
                .child(
                    col().gap(2.0).grow(1.0)
                        .child(text(if signed_in { format!("@{user}") } else { "Reading offline".into() }).font(TextStyle::new(18.0, 650.0)).color(p.t.text))
                        .child(text(if signed_in { format!("{} · {}", s.profile.device_name, s.profile.server) } else { "Sign in to sync your shelf and place".into() }).font(TextStyle::new(11.5, 400.0)).color(p.t.text_secondary).truncate()),
                )
                .child(el().size(8.0, 8.0).radius(4.0).fill(status_color(s, p))),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(
            row().w_full().justify_between().center_y()
                .child(
                    col().gap(2.0)
                        .child(text("Last sync").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(match s.profile.last_sync_at { Some(at) => ago(at), None => "Never".into() }).font(TextStyle::new(12.0, 450.0)).color(p.t.text)),
                )
                .child(
                    col().gap(2.0).items_end()
                        .child(text("From").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(s.profile.last_sync_device.clone().unwrap_or_else(|| "—".into())).font(TextStyle::new(12.0, 450.0)).color(p.t.text)),
                )
                .child(
                    col().gap(2.0).items_end()
                        .child(text("Status").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                        .child(text(s.sync_label()).font(TextStyle::new(12.0, 450.0)).color(status_color(s, p))),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(
            col().gap(4.0)
                .child(text("Sync server").font(TextStyle::new(10.5, 600.0)).color(p.t.text_secondary))
                .child(text(s.profile.server.clone()).font(TextStyle::new(12.0, 450.0).mono()).color(p.t.text).truncate()),
        )
        .child(actions)
        .child(text("Progress is merged last-write-wins per story, so two devices can read the same serial without losing a chapter.").font(TextStyle::new(10.5, 400.0)).color(p.t.text_secondary).wrap().w_full());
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
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text("Appearance")
                                .font(TextStyle::new(12.5, 500.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(if p.dark {
                                "Dark reader"
                            } else {
                                "Paper reader"
                            })
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary),
                        ),
                )
                .child(switch("prefs-theme", "Dark reader", p.dark, p, {
                    let target = if p.dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    move |s: &mut State| s.set_theme_mode(target)
                })),
        )
        .child(el().h(1.0).w_full().fill(p.line))
        .child(typography_controls(s, p));

    let mut content = col().w_full().max_w(720.0).gap(20.0);
    if let Some(notice) = &s.notice {
        content = content.child(notice_banner(notice, p));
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
