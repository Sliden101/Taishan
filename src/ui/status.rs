use crate::prelude::*;
use crate::ui::theme::*;

pub(crate) fn status_color(s: &State, p: Paint) -> Color {
    match s.sync_state {
        SyncState::Synced { .. } => {
            if p.dark {
                oklch(0.72, 0.12, 155.0)
            } else {
                oklch(0.52, 0.12, 155.0)
            }
        }
        SyncState::Syncing | SyncState::SigningIn => p.accent,
        SyncState::Error(_) => {
            if p.dark {
                oklch(0.72, 0.15, 30.0)
            } else {
                oklch(0.56, 0.17, 30.0)
            }
        }
        SyncState::Local => p.t.text_secondary,
    }
}
