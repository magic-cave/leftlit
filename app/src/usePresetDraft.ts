import { listen } from '@tauri-apps/api/event';
import { useEffect } from 'react';
import { takePresetDraft } from './agent';
import type { PresetDraft } from './host/PresetDraft';

// Constraint: the event name matches PRESET_DRAFT_EVENT in src-tauri/src/preset_handoff.rs.
const PRESET_DRAFT_EVENT = 'preset-draft';

/** Takes each Preset the popover started, whether this window was open already or opened for it. Keep `onDraft` the same between renders. */
export const usePresetDraft = (onDraft: (draft: PresetDraft) => void) => {
  useEffect(() => {
    let isActive = true;
    const takeDraft = () => {
      if (!isActive) return;
      takePresetDraft()
        .then((draft) => {
          if (isActive && draft) onDraft(draft);
        })
        .catch((error: unknown) => console.error('Taking the started Preset failed:', error));
    };
    const unlisten = listen(PRESET_DRAFT_EVENT, takeDraft);
    // Goal: a draft put down before this window listened is taken too, so the first look comes once it does.
    unlisten.catch((error: unknown) => console.error('Subscribing to started Presets failed:', error)).finally(takeDraft);
    return () => {
      isActive = false;
      unlisten.then((stop) => stop()).catch((error: unknown) => console.error('Unsubscribing from started Presets failed:', error));
    };
  }, [onDraft]);
};
