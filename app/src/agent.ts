import { invoke } from '@tauri-apps/api/core';
import type { HostView } from './host/HostView';
import type { Stopped } from './protocol/Stopped';

export const fetchHostView = () => invoke<HostView>('host_view');
export const refreshHost = () => invoke<void>('refresh_host');
/** Rejects with a `StopFailure`. */
export const stopServer = (pid: number, startedAt: number) => invoke<Stopped>('stop_server', { pid, startedAt });
export const openPort = (port: number) => invoke<void>('open_port', { port });
export const fetchSystemLocale = () => invoke<string>('system_locale');
export const quitApp = () => invoke<void>('quit_app');
