// PROTOTYPE: the popover redrawn with one-line rows. Variant `a` stacks the Hosts, `b` splits them into tabs.
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Switch } from '@astryxdesign/core/Switch';
import { useState, type ReactNode } from 'react';
import { openLogWindow, openPort, openSettingsWindow, openTableWindow, quitApp, refreshHost, restartPreset, startPreset, stopPreset, stopServer } from '../agent';
import { folderName, formatBytes, formatUptime, serverTitle, shortenPath } from '../format';
import type { HostEntry } from '../host/HostEntry';
import { hostName, lastSeenText } from '../hostScope';
import { useLocale, useTranslate } from '../i18n';
import type { DuplicateGroup } from '../protocol/DuplicateGroup';
import type { PresetView } from '../protocol/PresetView';
import type { Server } from '../protocol/Server';
import type { Snapshot } from '../protocol/Snapshot';
import type { SweepSelection } from '../protocol/SweepSelection';
import { useSweep } from '../SweepDialog';
import { useHosts } from '../useHosts';
import { ExpandIcon, GearIcon, LogIcon, RestartIcon } from './icons';
import './prototype.css';

const MILLISECONDS_PER_SECOND = 1000;

const SEGMENTS = [
  { key: 'preset_bytes', color: 'var(--color-success)', label: 'Preset' },
  { key: 'leftover_bytes', color: 'var(--color-accent)', label: '남은 서버' },
  { key: 'duplicate_bytes', color: 'var(--color-warning)', label: '중복' },
] as const;

type SweepHost = (host: HostEntry, selection: SweepSelection) => void;

const logFailure = (context: string) => (error: unknown) => console.error(`${context} failed:`, error);

const connectedSnapshot = (host: HostEntry): Snapshot | null => (host.view.status === 'connected' ? host.view.snapshot : null);

const hostBytes = (snapshot: Snapshot) => snapshot.summary.preset_bytes + snapshot.summary.leftover_bytes + snapshot.summary.duplicate_bytes;

export const PopoverNext = ({ variant }: { variant: 'a' | 'b' }) => {
  const t = useTranslate();
  const hosts = useHosts();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const [selectedHostId, setSelectedHostId] = useState<string | null>(null);
  const { begin: beginSweep, dialog: sweepDialog } = useSweep();

  const sweepHost: SweepHost = (host, selection) => beginSweep([{ hostId: host.id, hostName: hostName(t, host), selection }]);
  const sweepEveryDuplicate = () =>
    beginSweep(
      hosts
        .filter((host) => (connectedSnapshot(host)?.duplicate_groups.length ?? 0) > 0)
        .map((host) => ({ hostId: host.id, hostName: hostName(t, host), selection: { kind: 'keep_newest', cwd: null } })),
    );

  const selectedHost = hosts.find((host) => host.id === selectedHostId) ?? hosts[0];

  return (
    <div className="lx-popover">
      {sweepDialog}
      <Summary hosts={hosts} onSweep={sweepEveryDuplicate} />
      {variant === 'b' && <HostTabs hosts={hosts} selectedId={selectedHost?.id ?? null} onSelect={setSelectedHostId} />}
      <div className="lx-scroll">
        {variant === 'a' && hosts.map((host) => <HostBlock key={host.id} host={host} isShowingAll={isShowingAll} onSweep={sweepHost} hasHead />)}
        {variant === 'b' && selectedHost && (
          <HostBlock key={selectedHost.id} host={selectedHost} isShowingAll={isShowingAll} onSweep={sweepHost} hasHead={false} />
        )}
      </div>
      <footer className="lx-footer">
        <Button variant="ghost" size="sm" icon={<Icon icon={ExpandIcon} />} label={t('viewLarger')} onClick={() => void openTableWindow().catch(logFailure('Opening the table window'))} />
        <span className="lx-spacer" />
        <IconButton
          variant="ghost"
          size="sm"
          icon={<Icon icon={GearIcon} />}
          label={t('settings')}
          tooltip={t('settings')}
          onClick={() => void openSettingsWindow().catch(logFailure('Opening the settings window'))}
        />
        <MoreMenu
          size="sm"
          placement="above"
          alignment="end"
          items={[
            {
              id: 'show-all',
              label: t('showAll'),
              endContent: isShowingAll ? <Icon icon="check" size="sm" /> : undefined,
              onClick: () => setIsShowingAll((current) => !current),
            },
            { type: 'divider' },
            { id: 'quit', label: t('quit'), onClick: () => void quitApp() },
          ]}
        />
      </footer>
    </div>
  );
};

const Summary = ({ hosts, onSweep }: { hosts: HostEntry[]; onSweep: () => void }) => {
  const locale = useLocale();
  const snapshots = hosts.flatMap((host) => connectedSnapshot(host) ?? []);
  const sum = (key: (typeof SEGMENTS)[number]['key']) => snapshots.reduce((total, each) => total + each.summary[key], 0);
  const bytes = { preset_bytes: sum('preset_bytes'), leftover_bytes: sum('leftover_bytes'), duplicate_bytes: sum('duplicate_bytes') };
  const total = bytes.preset_bytes + bytes.leftover_bytes + bytes.duplicate_bytes;
  const serverCount = snapshots.reduce((count, each) => count + each.summary.server_count, 0);
  const redundantCount = snapshots.reduce((count, each) => count + each.duplicate_groups.reduce((inner, group) => inner + group.pids.length - 1, 0), 0);

  return (
    <header className="lx-summary">
      <div className="lx-summary-top">
        <span className="lx-total">{formatBytes(locale, total)}</span>
        <span className="lx-dim lx-num">
          서버 {serverCount} · Host {snapshots.length}
        </span>
        <span className="lx-spacer" />
        {redundantCount > 0 && (
          <Button variant="primary" size="sm" label={`중복 ${redundantCount}개 정리 · ${formatBytes(locale, bytes.duplicate_bytes)}`} onClick={onSweep} />
        )}
      </div>
      <div className="lx-bar">
        {SEGMENTS.map(({ key, color }) => (
          <span key={key} style={{ inlineSize: `${total ? (bytes[key] / total) * 100 : 0}%`, background: color }} />
        ))}
      </div>
      <div className="lx-legend">
        {SEGMENTS.map(({ key, color, label }) => (
          <span key={key}>
            <i style={{ background: color }} />
            {label} {formatBytes(locale, bytes[key])}
          </span>
        ))}
      </div>
    </header>
  );
};

const HostTabs = ({ hosts, selectedId, onSelect }: { hosts: HostEntry[]; selectedId: string | null; onSelect: (hostId: string) => void }) => {
  const t = useTranslate();
  return (
    <div className="lx-hosttabs" role="tablist" aria-label="Host">
      {hosts.map((host) => {
        const snapshot = connectedSnapshot(host);
        return (
          <button key={host.id} type="button" role="tab" className="lx-hosttab" aria-selected={host.id === selectedId} onClick={() => onSelect(host.id)}>
            {hostName(t, host)}
            {snapshot ? <small>{snapshot.summary.server_count}</small> : <Icon icon="warning" size="xsm" color="secondary" />}
          </button>
        );
      })}
    </div>
  );
};

type Tone = 'on' | 'starting' | 'failed' | 'off' | 'leftover' | 'duplicate' | 'hidden';

/** The mark that makes a line read as a server, in the summary bar's colours. */
const Dot = ({ tone }: { tone: Tone }) => <i className="lx-dot" data-tone={tone} />;

const QuietButton = ({ label, onClick }: { label: string; onClick: () => void }) => (
  <button type="button" className="lx-btn" onClick={onClick}>
    {label}
  </button>
);

const HostBlock = ({ host, isShowingAll, onSweep, hasHead }: { host: HostEntry; isShowingAll: boolean; onSweep: SweepHost; hasHead: boolean }) => {
  const t = useTranslate();
  const locale = useLocale();
  const name = hostName(t, host);
  const snapshot = connectedSnapshot(host);
  const retry = () => void refreshHost(host.id).catch(logFailure('Refreshing the Host'));
  const openSettings = () => void openSettingsWindow().catch(logFailure('Opening the settings window'));

  if (host.view.status === 'unreachable') {
    return (
      <section className="lx-host">
        <div className="lx-host-head" title={host.view.detail}>
          {hasHead && <span className="lx-host-name">{name}</span>}
          <span className="lx-host-meta lx-truncate">{lastSeenText(t, locale, host)}</span>
          <span className="lx-spacer" />
          <IconButton variant="ghost" size="sm" icon={<Icon icon={RestartIcon} />} label={t('retry')} tooltip={t('retry')} onClick={retry} />
        </div>
        {!hasHead && <div className="lx-empty">{host.view.detail}</div>}
      </section>
    );
  }
  const lingerWarning = host.linger_command && (
    <IconButton
      variant="ghost"
      size="sm"
      icon={<Icon icon="warning" color="warning" />}
      label={t('lingerWarning', { name })}
      tooltip={t('lingerWarning', { name })}
      onClick={openSettings}
    />
  );
  return (
    <section className="lx-host">
      {hasHead && (
        <div className="lx-host-head">
          <span className="lx-host-name">{name}</span>
          {lingerWarning}
          <span className="lx-spacer" />
          {snapshot && (
            <span className="lx-host-meta">
              서버 {snapshot.summary.server_count} · {formatBytes(locale, hostBytes(snapshot))}
            </span>
          )}
        </div>
      )}
      {!hasHead && host.linger_command && (
        <div className="lx-note">
          <Icon icon="warning" size="xsm" color="warning" />
          <span className="lx-truncate">{t('lingerWarning', { name })}</span>
          <span className="lx-spacer" />
          <QuietButton label="해결 방법" onClick={openSettings} />
        </div>
      )}
      {!snapshot && <div className="lx-empty">{t('agentConnecting')}</div>}
      {snapshot && <HostRows host={host} snapshot={snapshot} isShowingAll={isShowingAll} onSweep={(selection) => onSweep(host, selection)} />}
    </section>
  );
};

const GroupLabel = ({ title, count }: { title: string; count: number }) => (
  <div className="lx-group-label">
    {title}
    <small>{count}</small>
  </div>
);

const byMemoryDescending =(left: Server, right: Server) => right.memory_bytes - left.memory_bytes;

const HostRows = ({
  host,
  snapshot,
  isShowingAll,
  onSweep,
}: {
  host: HostEntry;
  snapshot: Snapshot;
  isShowingAll: boolean;
  onSweep: (selection: SweepSelection) => void;
}) => {
  const t = useTranslate();
  const groupedPids = new Set(snapshot.duplicate_groups.flatMap((group) => group.pids));
  const loneLeftovers = snapshot.servers.filter((server) => server.role === 'leftover' && !groupedPids.has(server.pid)).sort(byMemoryDescending);
  const hidden = snapshot.servers.filter((server) => server.role === 'hidden').sort(byMemoryDescending);
  const hasLeftovers = snapshot.duplicate_groups.length > 0 || loneLeftovers.length > 0;
  const leftoverCount = groupedPids.size + loneLeftovers.length;

  return (
    <>
      {snapshot.presets.length > 0 && <GroupLabel title={t('presets')} count={snapshot.presets.length} />}
      {snapshot.presets.map((preset) => (
        <PresetLine key={preset.definition.name} host={host} preset={preset} home={snapshot.home} />
      ))}
      {hasLeftovers && <GroupLabel title={t('leftoverServers')} count={leftoverCount} />}
      {snapshot.duplicate_groups.map((group) => (
        <DuplicateLine key={group.cwd} host={host} group={group} snapshot={snapshot} onSweep={onSweep} />
      ))}
      {loneLeftovers.map((server) => (
        <ServerLine key={server.pid} host={host} server={server} snapshot={snapshot} />
      ))}
      {isShowingAll && hidden.length > 0 && <GroupLabel title={t('hiddenListeners')} count={hidden.length} />}
      {isShowingAll && hidden.map((server) => <ServerLine key={server.pid} host={host} server={server} snapshot={snapshot} />)}
      {!hasLeftovers && snapshot.presets.length === 0 && <div className="lx-empty">{t('noServers')}</div>}
    </>
  );
};

const Ports = ({ host, ports, openPorts, moreCount = 0 }: { host: HostEntry; ports: number[]; openPorts?: number[]; moreCount?: number }) => (
  <span className="lx-ports">
    {ports.map((port) => (
      <button
        key={port}
        type="button"
        className="lx-port"
        data-closed={openPorts ? !openPorts.includes(port) : false}
        onClick={() => void openPort(host.id, port).catch(logFailure('Opening the port'))}
      >
        :{port}
      </button>
    ))}
    {moreCount > 0 && <span className="lx-more">+{moreCount}</span>}
  </span>
);

/** One row for the whole Duplicate group; its Leftovers show only when it is opened. */
const DuplicateLine = ({
  host,
  group,
  snapshot,
  onSweep,
}: {
  host: HostEntry;
  group: DuplicateGroup;
  snapshot: Snapshot;
  onSweep: (selection: SweepSelection) => void;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const [isOpen, setIsOpen] = useState(false);
  const servers = group.pids.flatMap((pid) => snapshot.servers.find((server) => server.pid === pid) ?? []);
  const newestStart = Math.max(...servers.map((server) => server.started_at));
  const newest = servers.find((server) => server.started_at === newestStart);
  const totalBytes = servers.reduce((total, server) => total + server.memory_bytes, 0);
  return (
    <>
      <div className="lx-row">
        <button type="button" className="lx-row-main" aria-expanded={isOpen} onClick={() => setIsOpen((current) => !current)}>
          <Dot tone="duplicate" />
          <span className="lx-row-name lx-truncate">{folderName(group.cwd)}</span>
          <span className="lx-row-tag">중복 {group.pids.length}</span>
          <Icon icon={isOpen ? 'chevronDown' : 'chevronRight'} size="xsm" color="secondary" />
        </button>
        <span className="lx-row-actions" />
        <Ports host={host} ports={newest ? newest.ports : []} moreCount={servers.length - 1} />
        <span className="lx-mem">{formatBytes(locale, totalBytes)}</span>
        <span className="lx-row-tail" />
      </div>
      {isOpen && (
        <div className="lx-dup-children">
          {servers.map((server) => (
            <ServerLine key={server.pid} host={host} server={server} snapshot={snapshot} isInGroup isNewest={server.started_at === newestStart} />
          ))}
          <div className="lx-dup-foot">
            <span className="lx-num">
              예전 것 {servers.length - 1}개가 {formatBytes(locale, group.redundant_memory_bytes)} 사용
            </span>
            <span className="lx-spacer" />
            <QuietButton label={t('sweepKeepNewest')} onClick={() => onSweep({ kind: 'keep_newest', cwd: group.cwd })} />
          </div>
        </div>
      )}
    </>
  );
};

const Line = ({
  title,
  isQuiet = false,
  hoverActions,
  ports,
  memory,
  tail,
  detail,
}: {
  title: ReactNode;
  isQuiet?: boolean;
  hoverActions?: ReactNode;
  ports: ReactNode;
  memory: string;
  tail: ReactNode;
  detail: ReactNode;
}) => {
  const [isOpen, setIsOpen] = useState(false);
  return (
    <div className="lx-item" data-open={isOpen}>
      <div className="lx-row" data-open={isOpen} data-quiet={isQuiet}>
        <button type="button" className="lx-row-main" aria-expanded={isOpen} onClick={() => setIsOpen((current) => !current)}>
          {title}
        </button>
        <span className="lx-row-actions">{hoverActions}</span>
        {ports}
        <span className="lx-mem">{memory}</span>
        <span className="lx-row-tail">{tail}</span>
      </div>
      {isOpen && <div className="lx-detail">{detail}</div>}
    </div>
  );
};

const ServerLine = ({
  host,
  server,
  snapshot,
  isInGroup = false,
  isNewest = false,
}: {
  host: HostEntry;
  server: Server;
  snapshot: Snapshot;
  isInGroup?: boolean;
  isNewest?: boolean;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const uptime = formatUptime(t, Math.max(0, snapshot.sampled_at_ms / MILLISECONDS_PER_SECOND - server.started_at));
  const isStoppable = server.role === 'leftover' && server.is_stoppable;
  const copy = () =>
    void navigator.clipboard
      .writeText(t('copiedDetails', { pid: server.pid, ports: server.ports.map((port) => `:${port}`).join(' '), command: server.command_line }))
      .catch(logFailure('Copying'));
  const stop = () => stopServer(host.id, server.pid, server.started_at).then(() => undefined, logFailure('Stopping'));

  return (
    <Line
      title={
        isInGroup ? (
          <>
            <span className="lx-row-name lx-truncate">{uptime}</span>
            {isNewest && <span className="lx-row-tag">남길 것</span>}
          </>
        ) : (
          <>
            <Dot tone={server.role === 'hidden' ? 'hidden' : 'leftover'} />
            <span className="lx-row-name lx-truncate">{serverTitle(server)}</span>
          </>
        )
      }
      ports={<Ports host={host} ports={server.ports} />}
      memory={formatBytes(locale, server.memory_bytes)}
      tail={
        <span className="lx-tail-actions">
          <IconButton variant="ghost" size="sm" icon={<Icon icon="copy" />} label={t('copy')} tooltip={t('copy')} onClick={copy} />
          {isStoppable && <IconButton variant="ghost" size="sm" icon={<Icon icon="stop" />} label={t('stop')} tooltip={t('stop')} clickAction={stop} />}
        </span>
      }
      detail={
        <>
          <div className="lx-detail-command">{server.command_line}</div>
          <div className="lx-detail-meta">
            {server.cwd ? `${shortenPath(server.cwd, snapshot.home)} · ` : ''}PID {server.pid} · CPU {server.cpu_percent.toFixed(1)}% · {uptime}
          </div>
          <div className="lx-detail-actions">
            <QuietButton label={t('copy')} onClick={copy} />
            {isStoppable && <QuietButton label={t('stop')} onClick={() => void stop()} />}
          </div>
        </>
      }
    />
  );
};

const PresetLine = ({ host, preset, home }: { host: HostEntry; preset: PresetView; home: string }) => {
  const t = useTranslate();
  const locale = useLocale();
  const { name, command, cwd, ports: expectedPorts } = preset.definition;
  const isLive = preset.pid !== null;
  const { state } = preset;
  const tone: Tone = state.state === 'running' ? 'on' : state.state === 'starting' ? 'starting' : state.state === 'exited' ? 'failed' : 'off';
  // The switch already says on or off, so only the in-between and failed states are spelled out.
  const stateNote =
    state.state === 'starting'
      ? t('presetStateStarting')
      : state.state === 'exited'
        ? state.code === null
          ? t('presetStateExitedUnknown')
          : t('presetStateExited', { code: state.code })
        : null;
  const ports = preset.ports.length > 0 ? [...new Set([...preset.ports, ...expectedPorts])] : expectedPorts;
  const showLog = () => void openLogWindow(host.id, name).catch(logFailure('Opening the log window'));
  const restart = () => restartPreset(host.id, name, false).then(() => undefined, logFailure('Restarting the Preset'));
  const toggle = (isOn: boolean) =>
    (isOn ? startPreset(host.id, name, false) : stopPreset(host.id, name)).then(() => undefined, logFailure('Switching the Preset'));

  return (
    <Line
      isQuiet={!isLive}
      title={
        <>
          <Dot tone={tone} />
          <span className="lx-row-name lx-truncate">{name}</span>
          {stateNote && (
            <span className="lx-row-tag" data-tone={tone}>
              {stateNote}
            </span>
          )}
        </>
      }
      hoverActions={
        <>
          <IconButton variant="ghost" size="sm" icon={<Icon icon={LogIcon} />} label={t('presetLogs')} tooltip={t('presetLogs')} onClick={showLog} />
          {isLive && preset.is_defined && (
            <IconButton variant="ghost" size="sm" icon={<Icon icon={RestartIcon} />} label={t('presetRestart')} tooltip={t('presetRestart')} clickAction={restart} />
          )}
        </>
      }
      ports={<Ports host={host} ports={ports} openPorts={preset.ports} />}
      memory={isLive ? formatBytes(locale, preset.memory_bytes) : ''}
      tail={<Switch size="sm" label={t('presetSwitch', { name })} isLabelHidden value={isLive} isDisabled={!isLive && !preset.is_defined} changeAction={toggle} />}
      detail={
        <>
          <div className="lx-detail-command">{command}</div>
          <div className="lx-detail-meta">
            {shortenPath(cwd, home)}
            {preset.pid !== null && ` · PID ${preset.pid}`}
          </div>
          <div className="lx-detail-actions">
            <QuietButton label={t('presetLogs')} onClick={showLog} />
            {isLive && preset.is_defined && <QuietButton label={t('presetRestart')} onClick={() => void restart()} />}
          </div>
        </>
      }
    />
  );
};
