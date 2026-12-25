//! Hands the start of a new Preset from the popover to the settings window, whose form is too
//! wide for the popover. The window may be open already or still loading, so the draft waits here
//! until the window takes it.

use std::sync::{Mutex, MutexGuard, PoisonError};

use leftlit_core::preset::PresetDefinition;
use leftlit_core::protocol::StopRequest;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Tells an open settings window that a draft waits. It carries nothing: a command line can hold
/// a token, so the draft goes only to the window that asks for it.
// Constraint: matches the name app/src/usePresetDraft.ts listens to.
pub const PRESET_DRAFT_EVENT: &str = "preset-draft";

/// A Preset to be added, as far as it is known; the user completes and saves it in the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct PresetDraft {
    pub host_id: String,
    /// Unknown fields are empty.
    pub definition: PresetDefinition,
    /// The Leftover it was read from, which the Preset can replace once it is saved; `None`
    /// without one, or when `stop` does not accept it.
    pub leftover: Option<StopRequest>,
}

#[derive(Default)]
pub struct PresetHandoff {
    waiting: Mutex<Option<PresetDraft>>,
}

impl PresetHandoff {
    /// Replaces a draft nobody took: the newest is the one the user asked for.
    pub fn put(&self, draft: PresetDraft) {
        *self.lock() = Some(draft);
    }

    pub fn take(&self) -> Option<PresetDraft> {
        self.lock().take()
    }

    fn lock(&self) -> MutexGuard<'_, Option<PresetDraft>> {
        // A panic while holding the lock leaves plain data behind, which is still usable.
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> PresetDraft {
        PresetDraft {
            host_id: "local".into(),
            definition: PresetDefinition {
                name: name.into(),
                command: "pnpm dev".into(),
                cwd: "~/dev/web".into(),
                ports: vec![5173],
                env: Default::default(),
            },
            leftover: None,
        }
    }

    #[test]
    fn hands_the_newest_draft_over_once() {
        let handoff = PresetHandoff::default();
        handoff.put(draft("web"));
        handoff.put(draft("api"));

        assert_eq!(handoff.take(), Some(draft("api")));
        assert_eq!(handoff.take(), None);
    }
}
