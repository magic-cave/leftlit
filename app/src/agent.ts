import { invoke } from '@tauri-apps/api/core';
import type { AgentHello } from './protocol/AgentHello';

export const fetchAgentHello = () => invoke<AgentHello>('agent_hello');
export const fetchSystemLocale = () => invoke<string>('system_locale');
export const quitApp = () => invoke<void>('quit_app');
