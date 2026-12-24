import { Icon } from '@astryxdesign/core/Icon';
import { useState } from 'react';
import { folderName, formatBytes, serverLabel } from './format';
import { useLocale, useTranslate } from './i18n';
import { INLINE_PORT_LIMIT, Line, Ports, SmallButton } from './PopoverLine';
import type { DuplicateGroup } from './protocol/DuplicateGroup';
import type { Snapshot } from './protocol/Snapshot';
import type { SweepSelection } from './protocol/SweepSelection';
import { ServerLine } from './ServerLine';
import { ServerName } from './ServerName';
import { StatusDot } from './StatusDot';
import { TunnelLines } from './TunnelLine';

/** One line for the whole Duplicate group; its Leftovers show only once it is opened. */
export const DuplicateLine = ({
  group,
  snapshot,
  onSweep,
}: {
  group: DuplicateGroup;
  snapshot: Snapshot;
  onSweep: (selection: SweepSelection) => void;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const [isOpen, setIsOpen] = useState(false);
  const members = group.pids
    .flatMap((pid) => snapshot.servers.find((server) => server.pid === pid) ?? [])
    .sort((left, right) => right.started_at - left.started_at);
  const newest = members[0];
  const totalBytes = members.reduce((total, server) => total + server.memory_bytes, 0);
  const olderCount = members.length - 1;

  return (
    <Line
      isGroup
      isOpen={isOpen}
      onToggle={() => setIsOpen((current) => !current)}
      title={
        <>
          <StatusDot tone="duplicate" />
          {newest ? (
            <ServerName server={newest} className="ll-row-name" tooltip={serverLabel(newest)} />
          ) : (
            <span className="ll-row-name ll-truncate">{folderName(group.cwd)}</span>
          )}
          <span className="ll-tag">{t('duplicateCount', { count: group.pids.length })}</span>
          <Icon icon={isOpen ? 'chevronDown' : 'chevronRight'} size="xsm" color="secondary" />
        </>
      }
      ports={
        <Ports ports={newest?.ports.slice(0, INLINE_PORT_LIMIT) ?? []} loopbackPorts={newest?.loopback_only_ports ?? []} moreCount={olderCount} />
      }
      // Once opened, each member shows its own.
      notice={!isOpen && <TunnelLines ports={members.flatMap((server) => server.ports)} />}
      memory={formatBytes(locale, totalBytes)}
      opened={
        <>
          {members.map((server) => (
            <ServerLine key={server.pid} server={server} snapshot={snapshot} groupMember={server === newest ? 'newest' : 'older'} />
          ))}
          <div className="ll-group-foot">
            <span className="ll-num">
              {t('duplicateGroupWaste', { count: olderCount, memory: formatBytes(locale, group.redundant_memory_bytes) })}
            </span>
            <span className="ll-spacer" />
            <SmallButton label={t('sweepKeepNewest')} onClick={() => onSweep({ kind: 'keep_newest', pids: group.pids })} />
          </div>
        </>
      }
    />
  );
};
