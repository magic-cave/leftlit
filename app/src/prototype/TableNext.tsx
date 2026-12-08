// PROTOTYPE: the table window redrawn with one-line rows and a command column that gets the spare width.
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useState } from 'react';
import { backToPopover } from '../agent';
import { formatBytes, formatUptime, serverTitle, shortenPath } from '../format';
import type { HostEntry } from '../host/HostEntry';
import { hostName } from '../hostScope';
import { useLocale, useTranslate } from '../i18n';
import { PresetStateToken } from '../PresetStateToken';
import type { Server } from '../protocol/Server';
import { useHosts } from '../useHosts';
import { BackIcon } from './icons';
import './prototype.css';

const MILLISECONDS_PER_SECOND = 1000;

const KINDS = ['all', 'leftover', 'duplicate', 'preset', 'hidden'] as const;
type Kind = (typeof KINDS)[number];
type RowKind = Exclude<Kind, 'all'>;

const KIND_LABELS: Record<Kind, string> = { all: '전체', leftover: '남은 서버', duplicate: '중복', preset: 'Preset', hidden: '그 밖' };
const KIND_COLORS: Record<RowKind, string> = {
  leftover: 'var(--color-accent)',
  duplicate: 'var(--color-warning)',
  preset: 'var(--color-success)',
  hidden: 'var(--color-text-disabled)',
};

const SORT_KEYS = ['port', 'memory', 'cpu', 'uptime'] as const;
type SortKey = (typeof SORT_KEYS)[number];

type Row = { id: string; hostId: string; hostName: string; home: string; server: Server; kind: RowKind; title: string } & Record<SortKey, number>;

const rowsOf = (host: HostEntry, name: string): Row[] => {
  if (host.view.status !== 'connected') return [];
  const { snapshot } = host.view;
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
    port: server.ports[0] ?? 0,
    memory: server.memory_bytes,
    cpu: server.cpu_percent,
    uptime: snapshot.sampled_at_ms / MILLISECONDS_PER_SECOND - server.started_at,
  }));
};

export const TableNext = () => {
  const t = useTranslate();
  const locale = useLocale();
  const hosts = useHosts();
  const [hostId, setHostId] = useState<string | null>(null);
  const [kind, setKind] = useState<Kind>('all');
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState<{ key: SortKey; sign: 1 | -1 }>({ key: 'memory', sign: -1 });
  const [checkedIds, setCheckedIds] = useState<ReadonlySet<string>>(new Set());

  const allRows = hosts.flatMap((host) => rowsOf(host, hostName(t, host)));
  const rows = allRows
    .filter((row) => hostId === null || row.hostId === hostId)
    .filter((row) => kind === 'all' || row.kind === kind)
    .filter((row) => [row.title, row.hostName, row.server.pid, row.server.cwd ?? '', row.server.command_line, ...row.server.ports].join(' ').toLowerCase().includes(query.toLowerCase()))
    .sort((left, right) => sort.sign * (left[sort.key] - right[sort.key]));
  const shownBytes = rows.reduce((total, row) => total + row.memory, 0);
  const checkedCount = rows.filter((row) => checkedIds.has(row.id)).length;
  const isShowingHost = hostId === null && hosts.length > 1;

  const toggleChecked = (id: string) => setCheckedIds((current) => new Set(current.has(id) ? [...current].filter((each) => each !== id) : [...current, id]));
  const sortBy = (key: SortKey) => setSort((current) => ({ key, sign: current.key === key && current.sign === -1 ? 1 : -1 }));
  const sortHeader = (key: SortKey, label: string, isEnd = false) => (
    <th className={isEnd ? 'lx-end' : undefined} aria-sort={sort.key === key ? (sort.sign === -1 ? 'descending' : 'ascending') : undefined}>
      <button type="button" onClick={() => sortBy(key)}>
        {label}
        {sort.key === key && (sort.sign === -1 ? ' ↓' : ' ↑')}
      </button>
    </th>
  );

  return (
    <div className="lx-window">
      <div className="lx-titlebar">
        <IconButton
          variant="ghost"
          size="sm"
          icon={<Icon icon={BackIcon} />}
          label={t('backToPopover')}
          tooltip={t('backToPopover')}
          onClick={() => void backToPopover().catch((error: unknown) => console.error('Returning to the popover failed:', error))}
        />
        <span className="lx-title">{t('tableTitle')}</span>
        <span className="lx-dim lx-num">
          {rows.length}개 · {formatBytes(locale, shownBytes)}
        </span>
      </div>
      <div className="lx-window-body">
        <nav className="lx-rail">
          <div className="lx-rail-label">Host</div>
          {hosts.length > 1 && (
            <button type="button" className="lx-rail-item" aria-current={hostId === null} onClick={() => setHostId(null)}>
              {t('hostAllHosts')}
              <span className="lx-spacer" />
              <small>{allRows.filter((row) => row.kind !== 'hidden').length}</small>
            </button>
          )}
          {hosts.map((host) => (
            <button key={host.id} type="button" className="lx-rail-item" aria-current={hostId === host.id} onClick={() => setHostId(host.id)}>
              {hostName(t, host)}
              <span className="lx-spacer" />
              {host.view.status === 'connected' ? <small>{host.view.snapshot.summary.server_count}</small> : <Icon icon="warning" size="xsm" color="secondary" />}
            </button>
          ))}
          {hosts.map(
            (host) =>
              host.view.status === 'connected' &&
              host.view.snapshot.presets.length > 0 && (
                <div key={host.id}>
                  <div className="lx-rail-label">{hostName(t, host)}의 Preset</div>
                  {host.view.snapshot.presets.map((preset) => (
                    <button
                      key={preset.definition.name}
                      type="button"
                      className="lx-rail-item"
                      onClick={() => {
                        setHostId(host.id);
                        setQuery(preset.definition.name);
                      }}
                    >
                      <span className="lx-truncate">{preset.definition.name}</span>
                      <span className="lx-spacer" />
                      <PresetStateToken state={preset.state} />
                    </button>
                  ))}
                </div>
              ),
          )}
        </nav>
        <div className="lx-table-pane">
          <div className="lx-toolbar">
            <SegmentedControl size="sm" value={kind} onChange={(value) => setKind(KINDS.find((each) => each === value) ?? 'all')} label="종류">
              {KINDS.map((each) => (
                <SegmentedControlItem key={each} value={each} label={KIND_LABELS[each]} />
              ))}
            </SegmentedControl>
            <TextInput type="search" size="sm" width={260} label="검색" isLabelHidden placeholder="이름, 포트, 폴더, 명령줄" value={query} onChange={setQuery} />
            <span className="lx-spacer" />
            {checkedCount > 0 && <Button variant="destructive" size="sm" label={`체크한 ${checkedCount}개 끄기`} />}
          </div>
          <div className="lx-table-scroll">
            <table className="lx-table">
              <colgroup>
                <col style={{ inlineSize: 32 }} />
                <col style={{ inlineSize: 132 }} />
                <col style={{ inlineSize: 92 }} />
                {isShowingHost && <col style={{ inlineSize: 64 }} />}
                <col style={{ inlineSize: 100 }} />
                <col style={{ inlineSize: 76 }} />
                <col style={{ inlineSize: 60 }} />
                <col style={{ inlineSize: 104 }} />
                <col style={{ inlineSize: 72 }} />
                <col />
              </colgroup>
              <thead>
                <tr>
                  <th />
                  <th>{t('columnServer')}</th>
                  <th>종류</th>
                  {isShowingHost && <th>{t('columnHost')}</th>}
                  {sortHeader('port', t('columnPorts'))}
                  {sortHeader('memory', t('columnMemory'), true)}
                  {sortHeader('cpu', t('columnCpu'), true)}
                  {sortHeader('uptime', t('columnUptime'))}
                  <th>{t('columnPid')}</th>
                  <th>{t('columnCommand')}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.id}>
                    <td>
                      {row.server.is_stoppable && (
                        <input type="checkbox" aria-label={`${row.title} ${row.server.pid}`} checked={checkedIds.has(row.id)} onChange={() => toggleChecked(row.id)} />
                      )}
                    </td>
                    <td className="lx-name" title={row.server.cwd ? shortenPath(row.server.cwd, row.home) : undefined}>
                      {row.title}
                    </td>
                    <td className="lx-kind">
                      <i style={{ background: KIND_COLORS[row.kind] }} />
                      {KIND_LABELS[row.kind]}
                    </td>
                    {isShowingHost && <td className="lx-dim">{row.hostName}</td>}
                    <td className="lx-mono">{row.server.ports.map((port) => `:${port}`).join(' ')}</td>
                    <td className="lx-end">{formatBytes(locale, row.memory)}</td>
                    <td className="lx-end lx-dim">{row.cpu.toFixed(1)}%</td>
                    <td className="lx-dim">{formatUptime(t, Math.max(0, row.uptime))}</td>
                    <td className="lx-mono lx-dim">{row.server.pid}</td>
                    <td className="lx-mono lx-dim" title={row.server.command_line}>
                      {row.server.command_line}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </div>
  );
};
