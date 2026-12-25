import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Maximize2, Settings } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { openSettingsWindow, openTableWindow, quitApp } from './agent';
import { HostPanel } from './HostPanel';
import { hostName } from './hostScope';
import { HostTabs } from './HostTabs';
import { useTranslate } from './i18n';
import { connectedSnapshot, PopoverSummary } from './PopoverSummary';
import { PresetRowsScope } from './presetRowScope';
import type { SweepSelection } from './protocol/SweepSelection';
import { useSweep } from './SweepDialog';
import { useHosts } from './useHosts';
import './Popover.css';

const KEEP_NEWEST_EVERYWHERE: SweepSelection = { kind: 'keep_newest', pids: null };

/**
 * When the panel becomes key, WebKit focuses the first focusable element as if it were reached by Tab,
 * which drew a focus ring on the summary button every time the popover opened. Keyboard users still
 * start from the top with Tab.
 */
const useClearFocusOnShow = () => {
  useEffect(() => {
    const clearFocus = () => {
      // Intentionally deferred: WebKit moves the focus in after the window's focus event.
      window.setTimeout(() => {
        if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
      }, 0);
    };
    window.addEventListener('focus', clearFocus);
    return () => window.removeEventListener('focus', clearFocus);
  }, []);
};

/** The summary, then one Host at a time behind tabs, then the way to the other windows. */
export const Popover = () => {
  const t = useTranslate();
  const hosts = useHosts();
  const idPrefix = useId();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const [selectedHostId, setSelectedHostId] = useState<string | null>(null);
  useClearFocusOnShow();
  // Lives above the Host panels so a running Sweep keeps its sheet when the list or the tab changes.
  const { begin: beginSweep, dialog: sweepDialog } = useSweep();
  // A Host that left the list hands the selection back to the first Host (this Mac).
  const selectedHost = hosts.find((host) => host.id === selectedHostId) ?? hosts[0];
  const hasTabs = hosts.length > 1;
  const panelId = `${idPrefix}host-panel`;
  const tabId = (hostId: string) => `${idPrefix}host-tab-${hostId}`;

  const sweepEveryDuplicate = () =>
    beginSweep(
      hosts
        .filter((host) => (connectedSnapshot(host)?.duplicate_groups.length ?? 0) > 0)
        .map((host) => ({ hostId: host.id, hostName: hostName(t, host), selection: KEEP_NEWEST_EVERYWHERE })),
    );

  return (
    <div className="ll-popover">
      {sweepDialog}
      <PopoverSummary hosts={hosts} onSweepDuplicates={sweepEveryDuplicate} />
      {hasTabs && selectedHost && (
        <HostTabs hosts={hosts} selectedId={selectedHost.id} onSelect={setSelectedHostId} tabId={tabId} panelId={panelId} />
      )}
      <div className="ll-popover-scroll">
        <PresetRowsScope hosts={hosts}>
          {selectedHost && (
            <HostPanel
              key={selectedHost.id}
              id={panelId}
              tabId={hasTabs ? tabId(selectedHost.id) : undefined}
              host={selectedHost}
              isShowingAll={isShowingAll}
              onSweep={(selection) => beginSweep([{ hostId: selectedHost.id, hostName: hostName(t, selectedHost), selection }])}
            />
          )}
        </PresetRowsScope>
      </div>
      <footer className="ll-popover-footer">
        <Button
          variant="ghost"
          size="sm"
          icon={<Icon icon={Maximize2} />}
          label={t('viewLarger')}
          onClick={() => void openTableWindow().catch((error: unknown) => console.error('Opening the table window failed:', error))}
        />
        <span className="ll-spacer" />
        <IconButton
          variant="ghost"
          size="sm"
          icon={<Icon icon={Settings} />}
          label={t('settings')}
          tooltip={t('settings')}
          onClick={() => void openSettingsWindow().catch((error: unknown) => console.error('Opening the settings window failed:', error))}
        />
        <MoreMenu
          size="sm"
          label={t('moreActions')}
          placement="above"
          alignment="end"
          items={[
            {
              id: 'show-all',
              label: t('showAll'),
              endContent: isShowingAll ? <Icon icon="check" size="sm" /> : undefined,
              onClick: () => setIsShowingAll((current) => !current),
            },
            { type: 'divider' },
            { id: 'quit', label: t('quit'), onClick: () => void quitApp() },
          ]}
        />
      </footer>
    </div>
  );
};
