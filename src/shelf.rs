//! The library shelf: one owner for membership, the cached source record, the shelf projection,
//! and the three library preferences.
//!
//! `Profile` keeps the serialized flat shape; `Shelf` holds the fields that make up that part of
//! the profile. The shelf composes `ReadingState` for progress and never owns the reading rule.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use taishan_plugin_api::ChapterItem;

use crate::reading::{Band, ChapterTotal, ReadChapters, ReadingState};
use crate::store::{
    LibraryFilter, LibrarySort, LibraryView, Profile, SourceChapterRef, SourceRef, now_ms,
};

/// One story page's shelf-relevant input. Built by the source session, applied here.
pub(crate) struct ShelfEntry<'a> {
    pub(crate) key: &'a str,
    pub(crate) plugin_id: &'a str,
    pub(crate) path: &'a str,
    pub(crate) title: &'a str,
    pub(crate) author: Option<&'a str>,
    pub(crate) cover: Option<&'a str>,
    pub(crate) chapters: &'a [ChapterItem],
    pub(crate) page: u32,
    pub(crate) total_pages: u32,
}

/// One shelf row as it crosses the sync seam. `State` converts the wire row to this shape; the
/// shelf owns validation and the two-clock merge.
pub(crate) struct ShelfRow {
    pub(crate) key: String,
    pub(crate) plugin_id: String,
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) author: Option<String>,
    pub(crate) cover: Option<String>,
    pub(crate) chapter_count: usize,
    pub(crate) added_at: u64,
    pub(crate) updated_at: u64,
    pub(crate) in_library: bool,
    pub(crate) library_updated_at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Shelf {
    #[serde(default, rename = "source_refs")]
    pub(crate) source_refs: BTreeMap<String, SourceRef>,
    #[serde(default, rename = "library_view")]
    pub(crate) library_view: LibraryView,
    #[serde(default, rename = "library_sort")]
    pub(crate) library_sort: LibrarySort,
    #[serde(default, rename = "library_filter")]
    pub(crate) library_filter: LibraryFilter,
}

impl Shelf {
    pub(crate) fn repair(&mut self) -> bool {
        let mut changed = false;
        for reference in self.source_refs.values_mut() {
            if reference.chapter_count == 0 && !reference.chapters.is_empty() {
                reference.chapter_count = reference.chapters.len();
                changed = true;
            }
            if reference.in_library && reference.library_updated_at == 0 {
                reference.library_updated_at = reference.added_at.max(reference.updated_at).max(1);
                changed = true;
            }
            let cover = crate::covers::sanitize_cover(reference.cover.as_deref());
            if cover != reference.cover {
                reference.cover = cover;
                changed = true;
            }
        }
        changed
    }

    /// Remember a source page in the shelf without changing explicit membership. Returns whether
    /// the story is in the library, so the caller can decide whether to sync.
    pub(crate) fn remember(&mut self, entry: ShelfEntry<'_>) -> bool {
        let existing = self.source_refs.get(entry.key).cloned();
        let mut chapters = entry
            .chapters
            .iter()
            .map(|chapter| SourceChapterRef {
                name: chapter.name.clone(),
                path: chapter.path.clone(),
                page: chapter.page.clone(),
            })
            .collect::<Vec<_>>();
        if chapters.is_empty() {
            if let Some(existing) = existing.as_ref() {
                chapters = existing.chapters.clone();
            }
        }
        let stored_cover = existing
            .as_ref()
            .and_then(|reference| reference.cover.clone());
        let reference = SourceRef {
            key: entry.key.to_string(),
            plugin_id: entry.plugin_id.to_string(),
            path: entry.path.to_string(),
            title: entry.title.to_string(),
            author: entry.author.map(str::to_string),
            cover: entry.cover.map(str::to_string).or(stored_cover),
            chapters,
            read_chapters: existing
                .as_ref()
                .map_or_else(ReadChapters::default, |reference| {
                    reference.read_chapters.clone()
                }),
            page: entry.page.to_string(),
            total_pages: entry.total_pages,
            updated_at: now_ms(),
            chapter_count: existing
                .as_ref()
                .map_or(0, |reference| reference.chapter_count)
                .max(entry.chapters.len()),
            in_library: existing
                .as_ref()
                .is_some_and(|reference| reference.in_library),
            added_at: existing.as_ref().map_or(0, |reference| reference.added_at),
            library_updated_at: existing
                .as_ref()
                .map_or(0, |reference| reference.library_updated_at),
        };
        let in_library = reference.in_library;
        self.source_refs.insert(reference.key.clone(), reference);
        in_library
    }

    /// Mark a chapter read through the story's current total. Returns whether the set changed.
    pub(crate) fn mark_chapter_read(
        &mut self,
        key: &str,
        chapter: usize,
        total: ChapterTotal,
    ) -> bool {
        self.source_refs
            .get_mut(key)
            .is_some_and(|reference| reference.read_chapters.mark_through(chapter, total))
    }

    /// Mark every chapter read. Returns whether the story exists.
    pub(crate) fn mark_all_chapters_read(&mut self, key: &str, total: ChapterTotal) -> bool {
        let Some(reference) = self.source_refs.get_mut(key) else {
            return false;
        };
        reference.read_chapters.mark_all(total);
        reference.chapter_count = reference.chapter_count.max(total.get());
        true
    }

    /// Explicit add or remove. Returns whether a row was affected.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_membership(
        &mut self,
        key: &str,
        plugin_id: &str,
        path: &str,
        title: &str,
        cover: Option<&str>,
        chapter_count: usize,
        in_library: bool,
    ) -> bool {
        let stamp = now_ms();
        if in_library {
            match self.source_refs.get_mut(key) {
                Some(reference) => {
                    reference.in_library = true;
                    reference.library_updated_at = stamp;
                    if reference.cover.is_none() {
                        reference.cover = cover.map(str::to_string);
                    }
                    if reference.added_at == 0 {
                        reference.added_at = stamp;
                    }
                    reference.chapter_count = reference.chapter_count.max(chapter_count);
                }
                None => {
                    self.source_refs.insert(
                        key.to_string(),
                        SourceRef {
                            key: key.to_string(),
                            plugin_id: plugin_id.to_string(),
                            path: path.to_string(),
                            title: title.to_string(),
                            cover: cover.map(str::to_string),
                            chapter_count,
                            in_library: true,
                            added_at: stamp,
                            updated_at: stamp,
                            library_updated_at: stamp,
                            ..SourceRef::default()
                        },
                    );
                }
            }
            true
        } else {
            self.source_refs.get_mut(key).is_some_and(|reference| {
                reference.in_library = false;
                reference.library_updated_at = stamp;
                true
            })
        }
    }

    pub(crate) fn outgoing_rows(&self) -> Vec<ShelfRow> {
        self.source_refs
            .values()
            .filter(|reference| reference.in_library || reference.library_updated_at > 0)
            .map(|reference| ShelfRow {
                key: reference.key.clone(),
                plugin_id: reference.plugin_id.clone(),
                path: reference.path.clone(),
                title: reference.title.clone(),
                author: reference.author.clone(),
                cover: reference.cover.clone(),
                chapter_count: ChapterTotal::of(reference.chapters.len(), reference.chapter_count)
                    .get(),
                added_at: reference.added_at,
                updated_at: reference.updated_at,
                in_library: reference.in_library,
                library_updated_at: reference.library_updated_at,
            })
            .collect()
    }

    /// Apply the validated shelf rows from a sync reply. Metadata and membership keep their
    /// independent clocks; the cached chapter list and read set stay local.
    pub(crate) fn apply_rows(&mut self, rows: Vec<ShelfRow>) {
        for row in rows {
            if row.key.is_empty()
                || row.plugin_id.is_empty()
                || row.path.len() > 2_048
                || row.title.chars().count() > 300
                || row.updated_at == 0
            {
                continue;
            }
            let incoming = SourceRef {
                key: row.key.clone(),
                plugin_id: row.plugin_id,
                path: row.path,
                title: row.title,
                author: row.author,
                cover: crate::covers::sanitize_cover(row.cover.as_deref()),
                chapters: Vec::new(),
                read_chapters: ReadChapters::default(),
                page: "1".into(),
                total_pages: 1,
                updated_at: row.updated_at,
                chapter_count: ChapterTotal::of(0, row.chapter_count).get(),
                in_library: row.in_library,
                added_at: row.added_at,
                library_updated_at: row.library_updated_at,
            };
            match self.source_refs.get_mut(&incoming.key) {
                Some(local) => {
                    if incoming.updated_at > local.updated_at {
                        local.plugin_id = incoming.plugin_id;
                        local.path = incoming.path;
                        local.title = incoming.title;
                        local.author = incoming.author;
                        local.cover = incoming.cover;
                        local.updated_at = incoming.updated_at;
                        local.chapter_count = incoming.chapter_count;
                    }
                    if incoming.library_updated_at > local.library_updated_at {
                        local.in_library = incoming.in_library;
                        local.added_at = incoming.added_at;
                        local.library_updated_at = incoming.library_updated_at;
                    }
                    local.chapter_count = local.chapter_count.max(local.chapters.len());
                }
                None => {
                    self.source_refs.insert(incoming.key.clone(), incoming);
                }
            }
        }
    }
}

impl Profile {
    pub(crate) fn chapter_total(&self, key: &str) -> ChapterTotal {
        let reference = self.source_refs.get(key);
        ChapterTotal::of(
            reference.map_or(0, |reference| reference.chapters.len()),
            reference.map_or(0, |reference| reference.chapter_count),
        )
    }

    pub(crate) fn reading_with<'a>(&'a self, key: &str, chapters: usize) -> ReadingState<'a> {
        let reference = self.source_refs.get(key);
        ReadingState::new(
            ChapterTotal::of(
                chapters,
                reference.map_or(0, |reference| reference.chapter_count),
            ),
            reference.map(|reference| &reference.read_chapters),
            self.progress.get(key),
        )
    }

    pub(crate) fn reading_of<'a>(&'a self, reference: &'a SourceRef) -> ReadingState<'a> {
        ReadingState::new(
            ChapterTotal::of(reference.chapters.len(), reference.chapter_count),
            Some(&reference.read_chapters),
            self.progress.get(&reference.key),
        )
    }

    /// The shelf projection: explicit members matching `query`, in the chosen order. The query
    /// and the filter's All gate stay caller concerns; the membership, filter, and order rules
    /// live here.
    pub(crate) fn shelf_members(&self, query: &str) -> Vec<&SourceRef> {
        let query = query.trim().to_lowercase();
        let mut members = self
            .source_refs
            .values()
            .filter(|reference| reference.in_library)
            .filter(|reference| {
                query.is_empty()
                    || reference.title.to_lowercase().contains(&query)
                    || reference
                        .author
                        .as_deref()
                        .is_some_and(|author| author.to_lowercase().contains(&query))
            })
            .filter_map(|reference| {
                let reading = self.reading_of(reference);
                let keep = match self.library_filter {
                    LibraryFilter::All => true,
                    LibraryFilter::Unread => reading.unread() > 0,
                    LibraryFilter::Reading => reading.band() == Band::Reading,
                    LibraryFilter::Finished => reading.band() == Band::Finished,
                };
                keep.then_some((reference, reference.title.to_lowercase(), reading))
            })
            .collect::<Vec<_>>();
        members.sort_by(|(a, a_title, a_reading), (b, b_title, b_reading)| {
            match self.library_sort {
                LibrarySort::Added => b
                    .added_at
                    .cmp(&a.added_at)
                    .then_with(|| a_title.cmp(b_title)),
                LibrarySort::Title => a_title
                    .cmp(b_title)
                    .then_with(|| b.added_at.cmp(&a.added_at)),
                LibrarySort::Unread => b_reading
                    .unread()
                    .cmp(&a_reading.unread())
                    .then_with(|| b.added_at.cmp(&a.added_at)),
            }
        });
        members
            .into_iter()
            .map(|(reference, _, _)| reference)
            .collect()
    }

    /// The newest story still being read, among explicit members.
    pub(crate) fn shelf_continue(&self) -> Option<(&SourceRef, ReadingState<'_>)> {
        self.source_refs
            .values()
            .filter(|reference| reference.in_library)
            .filter_map(|reference| {
                let reading = self.reading_of(reference);
                (reading.band() == Band::Reading).then_some((reference, reading))
            })
            .max_by_key(|(_, reading)| reading.stamp())
    }

    pub(crate) fn set_library_view(&mut self, view: LibraryView) {
        self.shelf.library_view = view;
    }

    pub(crate) fn set_library_sort(&mut self, sort: LibrarySort) {
        self.shelf.library_sort = sort;
    }

    pub(crate) fn set_library_filter(&mut self, filter: LibraryFilter) {
        self.shelf.library_filter = filter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{LibrarySort, LibraryView};

    fn story(key: &str, title: &str, added_at: u64) -> SourceRef {
        SourceRef {
            key: key.into(),
            plugin_id: "fixture".into(),
            title: title.into(),
            in_library: true,
            added_at,
            ..SourceRef::default()
        }
    }

    #[test]
    fn the_shelf_stays_flat_in_the_profile_json() {
        let mut profile = Profile::default();
        profile.set_library_view(LibraryView::List);
        profile
            .source_refs
            .insert("fixture@one".into(), story("fixture@one", "One", 1));

        let json = serde_json::to_value(&profile).expect("profile serializes");
        assert!(
            json.get("source_refs").is_some(),
            "source_refs stays top-level"
        );
        assert!(
            json.get("library_view").is_some(),
            "library_view stays top-level"
        );
        assert!(
            json.get("shelf").is_none(),
            "the owner does not add a shelf object"
        );

        let restored: Profile = serde_json::from_value(json).expect("profile restores");
        assert_eq!(restored.library_view, LibraryView::List);
        assert!(restored.source_refs.contains_key("fixture@one"));
    }

    #[test]
    fn shelf_sort_breaks_ties_without_repeating_the_rule_in_the_screen() {
        let mut profile = Profile::default();
        profile
            .source_refs
            .insert("fixture@beta".into(), story("fixture@beta", "Beta", 10));
        profile
            .source_refs
            .insert("fixture@alpha".into(), story("fixture@alpha", "Alpha", 10));

        profile.set_library_sort(LibrarySort::Added);
        let titles = profile
            .shelf_members("")
            .into_iter()
            .map(|reference| reference.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(titles, ["Alpha", "Beta"], "equal added_at falls to title");

        profile.set_library_sort(LibrarySort::Title);
        profile
            .source_refs
            .insert("fixture@newer".into(), story("fixture@newer", "Alpha", 20));
        let ordered = profile
            .shelf_members("")
            .into_iter()
            .map(|reference| reference.key.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            ordered,
            ["fixture@newer", "fixture@alpha", "fixture@beta"],
            "equal titles fall to the newer added_at"
        );
    }
}
