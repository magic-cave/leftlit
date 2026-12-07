import { useCallback, useEffect, useRef, useState } from 'react';
import { fetchAgentHello } from './agent';
import type { AgentHello } from './protocol/AgentHello';

export type AgentStatus =
  | { state: 'connecting' }
  | { state: 'connected'; hello: AgentHello }
  | { state: 'unreachable'; detail: string };

export const useAgentHello = () => {
  const [status, setStatus] = useState<AgentStatus>({ state: 'connecting' });
  const latestAttempt = useRef(0);

  const connect = useCallback(() => {
    const attempt = ++latestAttempt.current;
    const isCurrent = () => attempt === latestAttempt.current;
    setStatus({ state: 'connecting' });
    fetchAgentHello()
      .then((hello) => {
        if (isCurrent()) setStatus({ state: 'connected', hello });
      })
      .catch((error: unknown) => {
        const detail = String(error);
        console.error('Agent hello failed:', detail);
        if (isCurrent()) setStatus({ state: 'unreachable', detail });
      });
  }, []);

  useEffect(connect, [connect]);

  return { status, retry: connect };
};
