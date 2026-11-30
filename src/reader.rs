//! The open-chapter reading session. It owns the reading place, chrome, restore handoff, idle
//! save, pagehide latch, and leave policy. The screen reports events; `State` writes the returned
//! save through the reading-progress module.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use rune::{Live, LiveText, ScrollPos, Tx, WheelEvent};

use crate::ScrollKinetics;
use crate::reading::{Anchor, RestorePlan};
use crate::store::now_ms;

const SAVE_IDLE_MS: f64 = 250.0;
const SAVE_DIRTY: f32 = 0.004;
const SAVE_MATCH: f32 = 0.002;

#[derive(Clone)]
pub(crate) struct ReaderSession {
    inner: Rc<Inner>,
}

struct Inner {
    key: RefCell<String>,
    motion_key: RefCell<String>,
    chapter: Cell<usize>,
    chapters: Cell<usize>,
    fraction: Cell<f32>,
    visible: Cell<usize>,
    pending_fraction: Cell<Option<f32>>,
    anchor_target: Cell<Option<usize>>,
    want_y: Cell<Option<f32>>,
    restoring: Cell<bool>,
    chrome_hidden: Cell<bool>,
    last_y: Cell<f32>,
    last_motion: Cell<f64>,
    save_requested: Cell<bool>,
    last_saved: Cell<f32>,
    top_h: Cell<f32>,
    bottom_h: Cell<f32>,
    progress: Live<f32>,
    percent: LiveText,
    percent_value: Cell<u8>,
    chrome_top: Live<[f32; 2]>,
    chrome_bottom: Live<[f32; 2]>,
    scroll: Rc<RefCell<ScrollKinetics>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Save {
    pub key: String,
    pub chapter: usize,
    pub offset: f32,
    pub anchor: Option<Anchor>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Frame {
    pub move_to: Option<f32>,
}

impl ReaderSession {
    pub(crate) fn new(scroll: Rc<RefCell<ScrollKinetics>>) -> Self {
        Self {
            inner: Rc::new(Inner {
                key: RefCell::new(String::new()),
                motion_key: RefCell::new(String::new()),
                chapter: Cell::new(0),
                chapters: Cell::new(1),
                fraction: Cell::new(0.0),
                visible: Cell::new(0),
                pending_fraction: Cell::new(None),
                anchor_target: Cell::new(None),
                want_y: Cell::new(None),
                restoring: Cell::new(false),
                chrome_hidden: Cell::new(false),
                last_y: Cell::new(0.0),
                last_motion: Cell::new(0.0),
                save_requested: Cell::new(false),
                last_saved: Cell::new(0.0),
                top_h: Cell::new(0.0),
                bottom_h: Cell::new(0.0),
                progress: Live::new(0.0),
                percent: LiveText::new("0%"),
                percent_value: Cell::new(0),
                chrome_top: Live::new([0.0, 0.0]),
                chrome_bottom: Live::new([0.0, 0.0]),
                scroll,
            }),
        }
    }

    /// A chapter landed. Resets the session and returns the place to record immediately.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open(
        &self,
        key: String,
        chapter: usize,
        chapters: usize,
        plan: RestorePlan,
        paragraphs: usize,
        top_h: f32,
        bottom_h: f32,
    ) -> Save {
        let chapters = chapters.max(1);
        let offset = plan.offset.clamp(0.0, 0.96);
        let anchor = plan.anchor.filter(|anchor| anchor.paragraph < paragraphs);
        *self.inner.key.borrow_mut() = key.clone();
        *self.inner.motion_key.borrow_mut() = format!("source-reader-scroll-{chapter}");
        self.inner.chapter.set(chapter);
        self.inner.chapters.set(chapters);
        self.inner.fraction.set(offset);
        self.set_percent(offset);
        self.inner
            .visible
            .set(anchor.map_or(0, |anchor| anchor.paragraph));
        self.inner
            .pending_fraction
            .set(if anchor.is_none() && offset > 0.005 {
                Some(offset)
            } else {
                None
            });
        self.inner
            .anchor_target
            .set(anchor.map(|anchor| anchor.paragraph));
        self.inner.want_y.set(None);
        self.inner.restoring.set(false);
        self.inner.chrome_hidden.set(false);
        self.inner.last_y.set(0.0);
        self.inner.last_motion.set(now_ms() as f64);
        self.inner.save_requested.set(false);
        self.inner.last_saved.set(offset);
        self.inner.top_h.set(top_h);
        self.inner.bottom_h.set(bottom_h);
        self.inner
            .progress
            .set(overall_progress(chapter, chapters, offset));
        self.inner.chrome_top.set([0.0, 0.0]);
        self.inner.chrome_bottom.set([0.0, 0.0]);
        Save {
            key,
            chapter,
            offset,
            anchor,
        }
    }

    fn place_chrome(&self) {
        let hidden = self.inner.chrome_hidden.get();
        let top = self.inner.top_h.get();
        let bottom = self.inner.bottom_h.get();
        self.inner
            .chrome_top
            .set([0.0, if hidden { -top } else { 0.0 }]);
        self.inner
            .chrome_bottom
            .set([0.0, if hidden { bottom } else { 0.0 }]);
    }

    pub(crate) fn layout(&self, top_h: f32, bottom_h: f32) {
        let changed = (self.inner.top_h.get() - top_h).abs() > 0.01
            || (self.inner.bottom_h.get() - bottom_h).abs() > 0.01;
        self.inner.top_h.set(top_h);
        self.inner.bottom_h.set(bottom_h);
        if changed {
            self.place_chrome();
        }
    }

    pub(crate) fn scroll(&self, at: ScrollPos) {
        let key = self.inner.motion_key.borrow().clone();
        if key.is_empty() {
            return;
        }
        self.inner.scroll.borrow_mut().track(&key, at);
        let max = at.max[1].max(1.0);
        let fraction = (at.offset[1] / max).clamp(0.0, 1.0);
        self.inner.fraction.set(fraction);
        self.set_percent(fraction);
        self.inner.progress.set(overall_progress(
            self.inner.chapter.get(),
            self.inner.chapters.get(),
            fraction,
        ));
        if at.max[1] > 1.0
            && let Some(target) = self.inner.pending_fraction.take()
        {
            self.inner.want_y.set(Some(target * at.max[1]));
        }

        let y = at.offset[1];
        let previous = self.inner.last_y.replace(y);
        let (by_hand, _, _) = rune::scroll_watch_state();
        let hidden = self.inner.chrome_hidden.get();
        let restoring = self.inner.restoring.replace(false);
        let at_start = y <= 2.0;
        let at_end = at.max[1] <= 0.0 || y >= at.max[1] - 2.0;
        let hide = if restoring || at_start || at_end {
            false
        } else if !by_hand {
            hidden
        } else if y < previous - 4.0 {
            false
        } else {
            hidden || (y > previous + 6.0 && y > self.inner.top_h.get())
        };
        if hide != hidden {
            self.inner.chrome_hidden.set(hide);
            self.place_chrome();
        }
    }

    pub(crate) fn visible_rows(&self, start: usize) {
        self.inner.visible.set(start);
    }

    /// Keep the same fraction of the chapter after a typography change reflows its content.
    /// The next scroll report has the new extent, and `poll_motion` lands the target.
    pub(crate) fn preserve_place(&self) {
        if self.inner.key.borrow().is_empty() {
            return;
        }
        self.inner
            .pending_fraction
            .set(Some(self.inner.fraction.get()));
        self.inner.restoring.set(true);
    }

    pub(crate) fn layout_moved(&self, tx: &mut Tx) {
        self.inner.last_motion.set(now_ms() as f64);
        tx.live_only();
        tx.wake_after(Duration::from_millis(250));
    }

    pub(crate) fn take_anchor(&self) -> Option<(String, usize)> {
        let anchor = self.inner.anchor_target.take()?;
        self.inner.restoring.set(true);
        Some((self.inner.key.borrow().clone(), anchor))
    }

    pub(crate) fn poll_motion(&self) -> Frame {
        let Some(y) = self.inner.want_y.take() else {
            return Frame::default();
        };
        if (self.inner.scroll.borrow().offset - y).abs() > 0.5 {
            self.inner.restoring.set(true);
        }
        Frame { move_to: Some(y) }
    }

    pub(crate) fn poll_save(&self, now_ms: f64) -> Option<Save> {
        if self.inner.save_requested.replace(false) {
            return self.take_save();
        }
        if now_ms - self.inner.last_motion.get() >= SAVE_IDLE_MS
            && (self.inner.fraction.get() - self.inner.last_saved.get()).abs() > SAVE_DIRTY
        {
            return self.take_save();
        }
        None
    }

    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn request_save(&self) {
        self.inner.save_requested.set(true);
    }

    pub(crate) fn save(&self) -> Option<Save> {
        if (self.inner.fraction.get() - self.inner.last_saved.get()).abs() < SAVE_MATCH {
            return None;
        }
        self.take_save()
    }

    fn take_save(&self) -> Option<Save> {
        let key = self.inner.key.borrow().clone();
        if key.is_empty() {
            return None;
        }
        let offset = self.inner.fraction.get();
        self.inner.last_saved.set(offset);
        Some(Save {
            key,
            chapter: self.inner.chapter.get(),
            offset,
            anchor: Some(Anchor {
                paragraph: self.inner.visible.get(),
            }),
        })
    }

    pub(crate) fn leave(&self) -> Option<Save> {
        let save = self.save();
        self.reset();
        save
    }

    pub(crate) fn wheel(&self, ev: WheelEvent, tx: &mut Tx) -> bool {
        let key = self.inner.motion_key.borrow().clone();
        if key.is_empty() {
            return false;
        }
        self.inner.scroll.borrow_mut().wheel(&key, ev, tx)
    }

    pub(crate) fn step(&self, delta: f32, tx: &mut Tx) -> bool {
        let key = self.inner.motion_key.borrow().clone();
        if key.is_empty() {
            return false;
        }
        self.inner.scroll.borrow_mut().step(&key, delta, tx)
    }

    pub(crate) fn progress(&self) -> Live<f32> {
        self.inner.progress.clone()
    }

    pub(crate) fn percent(&self) -> LiveText {
        self.inner.percent.clone()
    }

    fn set_percent(&self, fraction: f32) {
        let percent = (fraction.clamp(0.0, 1.0) * 100.0).round() as u8;
        if self.inner.percent_value.replace(percent) != percent {
            self.inner.percent.set(format!("{percent}%"));
        }
    }

    /// Reveal the reader chrome after a transient mode hid or scroll-suppressed it.
    pub(crate) fn reveal_chrome(&self) {
        if self.inner.chrome_hidden.replace(false) {
            self.place_chrome();
        }
    }

    pub(crate) fn chrome_top(&self) -> Live<[f32; 2]> {
        self.inner.chrome_top.clone()
    }

    pub(crate) fn chrome_bottom(&self) -> Live<[f32; 2]> {
        self.inner.chrome_bottom.clone()
    }

    #[cfg(test)]
    pub(crate) fn set_place(&self, fraction: f32) {
        let fraction = fraction.clamp(0.0, 1.0);
        self.inner.fraction.set(fraction);
        self.set_percent(fraction);
        self.inner.progress.set(overall_progress(
            self.inner.chapter.get(),
            self.inner.chapters.get(),
            fraction,
        ));
    }

    #[cfg(test)]
    pub(crate) fn offset(&self) -> f32 {
        self.inner.fraction.get()
    }

    #[cfg(test)]
    pub(crate) fn seek(&self, fraction: f32) {
        self.inner
            .pending_fraction
            .set(Some(fraction.clamp(0.0, 1.0)));
    }

    #[cfg(test)]
    pub(crate) fn save_requested(&self) -> bool {
        self.inner.save_requested.get()
    }

    #[cfg(test)]
    pub(crate) fn set_motion_time(&self, at: f64) {
        self.inner.last_motion.set(at);
    }

    #[cfg(test)]
    pub(crate) fn visible(&self) -> usize {
        self.inner.visible.get()
    }

    #[cfg(test)]
    pub(crate) fn chrome_hidden(&self) -> bool {
        self.inner.chrome_hidden.get()
    }

    fn reset(&self) {
        self.inner.key.borrow_mut().clear();
        self.inner.motion_key.borrow_mut().clear();
        self.inner.chapter.set(0);
        self.inner.chapters.set(1);
        self.inner.fraction.set(0.0);
        self.inner.visible.set(0);
        self.inner.pending_fraction.set(None);
        self.inner.anchor_target.set(None);
        self.inner.want_y.set(None);
        self.inner.restoring.set(false);
        self.inner.chrome_hidden.set(false);
        self.inner.last_y.set(0.0);
        self.inner.last_motion.set(0.0);
        self.inner.save_requested.set(false);
        self.inner.last_saved.set(0.0);
        self.inner.progress.set(0.0);
        self.inner.percent.set("0%");
        self.inner.percent_value.set(0);
        self.inner.chrome_top.set([0.0, 0.0]);
        self.inner.chrome_bottom.set([0.0, 0.0]);
        self.inner.scroll.borrow_mut().stop();
    }
}

fn overall_progress(chapter: usize, chapters: usize, fraction: f32) -> f32 {
    ((chapter as f32 + fraction) / chapters.max(1) as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::{Place, Progress};

    fn session() -> ReaderSession {
        ReaderSession::new(Rc::new(RefCell::new(ScrollKinetics::default())))
    }

    #[test]
    fn open_prefers_an_anchor_and_arms_the_row_target() {
        let session = session();
        let plan = Progress::first(Place::new(3, 0.5, 10), Some(Anchor { paragraph: 7 }))
            .restore_plan(3, 20);
        let save = session.open("novel".into(), 3, 10, plan, 20, 52.0, 56.0);
        assert_eq!(save.offset, 0.5);
        assert_eq!(save.anchor, Some(Anchor { paragraph: 7 }));
        assert_eq!(session.take_anchor(), Some(("novel".into(), 7)));
    }

    #[test]
    fn open_without_an_anchor_uses_the_fraction() {
        let session = session();
        let plan = Progress::first(Place::new(3, 0.5, 10), None).restore_plan(3, 20);
        session.open("novel".into(), 3, 10, plan, 20, 52.0, 56.0);
        assert_eq!(session.take_anchor(), None);
        assert_eq!(session.poll_motion().move_to, None);
    }

    #[test]
    fn save_is_thresholded_and_the_pagehide_latch_is_consumed() {
        let session = session();
        let plan = Progress::first(Place::new(0, 0.0, 10), None).restore_plan(0, 20);
        session.open("novel".into(), 0, 10, plan, 20, 52.0, 56.0);
        session.set_place(0.01);
        assert!(session.poll_save(now_ms() as f64).is_none());
        session.request_save();
        let save = session.poll_save(now_ms() as f64).expect("pagehide save");
        assert!((save.offset - 0.01).abs() < 0.001);
        assert!(session.poll_save(now_ms() as f64).is_none());
    }

    #[test]
    fn idle_save_waits_for_the_threshold_and_dirty_place() {
        let session = session();
        let plan = Progress::first(Place::new(0, 0.0, 1), None).restore_plan(0, 3);
        session.open("novel".into(), 0, 3, plan, 3, 52.0, 56.0);
        session.set_place(0.5);
        let now = now_ms() as f64;
        session.set_motion_time(now);
        assert!(session.poll_save(now).is_none());
        session.set_motion_time(now - 300.0);
        let save = session.poll_save(now).expect("idle save");
        assert!((save.offset - 0.5).abs() < 0.001);
        assert!(session.poll_save(now).is_none());
    }

    #[test]
    fn leave_saves_then_resets() {
        let session = session();
        let plan = Progress::first(Place::new(2, 0.0, 1), None).restore_plan(2, 5);
        session.open("novel".into(), 2, 5, plan, 5, 52.0, 56.0);
        session.set_place(0.4);
        let save = session.leave().expect("leave save");
        assert!((save.offset - 0.4).abs() < 0.001);
        assert_eq!(session.leave(), None);
        assert_eq!(session.offset(), 0.0);
    }

    #[test]
    fn chrome_layout_uses_the_current_heights() {
        let session = session();
        let plan = Progress::first(Place::new(0, 0.0, 1), None).restore_plan(0, 3);
        session.open("novel".into(), 0, 3, plan, 3, 52.0, 56.0);
        session.layout(60.0, 64.0);
        assert_eq!(session.chrome_top().get(), [0.0, 0.0]);
        assert_eq!(session.chrome_bottom().get(), [0.0, 0.0]);
        assert!(!session.chrome_hidden());
    }
}
