import { Button } from '@astryxdesign/core/Button';
import { formatBytes } from './format';
import type { HostEntry } from './host/HostEntry';
import { useLocale, useTranslate } from './i18n';
import type { MemorySummary } from './protocol/MemorySummary';
import type { Snapshot } from './protocol/Snapshot';

const SEGMENTS = [
  { key: 'preset_bytes', color: 'var(--color-success)', legend: 'legendPreset' },
  { key: 'leftover_bytes', color: 'var(--color-accent)', legend: 'legendLeftover' },
  { key: 'duplicate_bytes', color: 'var(--color-warning)', legend: 'legendDuplicate' },
] as const;

type ByteKey = (typeof SEGMENTS)[number]['key'];

export const connectedSnapshot = (host: HostEntry): Snapshot | null => (host.view.status === 'connected' ? host.view.snapshot : null);

/** The Leftovers a "keep the newest" Sweep would stop across these Hosts. */
export const redundantCount = (snapshots: Snapshot[]): number =>
  snapshots.reduce((count, snapshot) => count + snapshot.duplicate_groups.reduce((inner, group) => inner + group.pids.length - 1, 0), 0);

/** Total memory, counts, the split by kind, and one button that cleans up every Duplicate group. */
export const PopoverSummary = ({ hosts, onSweepDuplicates }: { hosts: HostEntry[]; onSweepDuplicates: () => void }) => {
  const t = useTranslate();
  const locale = useLocale();
  const snapshots = hosts.flatMap((host) => connectedSnapshot(host) ?? []);
  const sum = (key: keyof MemorySummary) => snapshots.reduce((total, snapshot) => total + snapshot.summary[key], 0);
  const bytes: Record<ByteKey, number> = { preset_bytes: sum('preset_bytes'), leftover_bytes: sum('leftover_bytes'), duplicate_bytes: sum('duplicate_bytes') };
  const total = bytes.preset_bytes + bytes.leftover_bytes + bytes.duplicate_bytes;
  const duplicates = redundantCount(snapshots);

  return (
    <header className="ll-summary">
      <div className="ll-summary-top">
        <span className="ll-total ll-num">{formatBytes(locale, total)}</span>
        <span className="ll-summary-counts ll-num">{t('summaryCounts', { servers: sum('server_count'), hosts: snapshots.length })}</span>
        <span className="ll-spacer" />
        {duplicates > 0 && (
          <Button
            variant="primary"
            size="sm"
            label={t('sweepDuplicates', { count: duplicates, memory: formatBytes(locale, bytes.duplicate_bytes) })}
            onClick={onSweepDuplicates}
          />
        )}
      </div>
      <div className="ll-bar" aria-hidden>
        {SEGMENTS.filter(({ key }) => bytes[key] > 0).map(({ key, color }) => (
          <span key={key} style={{ inlineSize: `${(bytes[key] / total) * 100}%`, background: color }} />
        ))}
      </div>
      <div className="ll-legend ll-num">
        {SEGMENTS.map(({ key, color, legend }) => (
          <span key={key}>
            <i style={{ background: color }} aria-hidden />
            {t(legend, { memory: formatBytes(locale, bytes[key]) })}
          </span>
        ))}
      </div>
    </header>
  );
};
