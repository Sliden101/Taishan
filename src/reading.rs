//! Reading progress: the persisted place and the device's finished-chapter set.
//!
//! One rule decides every disagreement. `Place` orders by stamp, then chapter, then fraction.
//! A place that wins a merge becomes the new reading position; it never carries a paragraph
//! anchor across the sync seam, because an anchor names a paragraph this device rendered.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The largest chapter or chapter count any accepted profile can carry.
pub const MAX_CHAPTER: usize = 100_000;

/// How many chapters a story has, as far as this build can tell. Never zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapterTotal(usize);

impl ChapterTotal {
    pub fn of(cached_chapters: usize, reported: usize) -> Self {
        Self(cached_chapters.max(reported).min(MAX_CHAPTER).max(1))
    }

    pub fn get(self) -> usize {
        self.0
    }

    pub fn clamp_chapter(self, chapter: usize) -> usize {
        chapter.min(self.0.saturating_sub(1))
    }
}

/// A sync-safe position. It deliberately cannot hold a paragraph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    chapter: usize,
    offset: f32,
    stamp: u64,
}

impl Place {
    pub fn new(chapter: usize, offset: f32, stamp: u64) -> Self {
        Self {
            chapter: chapter.min(MAX_CHAPTER),
            offset: if offset.is_finite() {
                offset.clamp(0.0, 1.0)
            } else {
                0.0
            },
            stamp,
        }
    }

    pub fn chapter(self) -> usize {
        self.chapter
    }

    pub fn offset(self) -> f32 {
        self.offset
    }

    pub fn stamp(self) -> u64 {
        self.stamp
    }

    /// The merge rule. A later stamp wins; an equal stamp yields to the further chapter, then to
    /// the further fraction. The order is total and deterministic on the wire's `f32`.
    pub fn later_than(self, incumbent: Self) -> bool {
        if self.stamp != incumbent.stamp {
            return self.stamp > incumbent.stamp;
        }
        if self.chapter != incumbent.chapter {
            return self.chapter > incumbent.chapter;
        }
        self.offset.total_cmp(&incumbent.offset).is_gt()
    }

    pub fn clamp_to(self, total: ChapterTotal) -> Self {
        Self {
            chapter: total.clamp_chapter(self.chapter),
            ..self
        }
    }

    /// Story-level fraction, `(chapter + within-chapter offset) / total`.
    pub fn fraction(self, total: ChapterTotal) -> f32 {
        let total = total.get() as f32;
        ((self.chapter as f32 + self.offset).clamp(0.0, total) / total).clamp(0.0, 1.0)
    }

    pub fn percent(self, total: ChapterTotal) -> u32 {
        (self.fraction(total) * 100.0).round() as u32
    }

    pub fn chapter_number(self, total: ChapterTotal) -> usize {
        total.clamp_chapter(self.chapter) + 1
    }
}

/// A paragraph this device rendered. Local only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub paragraph: usize,
}

/// The persisted per-novel record. The serialized shape is unchanged: `chapter`, `offset`,
/// `updated_at`, and an optional `paragraph`. `paragraph_offset` from older profiles is ignored.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    #[serde(default)]
    chapter: usize,
    #[serde(default)]
    offset: f32,
    #[serde(default)]
    updated_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paragraph: Option<usize>,
}

impl Progress {
    pub fn first(place: Place, anchor: Option<Anchor>) -> Self {
        Self {
            chapter: place.chapter,
            offset: place.offset,
            updated_at: place.stamp,
            paragraph: anchor.map(|anchor| anchor.paragraph),
        }
    }

    pub fn place(&self) -> Place {
        Place::new(self.chapter, self.offset, self.updated_at)
    }

    pub fn anchor(&self, paragraphs: usize) -> Option<Anchor> {
        self.paragraph
            .filter(|index| *index < paragraphs)
            .map(|paragraph| Anchor { paragraph })
    }

    /// Record a local place. The anchor belongs to the same chapter; an unchanged place keeps its
    /// existing anchor. Returns the place now stored.
    pub fn record(&mut self, place: Place, anchor: Option<Anchor>) -> Place {
        if self.updated_at == 0 || place.later_than(self.place()) {
            self.chapter = place.chapter;
            self.offset = place.offset;
            self.updated_at = place.stamp;
            self.paragraph = anchor.map(|anchor| anchor.paragraph);
            return place;
        }
        self.place()
    }

    /// Adopt a remote place. A win clears the local anchor; a loss or an exact echo leaves the
    /// receiver untouched, so a device's own anchor survives its own row coming back.
    pub fn adopt(&mut self, incoming: Place) -> bool {
        if self.updated_at == 0 || incoming.later_than(self.place()) {
            self.chapter = incoming.chapter;
            self.offset = incoming.offset;
            self.updated_at = incoming.stamp;
            self.paragraph = None;
            true
        } else {
            false
        }
    }

    /// Prefer a local paragraph anchor for this chapter; otherwise fall back to the fraction.
    pub fn restore_plan(&self, chapter: usize, paragraphs: usize) -> RestorePlan {
        if self.chapter != chapter {
            return RestorePlan::default();
        }
        RestorePlan {
            anchor: self.anchor(paragraphs),
            offset: self.offset,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RestorePlan {
    pub anchor: Option<Anchor>,
    pub offset: f32,
}

/// Chapters this device has finished. The representation stays private; the profile JSON remains
/// a plain array of chapter indices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReadChapters(BTreeSet<usize>);

impl ReadChapters {
    pub fn count(&self, total: ChapterTotal, place: Option<Place>) -> usize {
        let local = self
            .0
            .iter()
            .filter(|chapter| **chapter < total.get())
            .count();
        let floor = place.map_or(0, |place| {
            total.clamp_chapter(place.chapter()).saturating_add(1)
        });
        local.max(floor).min(total.get())
    }

    pub fn contains(&self, chapter: usize, total: ChapterTotal, place: Option<Place>) -> bool {
        chapter < total.get()
            && (self.0.contains(&chapter)
                || place.is_some_and(|place| chapter <= total.clamp_chapter(place.chapter())))
    }

    /// Mark every chapter through `chapter` read. Returns whether the set changed.
    pub fn mark_through(&mut self, chapter: usize, total: ChapterTotal) -> bool {
        let before = self.0.len();
        self.0.extend(0..=total.clamp_chapter(chapter));
        self.0.len() != before
    }

    pub fn mark_all(&mut self, total: ChapterTotal) -> bool {
        let before = self.0.len();
        self.0.extend(0..total.get());
        self.0.len() != before
    }
}

impl FromIterator<usize> for ReadChapters {
    fn from_iter<T: IntoIterator<Item = usize>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Unread,
    Reading,
    Finished,
}

/// A borrowed read model. It allocates nothing and composes the two story maps without exposing
/// either representation to the shelf or the story page.
#[derive(Clone, Copy)]
pub struct ReadingState<'a> {
    total: ChapterTotal,
    read: Option<&'a ReadChapters>,
    saved: Option<&'a Progress>,
}

impl<'a> ReadingState<'a> {
    pub fn new(
        total: ChapterTotal,
        read: Option<&'a ReadChapters>,
        saved: Option<&'a Progress>,
    ) -> Self {
        Self { total, read, saved }
    }

    pub fn total(self) -> usize {
        self.total.get()
    }

    pub fn place(self) -> Option<Place> {
        self.saved.map(|saved| saved.place().clamp_to(self.total))
    }

    pub fn stamp(self) -> u64 {
        self.saved.map_or(0, |saved| saved.place().stamp())
    }

    pub fn started(self) -> bool {
        self.saved.is_some()
    }

    pub fn read_count(self) -> usize {
        let local = self.read.map_or(0, |read| read.count(self.total, None));
        let floor = self.place().map_or(0, |place| {
            self.total.clamp_chapter(place.chapter()).saturating_add(1)
        });
        local.max(floor).min(self.total.get())
    }

    pub fn unread(self) -> usize {
        self.total.get().saturating_sub(self.read_count())
    }

    pub fn is_read(self, chapter: usize) -> bool {
        chapter < self.total.get()
            && (self
                .read
                .is_some_and(|read| read.contains(chapter, self.total, None))
                || self
                    .place()
                    .is_some_and(|place| chapter <= self.total.clamp_chapter(place.chapter())))
    }

    pub fn is_current(self, chapter: usize) -> bool {
        self.place()
            .is_some_and(|place| total_chapter(self.total, place) == chapter)
    }

    pub fn fraction(self) -> f32 {
        self.place().map_or(0.0, |place| place.fraction(self.total))
    }

    pub fn percent(self) -> u32 {
        self.place().map_or(0, |place| place.percent(self.total))
    }

    pub fn chapter_number(self) -> usize {
        self.place()
            .map_or(1, |place| place.chapter_number(self.total))
    }

    pub fn band(self) -> Band {
        if self.unread() == 0 {
            Band::Finished
        } else if self.started() {
            Band::Reading
        } else {
            Band::Unread
        }
    }

    pub fn restore_plan(self, chapter: usize, paragraphs: usize) -> RestorePlan {
        self.saved
            .map(|saved| saved.restore_plan(chapter, paragraphs))
            .unwrap_or_default()
    }
}

fn total_chapter(total: ChapterTotal, place: Place) -> usize {
    total.clamp_chapter(place.chapter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct OrderFixture {
        cases: Vec<OrderCase>,
    }

    #[derive(serde::Deserialize)]
    struct OrderCase {
        name: String,
        stored: OrderRow,
        incoming: OrderRow,
        winner: String,
    }

    #[derive(serde::Deserialize)]
    struct OrderRow {
        chapter: usize,
        offset: f32,
        updated_at: u64,
    }

    #[test]
    fn place_order_matches_the_shared_sync_fixture() {
        let fixture: OrderFixture =
            serde_json::from_str(include_str!("../fixtures/sync-order.json"))
                .expect("the shared sync-order fixture is valid JSON");
        for case in fixture.cases {
            let stored = Place::new(
                case.stored.chapter,
                case.stored.offset,
                case.stored.updated_at,
            );
            let incoming = Place::new(
                case.incoming.chapter,
                case.incoming.offset,
                case.incoming.updated_at,
            );
            assert_eq!(
                incoming.later_than(stored),
                case.winner == "incoming",
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn place_order_is_stamp_then_chapter_then_fraction() {
        let base = Place::new(2, 0.4, 10);
        assert!(Place::new(2, 0.4, 11).later_than(base));
        assert!(Place::new(3, 0.0, 10).later_than(base));
        assert!(Place::new(2, 0.5, 10).later_than(base));
        assert!(!Place::new(2, 0.4, 10).later_than(base));
        assert!(!Place::new(1, 0.9, 10).later_than(base));
    }

    #[test]
    fn progress_keeps_the_local_anchor_on_a_tie() {
        let mut progress = Progress::first(Place::new(3, 0.4, 10), Some(Anchor { paragraph: 7 }));
        assert!(!progress.adopt(Place::new(3, 0.4, 10)));
        assert_eq!(progress.anchor(20), Some(Anchor { paragraph: 7 }));
    }

    #[test]
    fn progress_clears_the_anchor_when_a_remote_place_wins() {
        let mut progress = Progress::first(Place::new(3, 0.4, 10), Some(Anchor { paragraph: 7 }));
        assert!(progress.adopt(Place::new(4, 0.0, 11)));
        assert_eq!(progress.anchor(20), None);
        assert_eq!(progress.place(), Place::new(4, 0.0, 11));
    }

    #[test]
    fn legacy_profiles_count_the_chapter_containing_the_place_as_read() {
        let total = ChapterTotal::of(10, 10);
        let saved = Progress::first(Place::new(3, 0.4, 10), None);
        let reading = ReadingState::new(total, None, Some(&saved));
        assert_eq!(reading.read_count(), 4);
        assert_eq!(reading.unread(), 6);
        assert!(reading.is_read(0));
        assert!(reading.is_read(3));
        assert!(!reading.is_read(4));
        assert_eq!(reading.chapter_number(), 4);
    }

    #[test]
    fn local_marks_win_over_the_synced_floor() {
        let total = ChapterTotal::of(10, 10);
        let read = (0..6).collect::<ReadChapters>();
        let saved = Progress::first(Place::new(2, 0.0, 1), None);
        let reading = ReadingState::new(total, Some(&read), Some(&saved));
        assert_eq!(reading.read_count(), 6);
        assert_eq!(reading.unread(), 4);
        assert!(reading.is_read(5));
        assert!(!reading.is_read(6));
    }

    #[test]
    fn marking_through_is_clamped_and_idempotent() {
        let total = ChapterTotal::of(5, 5);
        let mut read = ReadChapters::default();
        assert!(read.mark_through(9, total));
        assert_eq!(read.count(total, None), 5);
        assert!(!read.mark_through(4, total));
        assert!(read.contains(4, total, None));
        assert!(!read.contains(5, total, None));
    }

    #[test]
    fn all_read_produces_finished_band() {
        let total = ChapterTotal::of(3, 3);
        let mut read = ReadChapters::default();
        read.mark_all(total);
        let reading = ReadingState::new(total, Some(&read), None);
        assert_eq!(reading.unread(), 0);
        assert_eq!(reading.band(), Band::Finished);
    }

    #[test]
    fn restore_prefers_an_anchor_only_for_its_chapter() {
        let progress = Progress::first(Place::new(3, 0.4, 10), Some(Anchor { paragraph: 7 }));
        assert_eq!(
            progress.restore_plan(3, 20).anchor,
            Some(Anchor { paragraph: 7 })
        );
        assert_eq!(progress.restore_plan(4, 20), RestorePlan::default());
        assert_eq!(progress.restore_plan(3, 3).anchor, None);
        assert_eq!(progress.restore_plan(3, 3).offset, 0.4);
    }

    #[test]
    fn percent_and_fraction_clamp_to_the_story() {
        let total = ChapterTotal::of(4, 4);
        assert_eq!(Place::new(3, 0.5, 1).percent(total), 88);
        assert_eq!(Place::new(99, 1.0, 1).clamp_to(total).chapter(), 3);
        assert_eq!(Place::new(0, f32::NAN, 1).offset(), 0.0);
    }

    #[test]
    fn a_saved_place_works_without_a_local_read_set() {
        let total = ChapterTotal::of(10, 10);
        let saved = Progress::first(Place::new(3, 0.0, 10), None);
        let reading = ReadingState::new(total, None, Some(&saved));
        assert_eq!(reading.read_count(), 4);
        assert!(reading.is_read(0));
        assert!(reading.is_read(3));
        assert!(!reading.is_read(4));
    }

    #[test]
    fn read_set_serializes_as_a_plain_array() {
        let read = (0..3).collect::<ReadChapters>();
        let json = serde_json::to_string(&read).expect("encode");
        assert_eq!(json, "[0,1,2]");
        let decoded: ReadChapters = serde_json::from_str(&json).expect("decode");
        assert_eq!(decoded, read);
    }

    #[test]
    fn stored_json_keeps_the_existing_shape() {
        let progress: Progress = serde_json::from_str(
            r#"{"chapter":2,"offset":0.5,"updated_at":9,"paragraph":4,"paragraph_offset":0.0}"#,
        )
        .expect("legacy progress");
        assert_eq!(progress.place(), Place::new(2, 0.5, 9));
        assert_eq!(progress.anchor(10), Some(Anchor { paragraph: 4 }));
        let text = serde_json::to_string(&progress).expect("encode");
        assert!(text.contains("\"chapter\":2"));
        assert!(!text.contains("paragraph_offset"));
    }
}
