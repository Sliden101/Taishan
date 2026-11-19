//! Source catalog: repositories, available sources with provenance, installed sources, update
//! history, and the staged source-link transaction. It performs no I/O; callers execute the
//! returned effects.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::plugins::{
    InstalledPlugin, ManifestResult, PluginMeta, PluginVersion, SourceLink, version_is_newer,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SourceCatalog {
    #[serde(default)]
    repositories: Vec<String>,
    #[serde(default, rename = "plugins")]
    installed: Vec<InstalledPlugin>,
    #[serde(skip)]
    available: BTreeMap<String, AvailableSource>,
    #[serde(skip)]
    pending: Option<PendingLink>,
}

#[derive(Clone, Debug)]
struct AvailableSource {
    meta: PluginMeta,
    origin: String,
}

#[derive(Clone, Debug)]
struct PendingLink {
    link: SourceLink,
    staged: Option<ManifestResult>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CatalogFlow {
    pub notice: Option<String>,
    pub save: bool,
    pub effects: Vec<CatalogEffect>,
}

#[derive(Clone, Debug)]
pub(crate) enum CatalogEffect {
    FetchManifests(Vec<String>),
    FetchLink(SourceLink),
    Install(PluginMeta),
    Update(PluginMeta),
}

#[derive(Clone, Debug)]
pub(crate) enum CatalogChange {
    AddRepository(String),
    RemoveRepository(String),
    RefreshManifests,
    ManifestsFetched(ManifestResult),
    StartLink(SourceLink),
    LinkFetched {
        link: SourceLink,
        result: ManifestResult,
    },
    InstallFromCatalog(String),
    Installed(InstalledPlugin),
    InstallFailed {
        id: String,
        error: String,
    },
    ForgetInstalled(String),
    RestorePrevious(String),
}

pub(crate) struct CatalogView<'a> {
    catalog: &'a SourceCatalog,
}

impl<'a> CatalogView<'a> {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn repositories(&self) -> &'a [String] {
        &self.catalog.repositories
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn installed(&self) -> &'a [InstalledPlugin] {
        &self.catalog.installed
    }

    pub(crate) fn installed_source(&self, id: &str) -> Option<&'a InstalledPlugin> {
        self.catalog.installed.iter().find(|plugin| plugin.id == id)
    }

    pub(crate) fn available(&self) -> impl Iterator<Item = &'a PluginMeta> + 'a {
        self.catalog
            .available
            .values()
            .filter(|source| {
                !self
                    .catalog
                    .installed
                    .iter()
                    .any(|p| p.id == source.meta.id)
            })
            .map(|source| &source.meta)
    }

    pub(crate) fn catalog_count(&self) -> usize {
        self.catalog.available.len()
    }

    #[cfg(test)]
    pub(crate) fn meta(&self, id: &str) -> Option<&'a PluginMeta> {
        self.catalog.available.get(id).map(|source| &source.meta)
    }

    pub(crate) fn update_for(&self, plugin: &InstalledPlugin) -> Option<&'a PluginMeta> {
        self.catalog
            .available
            .get(&plugin.id)
            .filter(|source| version_is_newer(&source.meta.version, &plugin.version))
            .map(|source| &source.meta)
    }
}

impl SourceCatalog {
    pub(crate) fn view(&self) -> CatalogView<'_> {
        CatalogView { catalog: self }
    }

    pub(crate) fn installed(&self) -> &[InstalledPlugin] {
        &self.installed
    }

    pub(crate) fn repositories(&self) -> &[String] {
        &self.repositories
    }

    #[cfg(test)]
    pub(crate) fn installed_mut(&mut self) -> &mut Vec<InstalledPlugin> {
        &mut self.installed
    }

    pub(crate) fn replace_installed(&mut self, plugins: Vec<InstalledPlugin>) {
        self.installed = plugins;
    }

    pub(crate) fn forget_seeded(&mut self) -> bool {
        let before = self.installed.len();
        self.installed.retain(|plugin| plugin.id != "demo");
        before != self.installed.len()
    }

    pub(crate) fn apply(&mut self, change: CatalogChange) -> CatalogFlow {
        let mut flow = CatalogFlow::default();
        match change {
            CatalogChange::AddRepository(url) => {
                if !self.repositories.iter().any(|existing| existing == &url) {
                    self.repositories.push(url);
                    flow.save = true;
                    self.effect_manifests(&mut flow);
                }
            }
            CatalogChange::RemoveRepository(url) => {
                self.repositories.retain(|existing| existing != &url);
                self.available.retain(|_, source| source.origin != url);
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.link.manifest == url)
                {
                    self.pending = None;
                }
                flow.save = true;
                self.effect_manifests(&mut flow);
            }
            CatalogChange::RefreshManifests => {
                if self.repositories.is_empty() {
                    self.available.clear();
                    flow.notice = Some("Add a source repository first.".into());
                } else {
                    self.effect_manifests(&mut flow);
                }
            }
            CatalogChange::ManifestsFetched(result) => {
                if result.fetched == 0 {
                    if !result.errors.is_empty() {
                        flow.notice = Some(result.errors.join(" · "));
                    }
                    return flow;
                }
                self.available.clear();
                for plugin in result.plugins {
                    if let Some(origin) = result.origins.get(&plugin.id)
                        && self.repositories.contains(origin)
                    {
                        self.available.insert(
                            plugin.id.clone(),
                            AvailableSource {
                                meta: plugin,
                                origin: origin.clone(),
                            },
                        );
                    }
                }
                if !result.errors.is_empty() {
                    flow.notice = Some(result.errors.join(" · "));
                }
            }
            CatalogChange::StartLink(link) => {
                if self.pending.is_some() {
                    flow.notice = Some("A source link is already being installed.".into());
                } else {
                    flow.notice = Some(format!("Looking for source {}…", link.id));
                    flow.effects.push(CatalogEffect::FetchLink(link.clone()));
                    self.pending = Some(PendingLink { link, staged: None });
                }
            }
            CatalogChange::LinkFetched { link, result } => {
                let Some(pending) = self.pending.as_mut() else {
                    return flow;
                };
                if pending.link.id != link.id || pending.link.manifest != link.manifest {
                    return flow;
                }
                if result.fetched == 0 {
                    flow.notice = Some(if result.errors.is_empty() {
                        format!("Could not load {}", link.manifest)
                    } else {
                        result.errors.join(" · ")
                    });
                    self.pending = None;
                    return flow;
                }
                let Some(meta) = result
                    .plugins
                    .iter()
                    .find(|plugin| plugin.id == link.id)
                    .cloned()
                else {
                    flow.notice = Some(if result.errors.is_empty() {
                        format!("Source {} is not in that repository.", link.id)
                    } else {
                        result.errors.join(" · ")
                    });
                    self.pending = None;
                    return flow;
                };
                let installed_version = self
                    .installed
                    .iter()
                    .find(|plugin| plugin.id == meta.id)
                    .map(|plugin| plugin.version.clone());
                if let Some(version) = installed_version {
                    self.commit_repository(&link.manifest, &result);
                    self.pending = None;
                    flow.save = true;
                    if version_is_newer(&meta.version, &version) {
                        flow.effects.push(CatalogEffect::Update(meta));
                    } else {
                        flow.notice = Some(format!("{} is already installed.", meta.name));
                        flow.save = true;
                    }
                } else {
                    let pending = self.pending.as_mut().expect("pending link");
                    pending.staged = Some(result);
                    flow.effects.push(CatalogEffect::Install(meta));
                }
            }
            CatalogChange::InstallFromCatalog(id) => {
                if self.pending.is_some() {
                    flow.notice = Some("A source link is already being installed.".into());
                    return flow;
                }
                let Some(source) = self.available.get(&id).cloned() else {
                    return flow;
                };
                if let Some(installed) = self.installed.iter().find(|plugin| plugin.id == id) {
                    if version_is_newer(&source.meta.version, &installed.version) {
                        flow.effects.push(CatalogEffect::Update(source.meta));
                    } else {
                        flow.notice = Some(format!("{} is already up to date.", source.meta.name));
                    }
                } else {
                    flow.effects.push(CatalogEffect::Install(source.meta));
                }
            }
            CatalogChange::Installed(plugin) => {
                if let Some(mut pending) = self.pending.take() {
                    if let Some(result) = pending.staged.take() {
                        self.commit_repository(&pending.link.manifest, &result);
                    }
                }
                let name = plugin.name.clone();
                let version = plugin.version.clone();
                let updated = self.upsert_installed(plugin);
                flow.notice = Some(if updated {
                    format!("{name} updated to {version}.")
                } else {
                    format!("{name} is ready.")
                });
                flow.save = true;
            }
            CatalogChange::InstallFailed { id, error } => {
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.link.id == id)
                {
                    self.pending = None;
                }
                flow.notice = Some(error);
            }
            CatalogChange::ForgetInstalled(id) => {
                let before = self.installed.len();
                self.installed.retain(|plugin| plugin.id != id);
                flow.save = before != self.installed.len();
            }
            CatalogChange::RestorePrevious(id) => {
                let Some(plugin) = self.installed.iter_mut().find(|plugin| plugin.id == id) else {
                    return flow;
                };
                let Some(previous) = plugin.previous.take() else {
                    flow.notice = Some("No previous build is available for this source.".into());
                    return flow;
                };
                let current = plugin.version.clone();
                plugin.version = previous.version;
                plugin.target = previous.target;
                plugin.wasm = previous.wasm;
                plugin.hosts = previous.hosts;
                plugin.history.push(current);
                while plugin.history.len() > 5 {
                    plugin.history.remove(0);
                }
                flow.notice = Some(format!(
                    "{} rolled back to {}.",
                    plugin.name, plugin.version
                ));
                flow.save = true;
            }
        }
        flow
    }

    fn effect_manifests(&self, flow: &mut CatalogFlow) {
        if !self.repositories.is_empty() {
            flow.effects
                .push(CatalogEffect::FetchManifests(self.repositories.clone()));
        }
    }

    fn commit_repository(&mut self, repository: &str, result: &ManifestResult) {
        if !self.repositories.iter().any(|url| url == repository) {
            self.repositories.push(repository.to_string());
        }
        for plugin in &result.plugins {
            let origin = result
                .origins
                .get(&plugin.id)
                .cloned()
                .unwrap_or_else(|| repository.to_string());
            if self.repositories.contains(&origin) {
                self.available.insert(
                    plugin.id.clone(),
                    AvailableSource {
                        meta: plugin.clone(),
                        origin,
                    },
                );
            }
        }
    }

    fn upsert_installed(&mut self, mut plugin: InstalledPlugin) -> bool {
        if let Some(index) = self.installed.iter().position(|p| p.id == plugin.id) {
            let previous = self.installed.remove(index);
            plugin.previous = Some(PluginVersion {
                version: previous.version.clone(),
                target: previous.target,
                wasm: previous.wasm.clone(),
                hosts: previous.hosts.clone(),
            });
            plugin.history = previous.history;
            plugin.history.push(previous.version);
            while plugin.history.len() > 5 {
                plugin.history.remove(0);
            }
            self.installed.push(plugin);
            true
        } else {
            self.installed.push(plugin);
            false
        }
    }
}
