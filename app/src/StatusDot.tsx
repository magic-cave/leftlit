import type { Translate } from './i18n';
import type { PresetState } from './protocol/PresetState';
import './shared.css';

export type DotTone = 'on' | 'starting' | 'failed' | 'off' | 'leftover' | 'duplicate' | 'hidden';

export const StatusDot = ({ tone }: { tone: DotTone }) => <i className="ll-dot" data-tone={tone} aria-hidden />;

export const presetTone = (state: PresetState): DotTone => {
  switch (state.state) {
    case 'running':
      return 'on';
    case 'starting':
      return 'starting';
    case 'exited':
      return 'failed';
    case 'stopped':
      return 'off';
  }
};

/** Only the in-between and failed states, since the dot and the switch already say on or off. */
export const presetStateNote = (t: Translate, state: PresetState): string | null => {
  switch (state.state) {
    case 'starting':
      return t('presetStateStarting');
    case 'exited':
      return state.code === null ? t('presetStateExitedUnknown') : t('presetStateExited', { code: state.code });
    case 'running':
    case 'stopped':
      return null;
  }
};

/** Every state spelled out, where no switch stands next to the dot. */
export const presetStateLabel = (t: Translate, state: PresetState): string =>
  presetStateNote(t, state) ?? t(state.state === 'running' ? 'presetStateRunning' : 'presetStateStopped');
