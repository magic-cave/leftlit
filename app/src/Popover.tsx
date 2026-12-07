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
import { useHostView } from './useHostView';

const EMPTY_SUMMARY: MemorySummary = { server_count: 0, preset_bytes: 0, leftover_bytes: 0, duplicate_bytes: 0 };

export const Popover = () => {
  const t = useTranslate();
  const view = useHostView();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const isConnected = view.status === 'connected';

  return (
    <Layout
      header={
        <LayoutHeader padding={0}>
          <MemorySummaryBar summary={isConnected ? view.snapshot.summary : EMPTY_SUMMARY} hostCount={isConnected ? 1 : 0} />
        </LayoutHeader>
      }
      content={
        <LayoutContent isScrollable padding={0}>
          <HostSection view={view} isShowingAll={isShowingAll} />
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
