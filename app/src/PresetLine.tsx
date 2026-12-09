import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Switch } from '@astryxdesign/core/Switch';
import { useToast } from '@astryxdesign/core/Toast';
import { RotateCw, ScrollText } from 'lucide-react';
import { useState } from 'react';
import { openLogWindow, restartPreset, startPreset, stopPreset } from './agent';
import { formatBytes, shortenPath } from './format';
import { useScopedHost } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import { AllPorts, Line, LineDetail, Ports, SmallButton } from './PopoverLine';
import type { PortConflict } from './protocol/PortConflict';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetView } from './protocol/PresetView';
import { describeFailure } from './requestFailure';
import { presetStateNote, presetTone, StatusDot } from './StatusDot';

export const PresetLine = ({ preset, home }: { preset: PresetView; home: string }) => {
  const t = useTranslate();
  const locale = useLocale();
  const showToast = useToast();
  const host = useScopedHost();
  const [isOpen, setIsOpen] = useState(false);
  const [conflicts, setConflicts] = useState<PortConflict[]>([]);
  const { name, command, cwd, ports: expectedPorts } = preset.definition;
  const isLive = preset.pid !== null;
  const canRestart = isLive && preset.is_defined;
  const tone = presetTone(preset.state);
  const stateNote = presetStateNote(t, preset.state);
  const ports = [...new Set([...preset.ports, ...expectedPorts])];
  const facts = [shortenPath(cwd, home), preset.pid !== null && t('detailPid', { pid: preset.pid })].filter(Boolean).join(' · ');

  const showFailure = (context: string, error: unknown) => {
    const reason = describeFailure(t, `${context} Preset ${name}`, error);
    showToast({ type: 'error', body: t('presetFailed', { name, reason }), uniqueID: `preset-${name}` });
  };

  // A conflict opens the row, so the warning and "start anyway" sit right under the switch that was flipped.
  const applyStartResult = (result: PresetStartResult) => {
    const nextConflicts = result.is_started ? [] : result.port_conflicts;
    setConflicts(nextConflicts);
    if (nextConflicts.length > 0) setIsOpen(true);
  };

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
    <Line
      isOpen={isOpen}
      onToggle={() => setIsOpen((current) => !current)}
      isQuiet={!isLive}
      title={
        <>
          <StatusDot tone={tone} />
          <span className="ll-row-name ll-truncate">{name}</span>
          {stateNote && (
            <span className="ll-tag" data-tone={tone}>
              {stateNote}
            </span>
          )}
        </>
      }
      hoverActions={
        <>
          <IconButton variant="ghost" size="sm" icon={<Icon icon={ScrollText} />} label={t('presetLogs')} tooltip={t('presetLogs')} onClick={showLog} />
          {canRestart && (
            <IconButton variant="ghost" size="sm" icon={<Icon icon={RotateCw} />} label={t('presetRestart')} tooltip={t('presetRestart')} clickAction={restart} />
          )}
        </>
      }
      ports={<Ports ports={ports} openPorts={preset.ports} />}
      memory={isLive ? formatBytes(locale, preset.memory_bytes) : ''}
      tail={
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
      }
      opened={
        <LineDetail
          command={command}
          facts={facts}
          ports={<AllPorts ports={ports} openPorts={preset.ports} />}
          notes={
            <>
              {!preset.is_defined && <div className="ll-detail-note">{t('presetUndefined')}</div>}
              {conflicts.length > 0 && (
                <div className="ll-detail-note" role="alert">
                  <Icon icon="warning" color="warning" size="xsm" />
                  <span>
                    {t('presetPortsInUse', { conflicts: conflicts.map((conflict) => `:${conflict.port} ${conflict.name} (${conflict.pid})`).join(', ') })}{' '}
                    {t('presetPortsInUseHint')}
                  </span>
                </div>
              )}
            </>
          }
          actions={
            <>
              {conflicts.length > 0 && <SmallButton label={t('presetStartAnyway')} onClick={() => void startAnyway()} />}
              <SmallButton label={t('presetLogs')} onClick={showLog} />
              {canRestart && <SmallButton label={t('presetRestart')} onClick={() => void restart()} />}
            </>
          }
        />
      }
    />
  );
};
