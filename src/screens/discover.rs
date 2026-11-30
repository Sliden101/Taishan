use crate::plugins::{InstalledPlugin, PluginMeta};
use crate::prelude::*;
use crate::source_index::{IndexEntry, IndexStatus};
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
    if let Some(previous) = plugin.previous.as_ref() {
        details = details.child(
            text(format!("Previous {}", previous.version))
                .key(format!(
                    "source-previous-{}-{}",
                    plugin.id, previous.version
                ))
                .font(TextStyle::new(10.0, 450.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }
    if !plugin.history.is_empty() {
        let mut versions = plugin.history.clone();
        versions.push(plugin.version.clone());
        details = details.child(
            text(format!("Versions: {}", versions.join(" · ")))
                .key(format!("source-history-{}", plugin.id))
                .font(TextStyle::new(9.5, 400.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }
    if let Some(meta) = update {
        details = details.child(
            text(format!("Update {} to {}", plugin.version, meta.version))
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
    plugin: &InstalledPlugin,
    update_version: Option<&str>,
    previous_version: Option<&str>,
    p: Paint,
    browse_width: f32,
) -> El {
    let id = plugin.id.as_str();
    let name = plugin.name.as_str();
    let browse_plugin = plugin.clone();
    let update_id = id.to_string();
    let remove_id = id.to_string();
    let rollback_id = id.to_string();
    let mut actions = row()
        .w_full()
        .flex_wrap()
        .gap(8.0)
        .child(primary_button_sized(
            "Browse",
            &format!("source-browse-{id}"),
            p,
            browse_width,
            move |s: &mut State| s.open_source_from(Screen::Discover, browse_plugin.clone()),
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
    if let Some(version) = previous_version {
        actions = actions.child(
            quiet_button(
                "Rollback",
                &format!("source-rollback-{id}"),
                p,
                move |s: &mut State| s.rollback_plugin(&rollback_id),
            )
            .label(format!("Roll back {name} to {version}")),
        );
    }
    actions.child(quiet_button(
        "Remove",
        &format!("source-remove-{id}"),
        p,
        move |s: &mut State| s.remove_plugin(&remove_id),
    ))
}

fn target_supported(entry: &IndexEntry) -> bool {
    if entry.targets.is_empty() {
        return true;
    }
    if cfg!(target_arch = "wasm32") {
        entry.targets.iter().any(|target| target == "web")
    } else {
        entry.targets.iter().any(|target| target == "native")
    }
}

fn target_mismatch_label() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "Desktop only"
    } else {
        "Web only"
    }
}

fn curated_entry(entry: &IndexEntry, p: Paint) -> El {
    let mut details = col().grow(1.0).min_w(0.0).gap(2.0).child(
        row()
            .w_full()
            .gap(6.0)
            .center_y()
            .child(
                text(entry.name.clone())
                    .font(TextStyle::new(13.0, 650.0))
                    .color(p.t.text)
                    .truncate()
                    .grow(1.0),
            )
            .child(if entry.status == IndexStatus::Active {
                text("").font(TextStyle::new(10.0, 400.0))
            } else {
                pill(entry.status.label(), p)
            }),
    );
    let mut meta = entry.lang_label.clone();
    if !entry.site.is_empty() {
        if !meta.is_empty() {
            meta.push_str(" · ");
        }
        meta.push_str(&entry.site);
    }
    if !meta.is_empty() {
        details = details.child(
            text(meta)
                .font(TextStyle::new(10.5, 400.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }
    if !entry.description.is_empty() {
        details = details.child(
            text(entry.description.clone())
                .font(TextStyle::new(11.5, 400.0).lh(17.0))
                .color(p.t.text_secondary)
                .wrap()
                .w_full(),
        );
    }
    if !entry.tags.is_empty() {
        details = details.child(
            text(entry.tags.join(" · "))
                .font(TextStyle::new(10.5, 450.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }
    let mut snapshot = Vec::new();
    if !entry.version.is_empty() {
        snapshot.push(format!("v{}", entry.version));
    }
    if !entry.platforms.is_empty() {
        snapshot.push(entry.platforms.join(", "));
    }
    if !snapshot.is_empty() {
        details = details.child(
            text(snapshot.join(" · "))
                .font(TextStyle::new(10.0, 400.0))
                .color(p.t.text_secondary)
                .truncate(),
        );
    }

    let id = entry.id.clone();
    let name = entry.name.clone();
    let action = if !entry.status.installable() {
        text("Unavailable")
            .key(format!("curated-unavailable-{}", entry.id))
            .font(TextStyle::new(11.0, 500.0))
            .color(p.t.text_secondary)
    } else if !target_supported(entry) {
        text(target_mismatch_label())
            .key(format!("curated-target-mismatch-{}", entry.id))
            .font(TextStyle::new(11.0, 500.0))
            .color(p.t.text_secondary)
    } else {
        primary_button_sized(
            "Install",
            &format!("curated-install-{id}"),
            p,
            if p.mobile { 118.0 } else { 92.0 },
            move |s: &mut State| s.install_curated_source(&id),
        )
        .label(format!("Install {name}"))
    };

    if p.mobile {
        col()
            .key(format!("curated-entry-{}", entry.id))
            .w_full()
            .padding(10.0)
            .gap(9.0)
            .radius(radius::MD)
            .fill(p.t.control_track)
            .child(details)
            .child(action)
    } else {
        row()
            .key(format!("curated-entry-{}", entry.id))
            .w_full()
            .min_h(54.0)
            .padding(10.0)
            .gap(12.0)
            .center_y()
            .radius(radius::MD)
            .fill(p.t.control_track)
            .child(details)
            .child(action)
    }
}

fn curated_sources(s: &State, p: Paint) -> El {
    let mut body = col().w_full().gap(8.0);
    if let Some(index) = &s.source_index {
        let mut heading = row().w_full().gap(8.0).center_y().child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(format!("{} curated sources", index.sources.len()))
                        .font(TextStyle::new(12.0, 600.0))
                        .color(p.t.text),
                )
                .child(
                    text(format!(
                        "{} · last updated {}",
                        if s.source_index_fetched_url.is_empty() {
                            &s.source_index_url
                        } else {
                            &s.source_index_fetched_url
                        },
                        ago(s.source_index_fetched_at)
                    ))
                    .font(TextStyle::new(10.0, 400.0).mono())
                    .color(p.t.text_secondary)
                    .truncate(),
                ),
        );
        heading = heading.child(refresh_button(
            "Refresh",
            "curated-refresh",
            p,
            s.source_index_loading,
            refresh_curated,
        ));
        body = body.child(heading);
        if s.source_index_loading {
            body = body.child(loading_row(p, "Refreshing curated sources…"));
        }
        if let Some(error) = &s.source_index_error {
            body = body.child(error_banner(error, p).key("curated-error"));
        }

        let installed = s
            .profile
            .sources
            .installed()
            .iter()
            .map(|plugin| plugin.id.as_str())
            .collect::<Vec<_>>();
        let entries = index
            .sources
            .iter()
            .filter(|entry| !installed.contains(&entry.id.as_str()))
            .collect::<Vec<_>>();
        if entries.is_empty() {
            body = body.child(
                text(if index.sources.is_empty() {
                    "The curated index is empty. Add a source link or repository below."
                } else {
                    "Everything in the curated index is installed."
                })
                .key("curated-empty")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
            );
        }
        for entry in entries {
            body = body.child(curated_entry(entry, p));
        }
    } else {
        body = body.child(
            text("Browse a reviewed list of source links. Taishan fetches it only when you ask, and keeps the last successful list for offline browsing.")
                .font(TextStyle::new(12.0, 400.0).lh(18.0))
                .color(p.t.text_secondary)
                .wrap()
                .w_full(),
        );
        if s.source_index_loading {
            body = body.child(loading_row(p, "Loading curated sources…"));
        } else {
            body = body.child(primary_button_sized(
                "Browse curated sources",
                "curated-browse",
                p,
                190.0,
                refresh_curated,
            ));
        }
        if let Some(error) = &s.source_index_error {
            body = body.child(error_banner(error, p).key("curated-error"));
            if !s.source_index_loading {
                body = body.child(quiet_button("Retry", "curated-retry", p, refresh_curated));
            }
        }
    }
    card_section(p, "Curated sources", body)
}

fn source_summary() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "Sources run in a sandboxed browser Worker. Taishan installs a source package that talks to the reader over a small JSON protocol, so a broken scraper cannot take the reader down."
    } else {
        "Sources are native Rust programs. Taishan installs one executable per source and talks to it over a small JSON protocol, so a broken scraper cannot take the reader down."
    }
}

fn refresh_curated(s: &mut State) {
    if !s.source_index_loading {
        s.request_source_index();
    }
}

fn refresh_repositories(s: &mut State) {
    if !s.manifest_job.is_pending() {
        s.request_manifest();
    }
}

fn refresh_button(label: &str, key: &str, p: Paint, loading: bool, on: fn(&mut State)) -> El {
    if loading {
        el().key(key)
            .role("button")
            .label(format!("{label}, in progress"))
            .disabled(true)
            .h(34.0)
            .px(14.0)
            .center()
            .radius(radius::SM)
            .fill(p.t.control_track.alpha(0.5))
            .child(
                text("Refreshing…")
                    .font(TextStyle::new(12.0, 550.0))
                    .color(p.t.text_secondary),
            )
    } else {
        quiet_button(label, key, p, on)
    }
}

/// One primary path before any source exists: curated install or a repository, without the four
/// separate empty sections the full management screen needs.
fn first_run_sources(s: &State, p: Paint) -> El {
    let mut body = col().w_full().gap(10.0).child(
        text("No sources are installed yet. Browse curated sources, paste a source link, or add a repository you trust.")
            .font(TextStyle::new(12.0, 400.0).lh(18.0))
            .color(p.t.text_secondary)
            .wrap()
            .w_full(),
    );
    if s.source_index_loading {
        body = body.child(loading_row(p, "Loading curated sources…"));
    } else {
        body = body.child(primary_button(
            "Browse curated sources",
            "curated-browse",
            p,
            true,
            refresh_curated,
        ));
    }
    if let Some(error) = &s.source_index_error {
        body = body.child(error_banner(error, p).key("curated-error"));
        if !s.source_index_loading {
            body = body.child(quiet_button("Retry", "curated-retry", p, refresh_curated));
        }
    }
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
    body = body.child(field_label("Or paste a source link", p)).child(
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
    );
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
    body = body.child(field_label("Or add a repository", p));
    if p.mobile {
        body = body
            .child(repo_input)
            .child(row().w_full().gap(8.0).child(primary_button_sized(
                "Add repository",
                "repo-add",
                p,
                130.0,
                |s: &mut State| s.add_repository(),
            )));
    } else {
        body = body.child(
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
                )),
        );
    }
    card_section(p, "Add your first source", body)
}

pub(crate) fn discover(s: &State, p: Paint) -> El {
    let installed_ids = s
        .profile
        .sources
        .installed()
        .iter()
        .map(|p| p.id.as_str())
        .collect::<Vec<_>>();
    let mut content = col().w_full().gap(18.0);

    content = content.child(
        col()
            .w_full()
            .gap(6.0)
            .child(
                text("Source plugins")
                    .font(title_font(if p.mobile { 21.0 } else { 24.0 }))
                    .color(p.t.text),
            )
            .child(
                text(source_summary())
                    .font(TextStyle::new(13.0, 400.0).lh(20.0))
                    .color(p.t.text_secondary)
                    .wrap()
                    .w_full(),
            ),
    );

    if let Some(notice) = &s.notice {
        content = content.child(notice_banner(notice, p));
    }

    let first_run = s.profile.sources.repositories().is_empty()
        && s.profile.sources.installed().is_empty()
        && s.profile.sources.view().available().next().is_none()
        && s.source_index.is_none();
    if first_run {
        content = content.child(first_run_sources(s, p));
        return scroll_page_pad(
            "discover-scroll",
            content,
            &s.scroll,
            if p.mobile { 16.0 } else { 28.0 },
        );
    }

    content = content.child(curated_sources(s, p));

    let mut repositories = col().w_full().gap(6.0);
    if s.profile.sources.repositories().is_empty() {
        repositories = repositories.child(
            text("No repositories yet. A source link adds one automatically.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, url) in s.profile.sources.repositories().iter().enumerate() {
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
                .child(reader_glyph_button(
                    "Remove repository",
                    &CLOSE,
                    &format!("repo-remove-{i}"),
                    p,
                    move |s: &mut State| {
                        if let Some(url) = s.profile.sources.repositories().get(i).cloned() {
                            s.remove_repository(&url);
                        }
                    },
                )),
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
                .child(refresh_button(
                    "Refresh",
                    "repo-refresh",
                    p,
                    s.manifest_job.is_pending(),
                    refresh_repositories,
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
                .child(refresh_button(
                    "Refresh",
                    "repo-refresh",
                    p,
                    s.manifest_job.is_pending(),
                    refresh_repositories,
                )),
        );
    }
    repositories = repositories.child(row().w_full().gap(8.0).child(
        if s.profile.sources.view().available().next().is_none() {
            text("").font(TextStyle::new(11.0, 400.0))
        } else {
            text(format!(
                "{} available",
                s.profile.sources.view().catalog_count()
            ))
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
    if s.profile.sources.installed().is_empty() {
        installed = installed.child(
            text("No sources installed.")
                .font(TextStyle::new(12.0, 400.0))
                .color(p.t.text_secondary),
        );
    }
    for (i, plugin) in s.profile.sources.installed().iter().enumerate() {
        let initial = plugin
            .name
            .chars()
            .next()
            .unwrap_or('S')
            .to_uppercase()
            .to_string();
        let update = s.update_candidate(plugin);
        let update_version = update.as_ref().map(|meta| meta.version.as_str());
        let previous_version = plugin
            .previous
            .as_ref()
            .map(|previous| previous.version.as_str());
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
                    plugin,
                    update_version,
                    previous_version,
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
                    plugin,
                    update_version,
                    previous_version,
                    p,
                    80.0,
                ))
        };
        installed = installed.child(entry);
    }
    content = content.child(card_section(p, "Installed sources", installed));

    let available = s
        .profile
        .sources
        .view()
        .available()
        .filter(|p| !installed_ids.contains(&p.id.as_str()))
        .collect::<Vec<_>>();
    let mut available_list = col().w_full().gap(4.0);
    if available.is_empty() {
        available_list = available_list.child(
            text(if s.profile.sources.repositories().is_empty() {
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
                .child(if cfg!(target_arch = "wasm32") {
                    if plugin.wasm.is_some() {
                        quiet_button(
                            "Install",
                            &format!("source-install-{id}"),
                            p,
                            move |s: &mut State| s.install_catalog_plugin(&id),
                        )
                    } else {
                        text("Desktop only")
                            .key(format!("source-desktop-only-{id}"))
                            .font(TextStyle::new(11.0, 500.0))
                            .color(p.t.text_secondary)
                    }
                } else if plugin.binary_url().is_some() {
                    quiet_button(
                        "Install",
                        &format!("source-install-{id}"),
                        p,
                        move |s: &mut State| s.install_catalog_plugin(&id),
                    )
                } else {
                    text("Web only")
                        .key(format!("source-web-only-{id}"))
                        .font(TextStyle::new(11.0, 500.0))
                        .color(p.t.text_secondary)
                }),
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
