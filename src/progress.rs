use crate::store::now_ms;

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
