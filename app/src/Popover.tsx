import { Button } from '@astryxdesign/core/Button';
import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { Stack } from '@astryxdesign/core/Stack';
import { useState } from 'react';
import { openSettingsWindow, openTableWindow, quitApp } from './agent';
import { HostSection } from './HostSection';
import { useTranslate } from './i18n';
import { MemorySummaryBar } from './MemorySummaryBar';
import type { MemorySummary } from './protocol/MemorySummary';
import { useHosts } from './useHosts';

const EMPTY_SUMMARY: MemorySummary = { server_count: 0, preset_bytes: 0, leftover_bytes: 0, duplicate_bytes: 0 };

const addSummaries = (total: MemorySummary, each: MemorySummary): MemorySummary => ({
  server_count: total.server_count + each.server_count,
  preset_bytes: total.preset_bytes + each.preset_bytes,
  leftover_bytes: total.leftover_bytes + each.leftover_bytes,
  duplicate_bytes: total.duplicate_bytes + each.duplicate_bytes,
});

export const Popover = () => {
  const t = useTranslate();
  const hosts = useHosts();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const summaries = hosts.flatMap((host) => (host.view.status === 'connected' ? [host.view.snapshot.summary] : []));
  const summary = summaries.reduce(addSummaries, EMPTY_SUMMARY);

  return (
    <Layout
      header={
        <LayoutHeader padding={0}>
          <MemorySummaryBar summary={summary} hostCount={summaries.length} />
        </LayoutHeader>
      }
      content={
        <LayoutContent isScrollable padding={0}>
          {hosts.map((host) => (
            <HostSection key={host.id} host={host} isShowingAll={isShowingAll} />
          ))}
        </LayoutContent>
      }
      footer={
        <LayoutFooter hasDivider>
          <Stack direction="horizontal" vAlign="center" hAlign="between">
            <CheckboxInput label={t('showAll')} value={isShowingAll} onChange={setIsShowingAll} />
            <Stack direction="horizontal" gap={1}>
              <Button
                variant="ghost"
                size="sm"
                label={t('viewLarger')}
                onClick={() => void openTableWindow().catch((error: unknown) => console.error('Opening the table window failed:', error))}
              />
              <Button
                variant="ghost"
                size="sm"
                label={t('settings')}
                onClick={() => void openSettingsWindow().catch((error: unknown) => console.error('Opening the settings window failed:', error))}
              />
              <Button variant="ghost" size="sm" label={t('quit')} onClick={() => void quitApp()} />
            </Stack>
          </Stack>
        </LayoutFooter>
      }
    />
  );
};
