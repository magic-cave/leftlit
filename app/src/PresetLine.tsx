import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Switch } from '@astryxdesign/core/Switch';
import { useToast } from '@astryxdesign/core/Toast';
import { RotateCw, ScrollText } from 'lucide-react';
import { useState } from 'react';
import { openLogWindow, restartPreset, savePreset, startPreset, stopPreset, stopServer } from './agent';
import { connectionText, mergeConnections } from './connections.ts';
import { FailureLogView, useFailureLog } from './FailureLogView';
import { formatBytes, formatUptime, shortenPath, uptimeSeconds } from './format';
import { hostName, useScopedHost } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import { AllPorts, Line, LineDetail, Ports, SmallButton } from './PopoverLine';
import { failureReport } from './presetFailure.ts';
import {
  blockerTitle,
  expectActualPorts,
  findPortHolders,
  findPortShift,
  formatPorts,
  groupByBlocker,
  isBlockerStoppable,
  type PortBlocker,
  type PortShift,
} from './presetPorts.ts';
import { usePresetRow } from './presetRowScope';
import { loopbackOnlyPorts } from './portTunnels.ts';
import type { PortConflict } from './protocol/PortConflict';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetView } from './protocol/PresetView';
import type { Snapshot } from './protocol/Snapshot';
import { describeFailure, logFailure, reasonFor } from './requestFailure';
import { presetStateNote, presetTone, StatusDot } from './StatusDot';
import { LocalhostButtons, TunnelLines } from './TunnelLine';

export const PresetLine = ({ preset, snapshot }: { preset: PresetView; snapshot: Snapshot }) => {
  const t = useTranslate();
  const locale = useLocale();
  const showToast = useToast();
  const host = useScopedHost();
  const row = usePresetRow(preset.definition.name);
  const [conflicts, setConflicts] = useState<PortConflict[]>([]);
  const [isFreeingPorts, setIsFreeingPorts] = useState(false);
  const { name, command, cwd, ports: expectedPorts } = preset.definition;
  const isLive = preset.pid !== null;
  const canRestart = isLive && preset.is_defined;
  const tone = presetTone(preset, snapshot);
  const stateNote = presetStateNote(t, preset, snapshot);
  const shift = findPortShift(preset, snapshot);
  // A shifted row leads with the port that opened; the closed ones are already in its tag.
  const ports = [...new Set(shift ? [...shift.actual, ...preset.ports] : [...preset.ports, ...expectedPorts])];
  const servers = snapshot.servers.filter((server) => server.preset === name);
  const loopbackPorts = loopbackOnlyPorts(servers);
  const connections = mergeConnections(servers);
  // A refused start comes first: it is newer than the shift it may have come from.
  const fixableShift = canRestart && conflicts.length === 0 ? shift : null;
  const { blockers, unlisted } = groupByBlocker(fixableShift ? findPortHolders(fixableShift.expected, snapshot) : conflicts, snapshot);
  const canFreePorts = blockers.length > 0 && blockers.every(isBlockerStoppable);
  // A refused start is newer than the failure, and its buttons start the Preset too.
  const isFailureShown = row.isFailureShown && conflicts.length === 0;
  const failureLog = useFailureLog({ name, isShown: isFailureShown && row.isOpen, startCount: row.startCount });
  const facts = [
    shortenPath(cwd, snapshot.home),
    preset.pid !== null && t('detailPid', { pid: preset.pid }),
    connections && connectionText(t, locale, connections, snapshot.sampled_at_ms),
  ]
    .filter(Boolean)
    .join(' · ');

  const showFailure = (context: string, error: unknown) => {
    const reason = describeFailure(t, `${context} Preset ${name}`, error);
    showToast({ type: 'error', body: t('presetFailed', { name, reason }), uniqueID: `preset-${name}` });
  };

  // A conflict opens the row, so the warning and its buttons sit right under the switch that was flipped.
  const applyStartResult = (result: PresetStartResult) => {
    const nextConflicts = result.is_started ? [] : result.port_conflicts;
    setConflicts(nextConflicts);
    if (nextConflicts.length > 0) row.open();
  };

  const start = async (context: string, requestStart: () => Promise<PresetStartResult>) => {
    let isStarted = false;
    row.beginStart();
    try {
      const result = await requestStart();
      isStarted = result.is_started;
      applyStartResult(result);
    } catch (error: unknown) {
      showFailure(context, error);
    } finally {
      row.finishStart(isStarted);
    }
  };

  const toggle = async (isOn: boolean) => {
    if (isOn) return start('Starting', () => startPreset(host.id, name, false));
    try {
      setConflicts([]);
      await stopPreset(host.id, name);
    } catch (error: unknown) {
      showFailure('Stopping', error);
    }
  };

  const restart = () => start('Restarting', () => restartPreset(host.id, name, false));

  const startAnyway = () => start('Starting', () => startPreset(host.id, name, true));

  const copyFailureReport = async () => {
    const exitCode = preset.state.state === 'exited' ? preset.state.code : null;
    const report = failureReport(t, { definition: preset.definition, hostName: hostName(t, host), exitCode, log: failureLog });
    try {
      // The clipboard API is missing outside a secure context (the review server on a LAN address), so its absence fails the same way.
      await navigator.clipboard.writeText(report);
      showToast({ body: t('presetReportCopied', { name }), uniqueID: `preset-${name}` });
    } catch (error: unknown) {
      console.error(`Copying the failure of Preset ${name} failed:`, error);
      showToast({ type: 'error', body: t('copyFailed'), uniqueID: `preset-${name}` });
    }
  };

  /** False when the start must not go on; the reason is then already on screen. */
  const stopBlocker = async (blocker: PortBlocker, isAnotherStopped: boolean): Promise<boolean> => {
    const { pid, preset: owner, started_at: startedAt } = blocker.server;
    try {
      await (owner === null ? stopServer(host.id, pid, startedAt) : stopPreset(host.id, owner));
      return true;
    } catch (error: unknown) {
      const project = blockerTitle(blocker);
      const { code } = logFailure(`Stopping ${project} (PID ${pid})`, error);
      // Servers of one dev command often exit together, so stopping the first may have taken this one along.
      if (isAnotherStopped && code === 'process_not_found') return true;
      const reason = reasonFor(t, code);
      showToast({ type: 'error', body: t('stopFailed', { project, reason }), uniqueID: `preset-${name}` });
      return false;
    }
  };

  const freePortsAndStart = async () => {
    setIsFreeingPorts(true);
    try {
      // Intentionally sequential: when one cannot be stopped, the rest keep running and the Preset is left as it was.
      for (const [index, blocker] of blockers.entries()) {
        if (!(await stopBlocker(blocker, index > 0))) return;
      }
      await (fixableShift ? restart() : toggle(true));
    } finally {
      setIsFreeingPorts(false);
    }
  };

  const saveActualPorts = async (actualShift: PortShift) => {
    try {
      await savePreset(host.id, name, expectActualPorts(preset.definition, actualShift));
      showToast({ body: t('presetSaved', { name }), uniqueID: `preset-${name}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Saving Preset ${name}`, error);
      showToast({ type: 'error', body: t('presetSaveFailed', { reason }), uniqueID: `preset-${name}` });
    }
  };

  const freePortsLabel = () => {
    if (fixableShift) return t('presetFreeAndRestart', { ports: formatPorts(blockers.flatMap((blocker) => blocker.ports)) });
    const [first, ...others] = blockers.map(blockerTitle);
    return first !== undefined && others.length === 0 ? t('presetStopAndStart', { name: first }) : t('presetStopManyAndStart', { count: blockers.length });
  };

  const showLog = () => void openLogWindow(host.id, name).catch((error: unknown) => console.error('Opening the log window failed:', error));

  const restartButton = <SmallButton label={t('presetRestart')} onClick={() => void restart()} isDisabled={isFreeingPorts} />;

  return (
    <Line
      isOpen={row.isOpen}
      onToggle={row.toggle}
      isQuiet={!isLive}
      title={
        <>
          <StatusDot tone={tone} />
          <span className="ll-row-name ll-truncate">{name}</span>
          {stateNote && (
            <span className="ll-tag" data-tone={tone} title={stateNote}>
              {stateNote}
            </span>
          )}
        </>
      }
      // Constraint: the shifted tag takes the room of these icons on a 380px row; the opened row has the actions as words.
      hoverActions={
        !shift && (
          <>
            <IconButton variant="ghost" size="sm" icon={<Icon icon={ScrollText} />} label={t('presetLogs')} tooltip={t('presetLogs')} onClick={showLog} />
            {canRestart && (
              <IconButton variant="ghost" size="sm" icon={<Icon icon={RotateCw} />} label={t('presetRestart')} tooltip={t('presetRestart')} clickAction={restart} />
            )}
          </>
        )
      }
      ports={<Ports ports={ports} loopbackPorts={loopbackPorts} openPorts={preset.ports} />}
      notice={<TunnelLines ports={ports} />}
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
          ports={<AllPorts ports={ports} loopbackPorts={loopbackPorts} openPorts={preset.ports} />}
          notes={
            <>
              {!preset.is_defined && <div className="ll-detail-note">{t('presetUndefined')}</div>}
              {isFailureShown && <FailureLogView name={name} log={failureLog} />}
              {conflicts.length > 0 && (
                <div role="alert">
                  <PortBlockerNotes blockers={blockers} unlisted={unlisted} snapshot={snapshot} />
                  <div className="ll-detail-note">{t('presetPortsInUseHint')}</div>
                </div>
              )}
              {fixableShift && <PortBlockerNotes blockers={blockers} unlisted={unlisted} snapshot={snapshot} />}
              {fixableShift && blockers.length === 0 && (
                <div className="ll-detail-note">{t('presetRestartReturns', { ports: formatPorts(fixableShift.expected) })}</div>
              )}
            </>
          }
          actions={
            <>
              {isFailureShown && preset.is_defined && <SmallButton label={t('presetStartAgain')} onClick={() => void toggle(true)} />}
              {isFailureShown && (
                <SmallButton label={t('presetCopyReport')} onClick={() => void copyFailureReport()} isDisabled={failureLog.kind === 'loading'} />
              )}
              {canFreePorts && <SmallButton label={freePortsLabel()} onClick={() => void freePortsAndStart()} isDisabled={isFreeingPorts} />}
              {conflicts.length > 0 && <SmallButton label={t('presetStartAnyway')} onClick={() => void startAnyway()} isDisabled={isFreeingPorts} />}
              {fixableShift && blockers.length === 0 && restartButton}
              {fixableShift && (
                <SmallButton
                  label={t('presetSaveActualPorts', { ports: formatPorts(fixableShift.actual) })}
                  onClick={() => void saveActualPorts(fixableShift)}
                  isDisabled={isFreeingPorts}
                />
              )}
              <LocalhostButtons ports={preset.ports} loopbackPorts={loopbackPorts} />
              <SmallButton label={t('presetLogs')} onClick={showLog} />
              {/* Restarting a shifted Preset whose port is still taken would only leave it stopped. */}
              {canRestart && !shift && restartButton}
            </>
          }
        />
      }
    />
  );
};

/** Who holds the expected ports, one line each, and why Leftlit cannot stop the ones it leaves alone. */
const PortBlockerNotes = ({ blockers, unlisted, snapshot }: { blockers: PortBlocker[]; unlisted: PortConflict[]; snapshot: Snapshot }) => {
  const t = useTranslate();
  const describe = (blocker: PortBlocker) =>
    [
      t('portBlocker', {
        ports: formatPorts(blocker.ports),
        name: blockerTitle(blocker),
        uptime: formatUptime(t, uptimeSeconds(blocker.server, snapshot.sampled_at_ms)),
      }),
      !isBlockerStoppable(blocker) && t(blocker.server.role === 'hidden' ? 'portBlockerHidden' : 'portBlockerAgent'),
    ]
      .filter(Boolean)
      .join(' ');
  const lines = [
    ...blockers.map((blocker) => ({ key: `blocker-${blocker.server.pid}`, text: describe(blocker) })),
    ...unlisted.map((conflict) => ({ key: `unlisted-${conflict.port}-${conflict.pid}`, text: t('portBlockerUnlisted', { ...conflict }) })),
  ];
  return lines.map(({ key, text }) => (
    <div key={key} className="ll-detail-note">
      <Icon icon="warning" color="warning" size="xsm" />
      <span>{text}</span>
    </div>
  ));
};
