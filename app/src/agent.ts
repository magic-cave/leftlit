import { Channel, invoke } from '@tauri-apps/api/core';
import type { HostEntry } from './host/HostEntry';
import type { LogEvent } from './host/LogEvent';
import type { PresetDraft } from './host/PresetDraft';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { PresetStartResult } from './protocol/PresetStartResult';
import type { PresetStopped } from './protocol/PresetStopped';
import type { RunCommand } from './protocol/RunCommand';
import type { StopRequest } from './protocol/StopRequest';
import type { Stopped } from './protocol/Stopped';
import type { SweepPlan } from './protocol/SweepPlan';
import type { SweepResult } from './protocol/SweepResult';
import type { SweepSelection } from './protocol/SweepSelection';

export const fetchHostsView = () => invoke<HostEntry[]>('hosts_view');
export const refreshHost = (hostId: string) => invoke<void>('refresh_host', { hostId });
/** Empty `name` and `browserAddress` fall back to the alias and the address ssh resolves it to. Rejects with a `HostChangeFailure`. */
export const addRemoteHost = (alias: string, name: string, browserAddress: string) =>
  invoke<void>('add_remote_host', { alias, name, browserAddress });
/** Rejects with a `HostChangeFailure`. */
export const removeRemoteHost = (hostId: string) => invoke<void>('remove_remote_host', { hostId });
export const reinstallAgent = (hostId: string) => invoke<void>('reinstall_agent', { hostId });
/** These reject with a `RequestFailure`. */
export const stopServer = (hostId: string, pid: number, startedAt: number) => invoke<Stopped>('stop_server', { hostId, pid, startedAt });
export const startPreset = (hostId: string, name: string, isPortConflictAccepted: boolean) =>
  invoke<PresetStartResult>('start_preset', { hostId, name, isPortConflictAccepted });
export const restartPreset = (hostId: string, name: string, isPortConflictAccepted: boolean) =>
  invoke<PresetStartResult>('restart_preset', { hostId, name, isPortConflictAccepted });
export const stopPreset = (hostId: string, name: string) => invoke<PresetStopped>('stop_preset', { hostId, name });
/** `originalName` is the Preset being edited (it may be renamed); `null` adds a new one. */
export const savePreset = (hostId: string, originalName: string | null, definition: PresetDefinition) =>
  invoke<void>('save_preset', { hostId, originalName, definition });
export const deletePreset = (hostId: string, name: string) => invoke<void>('delete_preset', { hostId, name });
/** What the `package.json` of a folder on the Host offers as a Preset's command; empty without one. Rejects with a `RequestFailure`. */
export const readRunCommands = (hostId: string, folder: string) => invoke<RunCommand[]>('read_run_commands', { hostId, folder });
/** Opens the settings window on the form for a new Preset, filled from `draft`. */
export const openPresetForm = (draft: PresetDraft) => invoke<void>('open_preset_form', { draft });
/** The draft the settings window was opened for, handed over once. */
export const takePresetDraft = () => invoke<PresetDraft | null>('take_preset_draft');
export const planSweep = (hostId: string, selection: SweepSelection) => invoke<SweepPlan>('plan_sweep', { hostId, selection });
export const sweep = (hostId: string, targets: StopRequest[]) => invoke<SweepResult>('sweep', { hostId, targets });
/**
 * Sends the last `lines` lines, then every new batch, to `onEvent` until `unfollowLog` or the window closes.
 * One follow per window: a new call replaces the previous one. Rejects with a `RequestFailure` when the
 * stream cannot start.
 */
export const followLog = (hostId: string, name: string, lines: number, onEvent: (event: LogEvent) => void) => {
  const channel = new Channel<LogEvent>();
  channel.onmessage = onEvent;
  return invoke<void>('follow_log', { hostId, name, lines, onEvent: channel });
};
/** The log's last `lines` lines, read once. Rejects with a `RequestFailure`. */
export const readLogTail = (hostId: string, name: string, lines: number) => invoke<string[]>('read_log_tail', { hostId, name, lines });
export const unfollowLog = () => invoke<void>('unfollow_log');
export const openTableWindow = () => invoke<void>('open_table_window');
export const openSettingsWindow = () => invoke<void>('open_settings_window');
export const openLogWindow = (hostId: string, name: string) => invoke<void>('open_log_window', { hostId, name });
export const backToPopover = () => invoke<void>('back_to_popover');
export const openPort = (hostId: string, port: number) => invoke<void>('open_port', { hostId, port });
/** For a remote Host's port: opens it in the browser on this Mac's localhost. The tunnel's progress and failure arrive in the Host view. */
export const openPortOnLocalhost = (hostId: string, port: number) => invoke<void>('open_port_on_localhost', { hostId, port });
/** Ends the tunnel, stops one that is still opening, or dismisses a failed one. */
export const closeTunnel = (hostId: string, port: number) => invoke<void>('close_tunnel', { hostId, port });
export const fetchSystemLocale = () => invoke<string>('system_locale');
export const fetchLoginItemEnabled = () => invoke<boolean>('login_item_enabled');
export const setLoginItemEnabled = (isEnabled: boolean) => invoke<void>('set_login_item_enabled', { isEnabled });
export const quitApp = () => invoke<void>('quit_app');
