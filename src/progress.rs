use crate::State;
use crate::catalog::{NOVELS, Novel};
use crate::store::{Progress, now_ms};

pub(crate) fn ago(at: u64) -> String {
    let seconds = now_ms().saturating_sub(at) / 1000;
    match seconds {
        0..=9 => "just now".into(),
        10..=59 => format!("{seconds}s ago"),
        60..=3_599 => format!("{}m ago", seconds / 60),
        3_600..=86_399 => format!("{}h ago", seconds / 3_600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}

pub(crate) fn continue_entry(s: &State) -> Option<(usize, Progress)> {
    s.profile
        .progress
        .iter()
        .filter_map(|(id, p)| {
            NOVELS
                .iter()
                .position(|n| n.id == id)
                .map(|i| (i, p.clone()))
        })
        .max_by_key(|(_, p)| p.updated_at)
}

pub(crate) fn percent(progress: &Progress, novel: &Novel) -> u32 {
    let chapters = novel.chapters.len().max(1) as f32;
    let through = (progress.chapter.min(novel.chapters.len().saturating_sub(1)) as f32
        + progress.offset.clamp(0.0, 1.0))
        / chapters;
    (through * 100.0).round().clamp(1.0, 100.0) as u32
}

pub(crate) fn source_percent(progress: &Progress, chapters: usize) -> u32 {
    let total = chapters.max(1) as f32;
    let through = (progress.chapter.min(chapters.saturating_sub(1)) as f32
        + progress.offset.clamp(0.0, 1.0))
        / total;
    (through * 100.0).round().clamp(1.0, 100.0) as u32
}
