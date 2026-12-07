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
import { folderName, formatBytes, formatUptime, shortenPath } from './format';
import type { HostView } from './host/HostView';
import { useLocale, useTranslate, type Translate } from './i18n';
import type { MessageKey } from './i18n/en';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';
import { useSweep } from './SweepDialog';
import { useHostView } from './useHostView';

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

const toRows = (snapshot: Snapshot): Row[] => {
  const duplicatePids = new Set(snapshot.duplicate_groups.flatMap((group) => group.pids));
  const kindOf = (server: Server): RowKind => {
    if (server.role === 'preset') return 'preset';
    if (server.role === 'hidden') return 'hidden';
    return duplicatePids.has(server.pid) ? 'duplicate' : 'leftover';
  };
  return snapshot.servers.map((server) => ({
    id: String(server.pid),
    server,
    kind: kindOf(server),
    title: server.preset ?? (server.cwd ? folderName(server.cwd) : server.name),
    memory: server.memory_bytes,
    port: server.ports[0] ?? 0,
    cpu: server.cpu_percent,
    uptime: Math.max(0, snapshot.sampled_at_ms / MILLISECONDS_PER_SECOND - server.started_at),
  }));
};

const matchesSearch = (row: Row, query: string) => {
  if (!query) return true;
  const { server } = row;
  const haystack = [row.title, String(server.pid), server.cwd ?? '', server.command_line, ...server.ports.map(String)].join(' ').toLowerCase();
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
  const view = useHostView();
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
          <TableBody view={view} t={t} />
        </LayoutContent>
      }
    />
  );
};

const TableBody = ({ view, t }: { view: HostView; t: Translate }) => {
  if (view.status === 'connecting') return <Text color="secondary">{t('agentConnecting')}</Text>;
  if (view.status === 'unreachable') return <Text color="secondary">{t('agentUnreachableDetail', { detail: view.detail })}</Text>;
  return (
    <Stack direction="horizontal" vAlign="stretch">
      <HostColumn snapshot={view.snapshot} />
      <ServerTable snapshot={view.snapshot} />
    </Stack>
  );
};

const HostColumn = ({ snapshot }: { snapshot: Snapshot }) => {
  const t = useTranslate();
  return (
    <Section padding={2} dividers={['end']} style={{ inlineSize: SIDEBAR_WIDTH, flexShrink: 0 }}>
      <Stack gap={2}>
        <List header={t('hosts')} density="compact">
          <Item label={t('hostThisMac')} description={t('summaryCounts', { servers: snapshot.summary.server_count, hosts: 1 })} isSelected />
        </List>
        {snapshot.presets.length > 0 && (
          <List header={t('presets')} density="compact">
            {snapshot.presets.map((preset) => (
              <Item
                key={preset.name}
                label={preset.name}
                description={preset.ports.length > 0 ? preset.ports.map((port) => `:${port}`).join(' ') : shortenPath(preset.cwd, snapshot.home)}
                endContent={<Token size="sm" color={preset.pid === null ? 'gray' : 'green'} label={t(preset.pid === null ? 'presetStateStopped' : 'presetStateRunning')} />}
              />
            ))}
          </List>
        )}
      </Stack>
    </Section>
  );
};

const ServerTable = ({ snapshot }: { snapshot: Snapshot }) => {
  const t = useTranslate();
  const locale = useLocale();
  const [kind, setKind] = useState<Kind>('all');
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<SortState>([{ sortKey: 'memory', direction: 'descending' }]);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set());
  const { begin: beginSweep, dialog: sweepDialog } = useSweep({ onSwept: () => setSelectedKeys(new Set()) });

  const allRows = useMemo(() => toRows(snapshot), [snapshot]);
  const rows = useMemo(() => {
    const visible = allRows.filter((row) => (kind === 'all' || row.kind === kind) && matchesSearch(row, query));
    return sortRows(visible, sort);
  }, [allRows, kind, query, sort]);
  const isSelectable = (row: Row) => row.server.is_stoppable;
  // Rows hidden by the filter or the search stay checked and are swept too.
  const checkedTargets = allRows
    .filter((row) => isSelectable(row) && selectedKeys.has(row.id))
    .map((row) => ({ pid: row.server.pid, started_at: row.server.started_at }));

  const { selectionConfig } = useTableSelectionState<Row>({ data: rows, idKey: 'id', selectedKeys, setSelectedKeys, getIsItemSelectable: isSelectable });
  const selection = useTableSelection<Row>({ ...selectionConfig, getRowLabel: (row) => t('sweepTarget', { project: row.title, pid: row.server.pid }) });
  const sorting = useTableSortable<Row, SortKey>({ sort, onSortChange: (next) => setSort(next as SortState) });

  const columns: TableColumn<Row>[] = [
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
    { key: 'cwd', header: t('columnFolder'), width: proportional(2), renderCell: (row) => (row.server.cwd ? shortenPath(row.server.cwd, snapshot.home) : '') },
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
          label={t('sweepChecked', { count: checkedTargets.length })}
          isDisabled={checkedTargets.length === 0}
          onClick={() => beginSweep({ kind: 'checked', targets: checkedTargets })}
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
