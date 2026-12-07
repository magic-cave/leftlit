export const en = {
  agentConnected: 'Connected',
  agentConnecting: 'Connecting to the Agent…',
  agentDetail: 'Agent {version} · {os} {arch}',
  agentUnreachableDetail: 'Cannot reach the Agent: {detail}',
  hostThisMac: 'This Mac',
  hostsLabel: 'Hosts',
  quit: 'Quit Leftlit',
  retry: 'Try again',
} as const;

export type MessageKey = keyof typeof en;
export type Messages = Record<MessageKey, string>;
