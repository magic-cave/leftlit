import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';
import { fetchHostView } from './agent';
import type { HostView } from './host/HostView';

// Constraint: the event name matches HOST_VIEW_EVENT in src-tauri/src/host.rs.
const HOST_VIEW_EVENT = 'host-view';

export const useHostView = (): HostView => {
  const [view, setView] = useState<HostView>({ status: 'connecting' });

  useEffect(() => {
    let isActive = true;
    fetchHostView()
      .then((current) => {
        if (isActive) setView(current);
      })
      .catch((error: unknown) => console.error('Reading the Host view failed:', error));
    const unlisten = listen<HostView>(HOST_VIEW_EVENT, (event) => setView(event.payload));
    unlisten.catch((error: unknown) => console.error('Subscribing to Host view updates failed:', error));
    return () => {
      isActive = false;
      unlisten.then((stop) => stop()).catch((error: unknown) => console.error('Unsubscribing from Host view updates failed:', error));
    };
  }, []);

  return view;
};
