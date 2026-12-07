import { Channel, invoke } from '@tauri-apps/api/core';
import type { HostView } from './host/HostView';
import type { LogEvent } from './host/LogEvent';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetStopped } from './protocol/PresetStopped';
import type { StopRequest } from './protocol/StopRequest';
import type { Stopped } from './protocol/Stopped';
import type { SweepPlan } from './protocol/SweepPlan';
import type { SweepResult } from './protocol/SweepResult';
import type { SweepSelection } from './protocol/SweepSelection';

export const fetchHostView = () => invoke<HostView>('host_view');
export const refreshHost = () => invoke<void>('refresh_host');
/** These reject with a `RequestFailure`. */
export const stopServer = (pid: number, startedAt: number) => invoke<Stopped>('stop_server', { pid, startedAt });
export const startPreset = (name: string, isPortConflictAccepted: boolean) =>
  invoke<PresetStartResult>('start_preset', { name, isPortConflictAccepted });
export const restartPreset = (name: string, isPortConflictAccepted: boolean) =>
  invoke<PresetStartResult>('restart_preset', { name, isPortConflictAccepted });
export const stopPreset = (name: string) => invoke<PresetStopped>('stop_preset', { name });
/** `originalName` is the Preset being edited (it may be renamed); `null` adds a new one. */
export const savePreset = (originalName: string | null, definition: PresetDefinition) =>
  invoke<void>('save_preset', { originalName, definition });
export const deletePreset = (name: string) => invoke<void>('delete_preset', { name });
export const planSweep = (selection: SweepSelection) => invoke<SweepPlan>('plan_sweep', { selection });
export const sweep = (targets: StopRequest[]) => invoke<SweepResult>('sweep', { targets });
/**
 * Sends the last `lines` lines, then every new batch, to `onEvent` until `unfollowLog` or the window closes.
 * One follow per window: a new call replaces the previous one. Rejects with a `RequestFailure` when the
 * stream cannot start.
 */
export const followLog = (name: string, lines: number, onEvent: (event: LogEvent) => void) => {
  const channel = new Channel<LogEvent>();
  channel.onmessage = onEvent;
  return invoke<void>('follow_log', { name, lines, onEvent: channel });
};
export const unfollowLog = () => invoke<void>('unfollow_log');
export const openTableWindow = () => invoke<void>('open_table_window');
export const openSettingsWindow = () => invoke<void>('open_settings_window');
export const openLogWindow = (name: string) => invoke<void>('open_log_window', { name });
export const backToPopover = () => invoke<void>('back_to_popover');
export const openPort = (port: number) => invoke<void>('open_port', { port });
export const fetchSystemLocale = () => invoke<string>('system_locale');
export const fetchLoginItemEnabled = () => invoke<boolean>('login_item_enabled');
export const setLoginItemEnabled = (isEnabled: boolean) => invoke<void>('set_login_item_enabled', { isEnabled });
export const quitApp = () => invoke<void>('quit_app');
