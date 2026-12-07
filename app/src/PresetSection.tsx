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
import { openLogWindow, openPort, restartPreset, startPreset, stopPreset } from './agent';
import { formatBytes, shortenPath } from './format';
import { browserAddress, useScopedHost } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import type { PortConflict } from './protocol/PortConflict';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetView } from './protocol/PresetView';
import { PresetStateToken } from './PresetStateToken';
import { describeFailure } from './requestFailure';

export const PresetSection = ({ presets, configError, home }: { presets: PresetView[]; configError: string | null; home: string }) => {
  const t = useTranslate();
  return (
    <Stack gap={1}>
      {configError && <Banner status="warning" title={t('presetConfigError', { detail: configError })} />}
      {presets.length > 0 && (
        <List header={t('presets')} density="compact" hasDividers>
          {presets.map((preset) => (
            <PresetRow key={preset.definition.name} preset={preset} home={home} />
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
  const host = useScopedHost();
  const [conflicts, setConflicts] = useState<PortConflict[]>([]);
  const { name, command, cwd } = preset.definition;
  const isLive = preset.pid !== null;
  const ports = preset.ports.length > 0 ? preset.ports : preset.definition.ports;

  const showFailure = (context: string, error: unknown) => {
    const reason = describeFailure(t, `${context} Preset ${name}`, error);
    showToast({ type: 'error', body: t('presetFailed', { name, reason }), uniqueID: `preset-${name}` });
  };

  const applyStartResult = (result: PresetStartResult) => setConflicts(result.is_started ? [] : result.port_conflicts);

  const toggle = async (isOn: boolean) => {
    try {
      if (isOn) {
        applyStartResult(await startPreset(host.id, name, false));
      } else {
        setConflicts([]);
        await stopPreset(host.id, name);
      }
    } catch (error: unknown) {
      showFailure(isOn ? 'Starting' : 'Stopping', error);
    }
  };

  const restart = async () => {
    try {
      applyStartResult(await restartPreset(host.id, name, false));
    } catch (error: unknown) {
      showFailure('Restarting', error);
    }
  };

  const startAnyway = async () => {
    try {
      applyStartResult(await startPreset(host.id, name, true));
    } catch (error: unknown) {
      showFailure('Starting', error);
    }
  };

  const showLog = () => void openLogWindow(host.id, name).catch((error: unknown) => console.error('Opening the log window failed:', error));

  return (
    <Item
      label={
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Text weight="semibold">{name}</Text>
          <PresetStateToken state={preset.state} />
        </Stack>
      }
      description={
        <Stack gap={0.5}>
          <Text type="supporting" color="secondary" maxLines={1} hasTruncateTooltip>
            {isLive ? t('presetMeta', { memory: formatBytes(locale, preset.memory_bytes), cwd: shortenPath(cwd, home) }) : shortenPath(cwd, home)}
          </Text>
          <Text type="code" color="secondary" maxLines={1} hasTruncateTooltip>
            {command}
          </Text>
          {!preset.is_defined && (
            <Text type="supporting" color="secondary">
              {t('presetUndefined')}
            </Text>
          )}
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
              description={t('openInBrowser', { address: browserAddress(host), port })}
              onClick={() => void openPort(host.id, port).catch((error: unknown) => console.error('Opening the port failed:', error))}
            />
          ))}
          <Button variant="ghost" size="sm" label={t('presetLogs')} onClick={showLog} />
          {isLive && preset.is_defined && <Button variant="ghost" size="sm" label={t('presetRestart')} clickAction={restart} />}
          <Switch
            size="sm"
            label={t('presetSwitch', { name })}
            isLabelHidden
            value={isLive}
            // A run removed from presets.toml can still be stopped, but there is nothing left to start.
            isDisabled={!isLive && !preset.is_defined}
            disabledMessage={t('presetUndefined')}
            changeAction={toggle}
          />
        </Stack>
      }
    />
  );
};
