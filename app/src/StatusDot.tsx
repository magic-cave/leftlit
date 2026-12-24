import type { Translate } from './i18n';
import { findPortShift, formatPorts } from './presetPorts.ts';
import type { PresetView } from './protocol/PresetView';
import type { Snapshot } from './protocol/Snapshot';
import './shared.css';

export type DotTone = 'on' | 'starting' | 'shifted' | 'failed' | 'off' | 'leftover' | 'duplicate' | 'hidden';

export const StatusDot = ({ tone }: { tone: DotTone }) => <i className="ll-dot" data-tone={tone} aria-hidden />;

export const presetTone = (preset: PresetView, snapshot: Snapshot): DotTone => {
  switch (preset.state.state) {
    case 'running':
      return 'on';
    case 'starting':
      return findPortShift(preset, snapshot) ? 'shifted' : 'starting';
    case 'exited':
      return 'failed';
    case 'stopped':
      return 'off';
  }
};

/** Only the in-between and failed states, since the dot and the switch already say on or off. */
export const presetStateNote = (t: Translate, preset: PresetView, snapshot: Snapshot): string | null => {
  const { state } = preset;
  switch (state.state) {
    case 'starting': {
      const shift = findPortShift(preset, snapshot);
      return shift
        ? t('presetStateShiftedNote', { expected: formatPorts(shift.expected) })
        : t('presetStateStarting');
    }
    case 'exited':
      return state.code === null ? t('presetStateExitedUnknown') : t('presetStateExited', { code: state.code });
    case 'running':
    case 'stopped':
      return null;
  }
};

/** Every state spelled out, where no switch stands next to the dot. */
export const presetStateLabel = (t: Translate, preset: PresetView, snapshot: Snapshot): string => {
  const shift = preset.state.state === 'starting' ? findPortShift(preset, snapshot) : null;
  if (shift) {
    return t('presetStateShifted', { expected: formatPorts(shift.expected), actual: formatPorts(shift.actual) });
  }
  return (
    presetStateNote(t, preset, snapshot) ?? t(preset.state.state === 'running' ? 'presetStateRunning' : 'presetStateStopped')
  );
};
