import { Heading } from '@astryxdesign/core/Heading';
import { Section } from '@astryxdesign/core/Section';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { formatBytes } from './format';
import { useLocale, useTranslate } from './i18n';
import type { MemorySummary } from './protocol/MemorySummary';

const BAR_HEIGHT = 6;

const segments = [
  { key: 'preset', color: 'var(--color-success)', legend: 'legendPreset' },
  { key: 'leftover', color: 'var(--color-accent)', legend: 'legendLeftover' },
  { key: 'duplicate', color: 'var(--color-warning)', legend: 'legendDuplicate' },
] as const;

export const MemorySummaryBar = ({ summary, hostCount }: { summary: MemorySummary; hostCount: number }) => {
  const t = useTranslate();
  const locale = useLocale();
  const bytes = { preset: summary.preset_bytes, leftover: summary.leftover_bytes, duplicate: summary.duplicate_bytes };
  const total = bytes.preset + bytes.leftover + bytes.duplicate;

  return (
    <Section padding={3} dividers={['bottom']}>
      <Stack gap={1}>
        <Text type="supporting" color="secondary" weight="semibold">
          {t('summaryTitle')}
        </Text>
        <Stack direction="horizontal" gap={2} vAlign="end">
          <Heading level={2}>{formatBytes(locale, total)}</Heading>
          <Text type="supporting" color="secondary">
            {t('summaryCounts', { servers: summary.server_count, hosts: hostCount })}
          </Text>
        </Stack>
        <Stack
          direction="horizontal"
          height={BAR_HEIGHT}
          style={{ borderRadius: 'var(--radius-full)', overflow: 'hidden', background: 'var(--color-background-muted)' }}
        >
          {segments.map(({ key, color }) => (
            <Stack key={key} height={BAR_HEIGHT} width={`${total ? (bytes[key] / total) * 100 : 0}%`} style={{ background: color }} />
          ))}
        </Stack>
        <Stack direction="horizontal" gap={3} wrap="wrap">
          {segments.map(({ key, color, legend }) => (
            <Stack key={key} direction="horizontal" gap={1} vAlign="center">
              <Stack width={BAR_HEIGHT} height={BAR_HEIGHT} style={{ borderRadius: 'var(--radius-full)', background: color }} />
              <Text type="supporting" color="secondary">
                {t(legend, { memory: formatBytes(locale, bytes[key]) })}
              </Text>
            </Stack>
          ))}
        </Stack>
      </Stack>
    </Section>
  );
};
