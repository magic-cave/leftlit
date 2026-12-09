import { Icon } from '@astryxdesign/core/Icon';
import { useRef, type KeyboardEvent } from 'react';
import type { HostEntry } from './host/HostEntry';
import { hostName } from './hostScope';
import { useTranslate } from './i18n';

type HostTabsProps = {
  hosts: HostEntry[];
  selectedId: string;
  onSelect: (hostId: string) => void;
  tabId: (hostId: string) => string;
  panelId: string;
};

/** Arrow keys move between Hosts and select the one they land on, as a tab list does. */
export const HostTabs = ({ hosts, selectedId, onSelect, tabId, panelId }: HostTabsProps) => {
  const t = useTranslate();
  const tabsRef = useRef(new Map<string, HTMLButtonElement>());

  const selectAt = (index: number) => {
    const host = hosts[(index + hosts.length) % hosts.length];
    if (!host) return;
    onSelect(host.id);
    tabsRef.current.get(host.id)?.focus();
  };

  const moveFocus = (event: KeyboardEvent<HTMLDivElement>) => {
    const current = hosts.findIndex((host) => host.id === selectedId);
    const target = { ArrowRight: current + 1, ArrowLeft: current - 1, Home: 0, End: hosts.length - 1 }[event.key];
    if (target === undefined) return;
    event.preventDefault();
    selectAt(target);
  };

  return (
    <div className="ll-host-tabs" role="tablist" aria-label={t('hostTabs')} onKeyDown={moveFocus}>
      {hosts.map((host) => {
        const name = hostName(t, host);
        const isSelected = host.id === selectedId;
        const serverCount = host.view.status === 'connected' ? host.view.snapshot.summary.server_count : null;
        return (
          <button
            key={host.id}
            ref={(element) => {
              if (element) tabsRef.current.set(host.id, element);
              else tabsRef.current.delete(host.id);
            }}
            id={tabId(host.id)}
            type="button"
            role="tab"
            className="ll-host-tab"
            aria-selected={isSelected}
            aria-controls={isSelected ? panelId : undefined}
            aria-label={serverCount === null ? t('hostTabUnavailable', { name }) : t('hostTabServers', { name, count: serverCount })}
            tabIndex={isSelected ? 0 : -1}
            onClick={() => onSelect(host.id)}
          >
            {name}
            {serverCount === null ? <Icon icon="warning" size="xsm" color="secondary" /> : <span className="ll-tag">{serverCount}</span>}
          </button>
        );
      })}
    </div>
  );
};
