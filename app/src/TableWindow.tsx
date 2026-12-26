import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import {
  Table,
  pixel,
  proportional,
  useTableSelection,
  useTableSelectionState,
  useTableSortable,
  type TableColumn,
} from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { ArrowLeft } from 'lucide-react';
import { useState } from 'react';
import { backToPopover } from './agent';
import { connectionCellText, connectionRank, connectionText } from './connections.ts';
import { formatBytes, formatUptime, serverLabel, shortenPath, uptimeSeconds } from './format';
import type { HostEntry } from './host/HostEntry';
import { hostName, lastSeenText } from './hostScope';
import { useLocale, useTranslate, type Translate } from './i18n';
import type { MessageKey } from './i18n/en';
import type { Server } from './protocol/Server';
import { ServerName } from './ServerName';
import { matchesSearch } from './serverSearch';
import { presetStateNote, presetTone, StatusDot, type DotTone } from './StatusDot';
import { useSweep, type HostSweep } from './SweepDialog';
import { TitleBar } from './TitleBar';
import { useHosts } from './useHosts';
import './TableWindow.css';

const kinds = ['all', 'leftover', 'duplicate', 'preset', 'hidden'] as const;
type Kind = (typeof kinds)[number];
type RowKind = Exclude<Kind, 'all'>;

const kindLabels: Record<Kind, MessageKey> = {
  all: 'kindAll',
  leftover: 'kindLeftover',
  duplicate: 'kindDuplicate',
  preset: 'kindPreset',
  hidden: 'kindHidden',
};
const kindTones: Record<RowKind, DotTone> = { leftover: 'leftover', duplicate: 'duplicate', preset: 'on', hidden: 'hidden' };

type RowFilter = { kind: Kind; query: string };

type SortKey = 'memory' | 'port' | 'cpu' | 'uptime' | 'connections';
type SortState = Array<{ sortKey: SortKey; direction: 'ascending' | 'descending' }>;

interface Row extends Record<string, unknown> {
  id: string;
  hostId: string;
  hostName: string;
  home: string;
  server: Server;
  kind: RowKind;
  title: string;
  memory: number;
  port: number;
  cpu: number;
  uptime: number;
  connections: number;
  sampledAtMs: number;
}

type ConnectedHost = { host: HostEntry; name: string; snapshot: Extract<HostEntry['view'], { status: 'connected' }>['snapshot'] };

const connectedHosts = (t: Translate, hosts: HostEntry[]): ConnectedHost[] =>
  hosts.flatMap((host) => (host.view.status === 'connected' ? [{ host, name: hostName(t, host), snapshot: host.view.snapshot }] : []));

const toRows = ({ host, name, snapshot }: ConnectedHost): Row[] => {
  const duplicatePids = new Set(snapshot.duplicate_groups.flatMap((group) => group.pids));
  const kindOf = (server: Server): RowKind => {
    if (server.role === 'preset') return 'preset';
    if (server.role === 'hidden') return 'hidden';
    return duplicatePids.has(server.pid) ? 'duplicate' : 'leftover';
  };
  return snapshot.servers.map((server) => ({
    id: `${host.id}:${server.pid}`,
    hostId: host.id,
    hostName: name,
    home: snapshot.home,
    server,
    kind: kindOf(server),
    title: server.preset ?? serverLabel(server),
    memory: server.memory_bytes,
    port: server.ports[0] ?? 0,
    cpu: server.cpu_percent,
    uptime: uptimeSeconds(server, snapshot.sampled_at_ms),
    connections: connectionRank(server, snapshot.sampled_at_ms),
    sampledAtMs: snapshot.sampled_at_ms,
  }));
};

/** The checked rows as one Sweep per Host. */
const toHostSweeps = (rows: Row[]): HostSweep[] => {
  const byHost = new Map<string, HostSweep>();
  for (const row of rows) {
    const target = { pid: row.server.pid, started_at: row.server.started_at };
    const existing = byHost.get(row.hostId);
    if (existing?.selection.kind === 'checked') existing.selection.targets.push(target);
    else byHost.set(row.hostId, { hostId: row.hostId, hostName: row.hostName, selection: { kind: 'checked', targets: [target] } });
  }
  return [...byHost.values()];
};

const describeFolder = ({ server, home }: Row) => [server.cwd && shortenPath(server.cwd, home), server.project?.branch].filter(Boolean).join(' · ') || undefined;

const sortRows = (rows: Row[], sort: SortState) => {
  const [first] = sort;
  if (!first) return rows;
  const sign = first.direction === 'ascending' ? 1 : -1;
  return [...rows].sort((left, right) => sign * (left[first.sortKey] - right[first.sortKey]));
};

export const TableWindow = () => {
  const t = useTranslate();
  const locale = useLocale();
  const hosts = useHosts();
  // `null` shows every Host; a Host that was removed meanwhile counts as `null` too.
  const [chosenHostId, setChosenHostId] = useState<string | null>(null);
  const [filter, setFilter] = useState<RowFilter>({ kind: 'all', query: '' });
  const selectedHostId = hosts.some((host) => host.id === chosenHostId) ? chosenHostId : null;
  const connected = connectedHosts(t, hosts);
  const shownHosts = connected.filter(({ host }) => selectedHostId === null || host.id === selectedHostId);
  const allRows = shownHosts.flatMap(toRows);
  const visibleRows = allRows.filter((row) => (filter.kind === 'all' || row.kind === filter.kind) && matchesSearch(row, filter.query));
  const visibleBytes = visibleRows.reduce((total, row) => total + row.memory, 0);

  return (
    <div className="ll-window">
      <TitleBar
        leading={
          <IconButton
            variant="ghost"
            size="sm"
            icon={<Icon icon={ArrowLeft} />}
            label={t('backToPopover')}
            tooltip={t('backToPopover')}
            onClick={() => void backToPopover().catch((error: unknown) => console.error('Returning to the popover failed:', error))}
          />
        }
        title={t('tableTitle')}
        meta={t('tableShownCount', { count: visibleRows.length, memory: formatBytes(locale, visibleBytes) })}
      />
      <div className="ll-table-body">
        <HostRail hosts={hosts} connected={shownHosts} selectedHostId={selectedHostId} onSelectHost={setChosenHostId} />
        {connected.length === 0 ? (
          <NoHostMessage hosts={hosts} />
        ) : (
          <ServerTable
            allRows={allRows}
            visibleRows={visibleRows}
            filter={filter}
            onFilterChange={setFilter}
            isShowingHostColumn={hosts.length > 1 && selectedHostId === null}
          />
        )}
      </div>
    </div>
  );
};

const NoHostMessage = ({ hosts }: { hosts: HostEntry[] }) => {
  const t = useTranslate();
  const [first] = hosts;
  if (!first) return null;
  return (
    <p className="ll-table-message">
      {first.view.status === 'unreachable' ? t('agentUnreachableDetail', { detail: first.view.detail }) : t('agentConnecting')}
    </p>
  );
};

const HostRail = ({
  hosts,
  connected,
  selectedHostId,
  onSelectHost,
}: {
  hosts: HostEntry[];
  connected: ConnectedHost[];
  selectedHostId: string | null;
  onSelectHost: (hostId: string | null) => void;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const serverCount = (host: HostEntry) => (host.view.status === 'connected' ? host.view.snapshot.summary.server_count : null);
  const statusText = (host: HostEntry) => {
    if (host.view.status === 'installing') return t('hostInstalling');
    if (host.view.status === 'connecting') return t('agentConnecting');
    return lastSeenText(t, locale, host);
  };
  const totalServers = hosts.reduce((total, host) => total + (serverCount(host) ?? 0), 0);
  const hasManyHosts = hosts.length > 1;

  return (
    <nav className="ll-rail" aria-label={t('hosts')}>
      <h2 className="ll-rail-label">{t('hosts')}</h2>
      {hasManyHosts && (
        <button type="button" className="ll-rail-item" aria-current={selectedHostId === null} onClick={() => onSelectHost(null)}>
          <span className="ll-truncate">{t('hostAllHosts')}</span>
          <span className="ll-spacer" />
          <span className="ll-tag">{totalServers}</span>
        </button>
      )}
      {hosts.map((host) => {
        const name = hostName(t, host);
        const count = serverCount(host);
        return (
          <button
            key={host.id}
            type="button"
            className="ll-rail-item"
            aria-current={selectedHostId === host.id || !hasManyHosts}
            aria-label={count === null ? t('hostNotConnected', { name }) : t('hostServerCount', { name, count })}
            title={count === null ? statusText(host) : undefined}
            onClick={() => onSelectHost(host.id)}
          >
            <span className="ll-truncate">{name}</span>
            <span className="ll-spacer" />
            {count === null ? <Icon icon="warning" size="xsm" color="secondary" /> : <span className="ll-tag">{count}</span>}
          </button>
        );
      })}
      {connected.map(({ host, name, snapshot }) =>
        snapshot.presets.length > 0 ? (
          <section key={host.id}>
            <h2 className="ll-rail-label">{connected.length > 1 ? t('presetsOnHost', { host: name }) : t('presets')}</h2>
            {snapshot.presets.map((preset) => {
              const note = presetStateNote(t, preset, snapshot);
              const tone = presetTone(preset, snapshot);
              return (
                <div key={preset.definition.name} className="ll-rail-preset" title={shortenPath(preset.definition.cwd, snapshot.home)}>
                  <StatusDot tone={tone} />
                  <span className="ll-truncate">{preset.definition.name}</span>
                  {note && (
                    <span className="ll-tag" data-tone={tone} title={note}>
                      {note}
                    </span>
                  )}
                </div>
              );
            })}
          </section>
        ) : null,
      )}
    </nav>
  );
};

const ServerTable = ({
  allRows,
  visibleRows,
  filter,
  onFilterChange,
  isShowingHostColumn,
}: {
  allRows: Row[];
  visibleRows: Row[];
  filter: RowFilter;
  onFilterChange: (filter: RowFilter) => void;
  isShowingHostColumn: boolean;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const [sort, setSort] = useState<SortState>([{ sortKey: 'memory', direction: 'descending' }]);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());
  const { begin: beginSweep, dialog: sweepDialog } = useSweep({ onSwept: () => setSelectedKeys(new Set()) });

  const rows = sortRows(visibleRows, sort);
  const isSelectable = (row: Row) => row.server.is_stoppable;
  // Rows hidden by the filter or the search stay checked and are swept too.
  const checkedRows = allRows.filter((row) => isSelectable(row) && selectedKeys.has(row.id));

  const { selectionConfig } = useTableSelectionState<Row>({ data: rows, idKey: 'id', selectedKeys, setSelectedKeys, getIsItemSelectable: isSelectable });
  const selection = useTableSelection<Row>({ ...selectionConfig, getRowLabel: (row) => t('sweepTarget', { project: row.title, pid: row.server.pid }) });
  const sorting = useTableSortable<Row, SortKey>({ sort, onSortChange: (next) => setSort(next as SortState) });

  const columns: TableColumn<Row>[] = [
    {
      key: 'title',
      header: t('columnServer'),
      width: pixel(184),
      renderCell: (row) => (
        <span className="ll-cell-name" title={describeFolder(row)}>
          {row.server.preset === null ? (
            <ServerName server={row.server} className="ll-cell-title" />
          ) : (
            <span className="ll-cell-title ll-truncate">{row.server.preset}</span>
          )}
        </span>
      ),
    },
    {
      key: 'kind',
      header: t('kindFilter'),
      width: pixel(92),
      renderCell: (row) => (
        <span className="ll-cell-kind">
          <StatusDot tone={kindTones[row.kind]} />
          {t(kindLabels[row.kind])}
        </span>
      ),
    },
    ...(isShowingHostColumn
      ? [{ key: 'hostName', header: t('columnHost'), width: pixel(64), renderCell: (row: Row) => <span className="ll-cell-quiet">{row.hostName}</span> }]
      : []),
    {
      key: 'port',
      header: t('columnPorts'),
      width: pixel(100),
      sortable: true,
      renderCell: (row) => <span className="ll-mono ll-cell-code">{row.server.ports.map((port) => `:${port}`).join(' ')}</span>,
    },
    { key: 'memory', header: t('columnMemory'), width: pixel(76), align: 'end', sortable: true, renderCell: (row) => <span className="ll-num">{formatBytes(locale, row.memory)}</span> },
    {
      key: 'cpu',
      header: t('columnCpu'),
      width: pixel(60),
      align: 'end',
      sortable: true,
      renderCell: (row) => <span className="ll-num ll-cell-quiet">{`${row.cpu.toFixed(1)}%`}</span>,
    },
    { key: 'uptime', header: t('columnUptime'), width: pixel(104), sortable: true, renderCell: (row) => <span className="ll-cell-quiet">{formatUptime(t, row.uptime)}</span> },
    {
      key: 'connections',
      header: t('columnConnections'),
      width: pixel(104),
      sortable: true,
      renderCell: (row) => (
        <span className={row.server.connection_count > 0 ? 'll-num' : 'll-num ll-cell-quiet'} title={connectionText(t, locale, row.server, row.sampledAtMs)}>
          {connectionCellText(t, locale, row.server, row.sampledAtMs)}
        </span>
      ),
    },
    { key: 'pid', header: t('columnPid'), width: pixel(72), renderCell: (row) => <span className="ll-mono ll-cell-code ll-cell-quiet">{row.server.pid}</span> },
    {
      key: 'command',
      header: t('columnCommand'),
      width: proportional(1),
      renderCell: (row) => (
        <span className="ll-mono ll-cell-code ll-cell-quiet" title={row.server.command_line}>
          {row.server.command_line}
        </span>
      ),
    },
  ];

  return (
    <div className="ll-table-pane">
      {sweepDialog}
      <div className="ll-toolbar">
        <SegmentedControl label={t('kindFilter')} value={filter.kind} onChange={(value) => onFilterChange({ ...filter, kind: kinds.find((each) => each === value) ?? 'all' })} size="sm">
          {kinds.map((each) => (
            <SegmentedControlItem key={each} value={each} label={t(kindLabels[each])} />
          ))}
        </SegmentedControl>
        <TextInput type="search" size="sm" label={t('search')} isLabelHidden placeholder={t('searchPlaceholder')} value={filter.query} onChange={(query) => onFilterChange({ ...filter, query })} width={260} />
        <span className="ll-spacer" />
        {checkedRows.length > 0 && (
          <Button variant="destructive" size="sm" label={t('sweepChecked', { count: checkedRows.length })} onClick={() => beginSweep(toHostSweeps(checkedRows))} />
        )}
      </div>
      <div className="ll-table-scroll">
        <Table<Row>
          data={rows}
          columns={columns}
          idKey="id"
          density="compact"
          hasHover
          textOverflow="truncate"
          plugins={{ selection, sort: sorting }}
          emptyState={<Text color="secondary">{t('noMatchingServers')}</Text>}
        />
      </div>
    </div>
  );
};
