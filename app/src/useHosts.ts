import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { fetchHostsView } from './agent';
import type { HostEntry } from './host/HostEntry';

// Constraint: the event name matches HOSTS_VIEW_EVENT in src-tauri/src/host.rs.
const HOSTS_VIEW_EVENT = 'hosts-view';

/** Every Host, this Mac first; empty until the first answer arrives. */
export const useHosts = (): HostEntry[] => {
  const [hosts, setHosts] = useState<HostEntry[]>([]);

  useEffect(() => {
    let isActive = true;
    // Goal: a slow first read never replaces a newer view an event already delivered.
    let hasEvent = false;
    fetchHostsView()
      .then((current) => {
        if (isActive && !hasEvent) setHosts(current);
      })
      .catch((error: unknown) => console.error('Reading the Host views failed:', error));
    const unlisten = listen<HostEntry[]>(HOSTS_VIEW_EVENT, (event) => {
      hasEvent = true;
      setHosts(event.payload);
    });
    unlisten.catch((error: unknown) => console.error('Subscribing to Host view updates failed:', error));
    return () => {
      isActive = false;
      unlisten.then((stop) => stop()).catch((error: unknown) => console.error('Unsubscribing from Host view updates failed:', error));
    };
  }, []);

  return hosts;
};

export const useHost = (hostId: string): HostEntry | undefined => useHosts().find((host) => host.id === hostId);
