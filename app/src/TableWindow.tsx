import { Button } from '@astryxdesign/core/Button';
import { Heading } from '@astryxdesign/core/Heading';
import { Item } from '@astryxdesign/core/Item';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { List } from '@astryxdesign/core/List';
import { Section } from '@astryxdesign/core/Section';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Stack } from '@astryxdesign/core/Stack';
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
import { Token } from '@astryxdesign/core/Token';
import { useMemo, useState } from 'react';
import { backToPopover } from './agent';
import { formatBytes, formatUptime, serverTitle, shortenPath } from './format';
import type { HostEntry } from './host/HostEntry';
import { hostName, lastSeenText } from './hostScope';
import { useLocale, useTranslate, type Translate } from './i18n';
import type { MessageKey } from './i18n/en';
import type { Server } from './protocol/Server';
import { PresetStateToken } from './PresetStateToken';
import { useSweep, type HostSweep } from './SweepDialog';
import { useHosts } from './useHosts';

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
const kindColors = { leftover: 'blue', duplicate: 'orange', preset: 'green', hidden: 'gray' } as const;

type SortKey = 'memory' | 'port' | 'cpu' | 'uptime';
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
}

const MILLISECONDS_PER_SECOND = 1000;
const SIDEBAR_WIDTH = 240;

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
    title: server.preset ?? serverTitle(server),
    memory: server.memory_bytes,
    port: server.ports[0] ?? 0,
    cpu: server.cpu_percent,
    uptime: Math.max(0, snapshot.sampled_at_ms / MILLISECONDS_PER_SECOND - server.started_at),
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

const matchesSearch = (row: Row, query: string) => {
  if (!query) return true;
  const { server } = row;
  const haystack = [row.title, row.hostName, String(server.pid), server.cwd ?? '', server.command_line, ...server.ports.map(String)].join(' ').toLowerCase();
  return haystack.includes(query.toLowerCase());
};

const sortRows = (rows: Row[], sort: SortState) => {
  const [first] = sort;
  if (!first) return rows;
  const sign = first.direction === 'ascending' ? 1 : -1;
  return [...rows].sort((left, right) => sign * (left[first.sortKey] - right[first.sortKey]));
};

export const TableWindow = () => {
  const t = useTranslate();
  const hosts = useHosts();
  return (
    <Layout
      header={
        <LayoutHeader hasDivider>
          <Stack direction="horizontal" hAlign="between" vAlign="center">
            <Heading level={4}>{t('tableTitle')}</Heading>
            <Button
              variant="secondary"
              size="sm"
              label={t('backToPopover')}
              onClick={() => void backToPopover().catch((error: unknown) => console.error('Returning to the popover failed:', error))}
            />
          </Stack>
        </LayoutHeader>
      }
      content={
        <LayoutContent isScrollable padding={0}>
          <TableBody hosts={hosts} t={t} />
        </LayoutContent>
      }
    />
  );
};

const TableBody = ({ hosts, t }: { hosts: HostEntry[]; t: Translate }) => {
  // `null` shows every Host; a Host that was removed meanwhile counts as `null` too.
  const [chosenHostId, setSelectedHostId] = useState<string | null>(null);
  const selectedHostId = hosts.some((host) => host.id === chosenHostId) ? chosenHostId : null;
  const connected = connectedHosts(t, hosts);
  const [first] = hosts;
  if (connected.length === 0 && first) {
    if (first.view.status === 'unreachable') return <Text color="secondary">{t('agentUnreachableDetail', { detail: first.view.detail })}</Text>;
    return <Text color="secondary">{t('agentConnecting')}</Text>;
  }
  const shown = connected.filter(({ host }) => selectedHostId === null || host.id === selectedHostId);
  return (
    <Stack direction="horizontal" vAlign="stretch">
      <HostColumn hosts={hosts} connected={shown} selectedHostId={selectedHostId} onSelectHost={setSelectedHostId} />
      <ServerTable connected={shown} isShowingHostColumn={hosts.length > 1} />
    </Stack>
  );
};

const HostColumn = ({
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
  const hostStatusText = (host: HostEntry) => {
    if (host.view.status === 'installing') return t('hostInstalling');
    if (host.view.status === 'connecting') return t('agentConnecting');
    return lastSeenText(t, locale, host);
  };
  const totalServers = hosts.reduce((total, host) => total + (serverCount(host) ?? 0), 0);
  return (
    <Section padding={2} dividers={['end']} style={{ inlineSize: SIDEBAR_WIDTH, flexShrink: 0 }}>
      <Stack gap={2}>
        <List header={t('hosts')} density="compact">
          {hosts.length > 1 && (
            <Item
              label={t('hostAllHosts')}
              description={t('summaryCounts', { servers: totalServers, hosts: hosts.length })}
              isSelected={selectedHostId === null}
              onClick={() => onSelectHost(null)}
            />
          )}
          {hosts.map((host) => {
            const count = serverCount(host);
            return (
              <Item
                key={host.id}
                label={hostName(t, host)}
                description={count === null ? hostStatusText(host) : t('summaryCounts', { servers: count, hosts: 1 })}
                isSelected={selectedHostId === host.id || hosts.length === 1}
                onClick={() => onSelectHost(host.id)}
              />
            );
          })}
        </List>
        {connected.map(({ host, name, snapshot }) =>
          snapshot.presets.length > 0 ? (
            <List key={host.id} header={connected.length > 1 ? t('presetsOnHost', { host: name }) : t('presets')} density="compact">
              {snapshot.presets.map((preset) => (
                <Item
                  key={preset.definition.name}
                  label={preset.definition.name}
                  description={
                    preset.ports.length > 0 ? preset.ports.map((port) => `:${port}`).join(' ') : shortenPath(preset.definition.cwd, snapshot.home)
                  }
                  endContent={<PresetStateToken state={preset.state} />}
                />
              ))}
            </List>
          ) : null,
        )}
      </Stack>
    </Section>
  );
};

const ServerTable = ({ connected, isShowingHostColumn }: { connected: ConnectedHost[]; isShowingHostColumn: boolean }) => {
  const t = useTranslate();
  const locale = useLocale();
  const [kind, setKind] = useState<Kind>('all');
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<SortState>([{ sortKey: 'memory', direction: 'descending' }]);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());
  const { begin: beginSweep, dialog: sweepDialog } = useSweep({ onSwept: () => setSelectedKeys(new Set()) });

  const allRows = useMemo(() => connected.flatMap(toRows), [connected]);
  const rows = useMemo(() => {
    const visible = allRows.filter((row) => (kind === 'all' || row.kind === kind) && matchesSearch(row, query));
    return sortRows(visible, sort);
  }, [allRows, kind, query, sort]);
  const isSelectable = (row: Row) => row.server.is_stoppable;
  // Rows hidden by the filter or the search stay checked and are swept too.
  const checkedRows = allRows.filter((row) => isSelectable(row) && selectedKeys.has(row.id));

  const { selectionConfig } = useTableSelectionState<Row>({ data: rows, idKey: 'id', selectedKeys, setSelectedKeys, getIsItemSelectable: isSelectable });
  const selection = useTableSelection<Row>({ ...selectionConfig, getRowLabel: (row) => t('sweepTarget', { project: row.title, pid: row.server.pid }) });
  const sorting = useTableSortable<Row, SortKey>({ sort, onSortChange: (next) => setSort(next as SortState) });

  const hostColumn: TableColumn<Row> = { key: 'hostName', header: t('columnHost'), width: pixel(96), renderCell: (row) => row.hostName };
  const columns: TableColumn<Row>[] = [
    ...(isShowingHostColumn ? [hostColumn] : []),
    {
      key: 'title',
      header: t('columnServer'),
      width: proportional(2),
      renderCell: (row) => (
        <Stack gap={0.5}>
          <Text weight="semibold">{row.title}</Text>
          <Token size="sm" color={kindColors[row.kind]} label={t(kindLabels[row.kind])} />
        </Stack>
      ),
    },
    { key: 'pid', header: t('columnPid'), width: pixel(72), renderCell: (row) => <Text type="code">{row.server.pid}</Text> },
    { key: 'port', header: t('columnPorts'), width: pixel(110), sortable: true, renderCell: (row) => row.server.ports.map((port) => `:${port}`).join(' ') },
    { key: 'memory', header: t('columnMemory'), width: pixel(96), align: 'end', sortable: true, renderCell: (row) => formatBytes(locale, row.memory) },
    { key: 'cpu', header: t('columnCpu'), width: pixel(72), align: 'end', sortable: true, renderCell: (row) => `${row.cpu.toFixed(1)}%` },
    { key: 'uptime', header: t('columnUptime'), width: pixel(110), sortable: true, renderCell: (row) => formatUptime(t, row.uptime) },
    { key: 'cwd', header: t('columnFolder'), width: proportional(2), renderCell: (row) => (row.server.cwd ? shortenPath(row.server.cwd, row.home) : '') },
    { key: 'command', header: t('columnCommand'), width: proportional(3), renderCell: (row) => <Text type="code">{row.server.command_line}</Text> },
  ];

  return (
    <Stack gap={2} style={{ flexGrow: 1, minInlineSize: 0, padding: 'var(--spacing-3)' }}>
      {sweepDialog}
      <Stack direction="horizontal" gap={2} vAlign="center" wrap="wrap">
        <SegmentedControl label={t('kindFilter')} value={kind} onChange={(value) => setKind(value as Kind)} size="sm">
          {kinds.map((each) => (
            <SegmentedControlItem key={each} value={each} label={t(kindLabels[each])} />
          ))}
        </SegmentedControl>
        <TextInput type="search" label={t('search')} isLabelHidden placeholder={t('searchPlaceholder')} value={query} onChange={setQuery} width={240} />
        <Button
          variant="destructive"
          size="sm"
          label={t('sweepChecked', { count: checkedRows.length })}
          isDisabled={checkedRows.length === 0}
          onClick={() => beginSweep(toHostSweeps(checkedRows))}
        />
      </Stack>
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
    </Stack>
  );
};
