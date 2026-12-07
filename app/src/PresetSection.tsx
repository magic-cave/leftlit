import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Item } from '@astryxdesign/core/Item';
import { List } from '@astryxdesign/core/List';
import { Stack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { Token } from '@astryxdesign/core/Token';
import { useState } from 'react';
import { openPort, restartPreset, startPreset, stopPreset } from './agent';
import { formatBytes, shortenPath } from './format';
import { useLocale, useTranslate, type Translate } from './i18n';
import type { PortConflict } from './protocol/PortConflict';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetState } from './protocol/PresetState';
import type { PresetView } from './protocol/PresetView';
import { describeFailure } from './requestFailure';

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

export const PresetSection = ({ presets, configError, home }: { presets: PresetView[]; configError: string | null; home: string }) => {
  const t = useTranslate();
  return (
    <Stack gap={1}>
      {configError && <Banner status="warning" title={t('presetConfigError', { detail: configError })} />}
      {presets.length > 0 && (
        <List header={t('presets')} density="compact" hasDividers>
          {presets.map((preset) => (
            <PresetRow key={preset.name} preset={preset} home={home} />
          ))}
        </List>
      )}
    </Stack>
  );
};

const PresetRow = ({ preset, home }: { preset: PresetView; home: string }) => {
  const t = useTranslate();
  const locale = useLocale();
  const showToast = useToast();
  const [conflicts, setConflicts] = useState<PortConflict[]>([]);
  const isLive = preset.pid !== null;
  const state = stateLabel(t, preset.state);
  const ports = preset.ports.length > 0 ? preset.ports : preset.expected_ports;

  const showFailure = (context: string, error: unknown) => {
    const reason = describeFailure(t, `${context} Preset ${preset.name}`, error);
    showToast({ type: 'error', body: t('presetFailed', { name: preset.name, reason }), uniqueID: `preset-${preset.name}` });
  };

  const applyStartResult = (result: PresetStartResult) => setConflicts(result.is_started ? [] : result.port_conflicts);

  const toggle = async (isOn: boolean) => {
    try {
      if (isOn) {
        applyStartResult(await startPreset(preset.name, false));
      } else {
        setConflicts([]);
        await stopPreset(preset.name);
      }
    } catch (error: unknown) {
      showFailure(isOn ? 'Starting' : 'Stopping', error);
    }
  };

  const restart = async () => {
    try {
      applyStartResult(await restartPreset(preset.name, false));
    } catch (error: unknown) {
      showFailure('Restarting', error);
    }
  };

  const startAnyway = async () => {
    try {
      applyStartResult(await startPreset(preset.name, true));
    } catch (error: unknown) {
      showFailure('Starting', error);
    }
  };

  return (
    <Item
      label={
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Text weight="semibold">{preset.name}</Text>
          <Token size="sm" color={state.color} label={state.label} />
        </Stack>
      }
      description={
        <Stack gap={0.5}>
          <Text type="supporting" color="secondary" maxLines={1} hasTruncateTooltip>
            {isLive ? t('presetMeta', { memory: formatBytes(locale, preset.memory_bytes), cwd: shortenPath(preset.cwd, home) }) : shortenPath(preset.cwd, home)}
          </Text>
          <Text type="code" color="secondary" maxLines={1} hasTruncateTooltip>
            {preset.command}
          </Text>
          {conflicts.length > 0 && (
            <Banner
              status="warning"
              title={t('presetPortsInUse', { conflicts: conflicts.map((conflict) => `:${conflict.port} ${conflict.name} (${conflict.pid})`).join(', ') })}
              description={t('presetPortsInUseHint')}
              endContent={<Button variant="secondary" size="sm" label={t('presetStartAnyway')} clickAction={startAnyway} />}
              isDismissable
              onDismiss={() => setConflicts([])}
            />
          )}
        </Stack>
      }
      endContent={
        <Stack direction="horizontal" gap={1} vAlign="center" wrap="wrap" hAlign="end">
          {ports.map((port) => (
            <Token
              key={port}
              size="sm"
              color={preset.ports.includes(port) ? 'blue' : 'gray'}
              label={`:${port}`}
              description={t('openInBrowser', { port })}
              onClick={() => void openPort(port).catch((error: unknown) => console.error('Opening the port failed:', error))}
            />
          ))}
          {isLive && <Button variant="ghost" size="sm" label={t('presetRestart')} clickAction={restart} />}
          <Switch size="sm" label={t('presetSwitch', { name: preset.name })} isLabelHidden value={isLive} changeAction={toggle} />
        </Stack>
      }
    />
  );
};
