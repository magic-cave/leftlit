import { Icon } from '@astryxdesign/core/Icon';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import type { ReactNode } from 'react';
import { openSettingsWindow, refreshHost } from './agent';
import { DuplicateLine } from './DuplicateLine';
import type { HostEntry } from './host/HostEntry';
import { HostScope, hostName, lastSeenText } from './hostScope';
import { useLocale, useTranslate } from './i18n';
import { SmallButton } from './PopoverLine';
import { PresetLine } from './PresetLine';
import type { DuplicateGroup } from './protocol/DuplicateGroup';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';
import type { SweepSelection } from './protocol/SweepSelection';
import { ServerLine } from './ServerLine';

type PanelProps = {
  host: HostEntry;
  isShowingAll: boolean;
  onSweep: (selection: SweepSelection) => void;
  /** Set when Host tabs label this panel. */
  tabId?: string;
  id?: string;
};

/** One Host's servers: notes first, then Presets, Leftovers, and the other listeners when asked for. */
export const HostPanel = ({ host, isShowingAll, onSweep, tabId, id }: PanelProps) => (
  <section className="ll-host" id={id} role={tabId ? 'tabpanel' : undefined} aria-labelledby={tabId}>
    <HostScope host={host}>
      <HostContent host={host} isShowingAll={isShowingAll} onSweep={onSweep} />
    </HostScope>
  </section>
);

const HostContent = ({ host, isShowingAll, onSweep }: PanelProps) => {
  const t = useTranslate();
  const locale = useLocale();
  const { view } = host;
  switch (view.status) {
    case 'connecting':
      return <Progress label={t('agentConnecting')} />;
    case 'installing':
      return <Progress label={t('hostInstalling')} />;
    case 'unreachable':
      return (
        <div className="ll-host-state">
          <span>{lastSeenText(t, locale, host)}</span>
          <span className="ll-host-state-detail" title={view.detail}>
            {view.detail}
          </span>
          <span>
            <SmallButton
              label={t('retry')}
              onClick={() => void refreshHost(host.id).catch((error: unknown) => console.error('Refreshing the Host failed:', error))}
            />
          </span>
        </div>
      );
    case 'connected':
      return (
        <>
          <HostNotes host={host} snapshot={view.snapshot} />
          <HostServers snapshot={view.snapshot} isShowingAll={isShowingAll} onSweep={onSweep} />
        </>
      );
  }
};

const Progress = ({ label }: { label: string }) => (
  <div className="ll-empty">
    <Spinner size="sm" />
    <span>{label}</span>
  </div>
);

const HostNotes = ({ host, snapshot }: { host: HostEntry; snapshot: Snapshot }) => {
  const t = useTranslate();
  const openSettings = () => void openSettingsWindow().catch((error: unknown) => console.error('Opening the settings window failed:', error));
  return (
    <>
      {host.linger_command && (
        <Note text={t('lingerWarning', { name: hostName(t, host) })}>
          <SmallButton label={t('lingerHowToFix')} onClick={openSettings} />
        </Note>
      )}
      {snapshot.preset_config_error && <Note text={t('presetConfigError', { detail: snapshot.preset_config_error })} />}
      {snapshot.sampling_error && <Note text={t('samplingFailed', { detail: snapshot.sampling_error })} />}
    </>
  );
};

const Note = ({ text, children }: { text: string; children?: ReactNode }) => (
  <div className="ll-note">
    <Icon icon="warning" color="warning" size="xsm" />
    <Text type="inherit" color="inherit" maxLines={1} hasTruncateTooltip>
      {text}
    </Text>
    {children}
  </div>
);

const GroupLabel = ({ title, count }: { title: string; count: number }) => (
  <h3 className="ll-group-label">
    {title}
    <span className="ll-tag">{count}</span>
  </h3>
);

const byMemoryDescending = (left: Server, right: Server) => right.memory_bytes - left.memory_bytes;

const HostServers = ({
  snapshot,
  isShowingAll,
  onSweep,
}: {
  snapshot: Snapshot;
  isShowingAll: boolean;
  onSweep: (selection: SweepSelection) => void;
}) => {
  const t = useTranslate();
  const groupedPids = new Set(snapshot.duplicate_groups.flatMap((group) => group.pids));
  const loneLeftovers = snapshot.servers.filter((server) => server.role === 'leftover' && !groupedPids.has(server.pid)).sort(byMemoryDescending);
  const hidden = snapshot.servers.filter((server) => server.role === 'hidden').sort(byMemoryDescending);
  const newestStart = (group: DuplicateGroup) => Math.max(...group.pids.map((pid) => snapshot.servers.find((server) => server.pid === pid)?.started_at ?? 0));
  const groups = [...snapshot.duplicate_groups].sort((left, right) => newestStart(right) - newestStart(left));
  const leftoverCount = groupedPids.size + loneLeftovers.length;
  const isShowingHidden = isShowingAll && hidden.length > 0;

  if (snapshot.presets.length === 0 && leftoverCount === 0 && !isShowingHidden) {
    return <div className="ll-empty">{t('noServers')}</div>;
  }
  return (
    <>
      {snapshot.presets.length > 0 && <GroupLabel title={t('presets')} count={snapshot.presets.length} />}
      {snapshot.presets.map((preset) => (
        <PresetLine key={preset.definition.name} preset={preset} home={snapshot.home} />
      ))}
      {leftoverCount > 0 && <GroupLabel title={t('leftoverServers')} count={leftoverCount} />}
      {/* Keyed by the oldest member: a folder can hold several groups, and a new copy keeps the row open. */}
      {groups.map((group) => (
        <DuplicateLine key={group.pids.at(-1)} group={group} snapshot={snapshot} onSweep={onSweep} />
      ))}
      {loneLeftovers.map((server) => (
        <ServerLine key={server.pid} server={server} snapshot={snapshot} />
      ))}
      {isShowingHidden && <GroupLabel title={t('hiddenListeners')} count={hidden.length} />}
      {isShowingHidden && hidden.map((server) => <ServerLine key={server.pid} server={server} snapshot={snapshot} />)}
    </>
  );
};
