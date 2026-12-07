import { createContext, useContext, type ReactNode } from 'react';
import { formatLastSeen } from './format';
import type { HostEntry } from './host/HostEntry';
import type { Locale, Translate } from './i18n';

// Constraint: matches LOCAL_BROWSER_ADDRESS in src-tauri/src/commands.rs.
const LOCAL_BROWSER_ADDRESS = 'localhost';

const HostContext = createContext<HostEntry | null>(null);

/** Everything inside acts on this Host: Stop, Sweep, Presets, logs and port links. */
export const HostScope = ({ host, children }: { host: HostEntry; children: ReactNode }) => (
  <HostContext.Provider value={host}>{children}</HostContext.Provider>
);

export const useScopedHost = (): HostEntry => {
  const host = useContext(HostContext);
  if (host === null) throw new Error('useScopedHost needs a HostScope above it');
  return host;
};

export const hostName = (t: Translate, host: HostEntry): string => host.remote?.name ?? t('hostThisMac');

export const browserAddress = (host: HostEntry): string => host.remote?.browser_address ?? LOCAL_BROWSER_ADDRESS;

/** "Not connected" with when the Agent last answered, for a Host without a snapshot. */
export const lastSeenText = (t: Translate, locale: Locale, host: HostEntry): string =>
  host.last_seen_at_ms === null ? t('hostNeverSeen') : t('hostLastSeen', { time: formatLastSeen(locale, host.last_seen_at_ms) });
