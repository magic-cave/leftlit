import { invoke } from '@tauri-apps/api/core';
import type { HostView } from './host/HostView';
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
export const planSweep = (selection: SweepSelection) => invoke<SweepPlan>('plan_sweep', { selection });
export const sweep = (targets: StopRequest[]) => invoke<SweepResult>('sweep', { targets });
export const openTableWindow = () => invoke<void>('open_table_window');
export const backToPopover = () => invoke<void>('back_to_popover');
export const openPort = (port: number) => invoke<void>('open_port', { port });
export const fetchSystemLocale = () => invoke<string>('system_locale');
export const quitApp = () => invoke<void>('quit_app');
