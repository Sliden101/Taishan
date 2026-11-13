use crate::plugins::{InstalledPlugin, PluginMeta};
use crate::prelude::*;
use crate::ui::*;

fn installed_details(plugin: &InstalledPlugin, update: Option<&PluginMeta>, p: Paint) -> El {
    let mut details = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(
            text(plugin.name.clone())
                .font(TextStyle::new(12.5, 600.0))
                .color(p.t.text)
                .truncate(),
        )
        .child(
            text(format!(
                "{} · {} · {}",
                plugin.lang, plugin.version, plugin.site
            ))
            .font(TextStyle::new(10.5, 400.0))
            .color(p.t.text_secondary)
            .truncate(),
        );
    if let Some(meta) = update {
        details = details.child(
            text(format!("Update {} → {}", plugin.version, meta.version))
                .key(format!(
                    "source-update-status-{}-{}-{}",
                    plugin.id, plugin.version, meta.version
                ))
                .font(TextStyle::new(10.5, 500.0))
                .color(p.accent)
                .truncate(),
        );
    }
    details
}

fn installed_actions(
    id: &str,
    name: &str,
    update_version: Option<&str>,
    p: Paint,
    browse_width: f32,
) -> El {
    let browse_id = id.to_string();
    let update_id = id.to_string();
    let remove_id = id.to_string();
    let mut actions = row().w_full().gap(8.0).child(primary_button_sized(
        "Browse",
        &format!("source-browse-{id}"),
        p,
        browse_width,
        move |s: &mut State| s.open_source_by_id(&browse_id),
    ));
    if let Some(version) = update_version {
        actions = actions.child(
            primary_button_sized(
                "Update",
                &format!("source-update-{id}"),
                p,
                84.0,
                move |s: &mut State| s.update_catalog_plugin(&update_id),
            )
            .label(format!("Update {name} to {version}")),
        );
    }
    actions.child(quiet_button(
        "Remove",
        &format!("source-remove-{id}"),
        p,
        move |s: &mut State| s.remove_plugin(&remove_id),
    ))
}

pub(crate) fn discover(s: &State, p: Paint) -> El {
    let installed_ids = s
        .profile
        .plugins
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>();
    let mut content = col().w_full().gap(18.0);

    content = content.child(
        col().w_full().gap(6.0)
            .child(
                text("Source plugins")
                    .font(title_font(if p.mobile { 21.0 } else { 24.0 }))
                    .color(p.t.text),
            )
            .child(
                text("Sources are native Rust programs. Taishan installs one executable per source and talks to it over a small JSON protocol, so a broken scraper cannot take the reader down.")
                    .font(TextStyle::new(13.0, 400.0).lh(20.0))
                    .color(p.t.text_secondary)
                    .wrap()
                    .w_full(),
            ),
    );

    if let Some(notice) = &s.notice {
        content = content.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(radius::SM)
                .gap(8.0)
                .fill(p.t.control_track)
                .child(
                    text(notice.clone())
                        .font(TextStyle::new(11.5, 450.0))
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
                ),
        );
    }

    let mut repositories = col().w_full().gap(6.0);
    if s.profile.repositories.is_empty() {
        repositories = repositories.child(
            text("No repositories yet. A source link adds one automatically.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, url) in s.profile.repositories.iter().enumerate() {
        repositories = repositories.child(
            row()
                .key(format!("repo-{i}"))
                .w_full()
                .h(34.0)
                .gap(8.0)
                .center_y()
                .px(10.0)
                .radius(radius::SM)
                .fill(p.t.control_track)
                .child(
                    text(url.clone())
                        .font(TextStyle::new(11.0, 450.0).mono())
                        .color(p.t.text_secondary)
                        .truncate()
                        .grow(1.0),
                )
                .child(
                    el().key(format!("repo-remove-{i}"))
                        .role("button")
                        .label("Remove repository")
                        .size(22.0, 22.0)
                        .center()
                        .radius(radius::SM)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .on_press(move |s: &mut State| {
                            s.remove_repository(
                                &s.profile.repositories
                                    [i.min(s.profile.repositories.len().saturating_sub(1))]
                                .clone(),
                            )
                        })
                        .child(
                            text("×")
                                .font(TextStyle::new(14.0, 500.0))
                                .color(p.t.text_secondary),
                        ),
                ),
        );
    }
    let repo_input = text_input(&s.discover_repo, TextStyle::new(13.0, 400.0))
        .key("repo-url")
        .single_line()
        .grow(1.0)
        .h(40.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder("https://example.com/plugins.min.json", p.t.text_secondary)
        .on_edit(|s: &mut State| &mut s.discover_repo)
        .on_submit(|s: &mut State, _| s.add_repository());
    if p.mobile {
        repositories = repositories.child(repo_input).child(
            row()
                .w_full()
                .gap(8.0)
                .child(primary_button_sized(
                    "Add repository",
                    "repo-add",
                    p,
                    130.0,
                    |s: &mut State| s.add_repository(),
                ))
                .child(quiet_button(
                    "Refresh",
                    "repo-refresh",
                    p,
                    |s: &mut State| s.request_manifest(),
                )),
        );
    } else {
        repositories = repositories.child(
            row()
                .w_full()
                .gap(8.0)
                .child(repo_input)
                .child(primary_button_sized(
                    "Add",
                    "repo-add",
                    p,
                    74.0,
                    |s: &mut State| s.add_repository(),
                ))
                .child(quiet_button(
                    "Refresh",
                    "repo-refresh",
                    p,
                    |s: &mut State| s.request_manifest(),
                )),
        );
    }
    repositories = repositories.child(row().w_full().gap(8.0).child(
        if s.plugin_catalog.is_empty() {
            text("").font(TextStyle::new(11.0, 400.0))
        } else {
            text(format!("{} available", s.plugin_catalog.len()))
                .font(TextStyle::new(11.0, 400.0))
                .color(p.t.text_secondary)
        },
    ));
    let link_input = text_input(&s.discover_link, TextStyle::new(13.0, 400.0))
        .key("source-link")
        .single_line()
        .grow(1.0)
        .h(40.0)
        .padding(12.0)
        .radius(radius::MD)
        .fill(p.t.control_track)
        .color(p.t.text)
        .placeholder(
            "https://example.com/plugins.min.json#source-id",
            p.t.text_secondary,
        )
        .on_edit(|s: &mut State| &mut s.discover_link)
        .on_submit(|s: &mut State, _| s.install_source_link());
    content = content.child(card_section(
        p,
        "Add a source link",
        col()
            .w_full()
            .gap(8.0)
            .child(
                text("Paste a shareable source link. Taishan adds its repository and installs the named source in one step.")
                    .font(TextStyle::new(12.0, 400.0).lh(18.0))
                    .color(p.t.text_secondary)
                    .wrap()
                    .w_full(),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(link_input)
                    .child(primary_button_sized(
                        "Install source",
                        "source-link-install",
                        p,
                        132.0,
                        |s: &mut State| s.install_source_link(),
                    )),
            ),
    ));

    content = content.child(card_section(p, "Advanced: repositories", repositories));

    let mut installed = col().w_full().gap(4.0);
    if s.profile.plugins.is_empty() {
        installed = installed.child(
            text("No sources installed.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, plugin) in s.profile.plugins.iter().enumerate() {
        let id = plugin.id.clone();
        let initial = plugin
            .name
            .chars()
            .next()
            .unwrap_or('S')
            .to_uppercase()
            .to_string();
        let update = s.update_candidate(plugin);
        let update_version = update.as_ref().map(|meta| meta.version.as_str());
        let entry = if p.mobile {
            col()
                .key(format!("installed-{i}"))
                .w_full()
                .padding(10.0)
                .gap(9.0)
                .radius(radius::MD)
                .fill(p.t.control_track)
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .center_y()
                        .child(
                            el().size(30.0, 30.0)
                                .radius(8.0)
                                .fill(p.accent)
                                .center()
                                .child(
                                    text(initial)
                                        .font(TextStyle::new(13.0, 700.0))
                                        .color(p.accent_text),
                                ),
                        )
                        .child(installed_details(plugin, update.as_ref(), p)),
                )
                .child(installed_actions(
                    &id,
                    &plugin.name,
                    update_version,
                    p,
                    118.0,
                ))
        } else {
            row()
                .key(format!("installed-{i}"))
                .w_full()
                .min_h(48.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.control_track)
                .child(
                    el().size(30.0, 30.0)
                        .radius(8.0)
                        .fill(p.accent)
                        .center()
                        .child(
                            text(initial)
                                .font(TextStyle::new(13.0, 700.0))
                                .color(p.accent_text),
                        ),
                )
                .child(installed_details(plugin, update.as_ref(), p))
                .child(installed_actions(
                    &id,
                    &plugin.name,
                    update_version,
                    p,
                    80.0,
                ))
        };
        installed = installed.child(entry);
    }
    content = content.child(card_section(p, "Installed sources", installed));

    let available = s
        .plugin_catalog
        .iter()
        .filter(|p| !installed_ids.contains(&p.id.as_str()))
        .collect::<Vec<_>>();
    let mut available_list = col().w_full().gap(4.0);
    if available.is_empty() {
        available_list = available_list.child(
            text(if s.profile.repositories.is_empty() {
                "Install a source link or add a repository to see sources."
            } else {
                "Everything in the configured repositories is installed."
            })
            .font(TextStyle::new(12.0, 400.0))
            .color(p.t.text_secondary),
        );
    }
    for (i, plugin) in available.iter().enumerate() {
        let id = plugin.id.clone();
        available_list = available_list.child(
            row()
                .key(format!("available-{i}"))
                .w_full()
                .min_h(44.0)
                .padding(10.0)
                .gap(12.0)
                .center_y()
                .radius(radius::MD)
                .fill(p.t.card.alpha(0.0))
                .hover(p.t.hover)
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(
                            text(plugin.name.clone())
                                .font(TextStyle::new(12.5, 600.0))
                                .color(p.t.text),
                        )
                        .child(
                            text(format!(
                                "{} · {} · {}",
                                plugin.lang, plugin.version, plugin.site
                            ))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(p.t.text_secondary)
                            .truncate(),
                        ),
                )
                .child(quiet_button(
                    "Install",
                    &format!("source-install-{id}"),
                    p,
                    move |s: &mut State| s.install_catalog_plugin(&id),
                )),
        );
    }
    content = content.child(card_section(p, "Available sources", available_list));

    scroll_page_pad(
        "discover-scroll",
        content,
        &s.scroll,
        if p.mobile { 16.0 } else { 28.0 },
    )
}
