import { Token } from '@astryxdesign/core/Token';
import { useTranslate, type Translate } from './i18n';
import type { PresetState } from './protocol/PresetState';

type TokenColor = 'green' | 'blue' | 'red' | 'gray';

const stateLabel = (t: Translate, state: PresetState): { label: string; color: TokenColor } => {
  switch (state.state) {
    case 'running':
      return { label: t('presetStateRunning'), color: 'green' };
    case 'starting':
      return { label: t('presetStateStarting'), color: 'blue' };
    case 'exited':
      return { label: state.code === null ? t('presetStateExitedUnknown') : t('presetStateExited', { code: state.code }), color: 'red' };
    case 'stopped':
      return { label: t('presetStateStopped'), color: 'gray' };
  }
};

export const PresetStateToken = ({ state }: { state: PresetState }) => {
  const t = useTranslate();
  const { label, color } = stateLabel(t, state);
  return <Token size="sm" color={color} label={label} />;
};
