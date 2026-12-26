import type { Server } from './protocol/Server';
import type { SweepPlan } from './protocol/SweepPlan';

/** What a Sweep would stop on one Host. */
export type HostPlan = { hostId: string; hostName: string; plan: SweepPlan };

/** A PID alone can appear on two Hosts. */
export const targetKey = (hostId: string, server: Server): string => `${hostId}:${server.pid}`;

const isConnected = (server: Server) => server.connection_count > 0;

export const countConnectedTargets = (plans: HostPlan[]): number =>
  plans.reduce((total, { plan }) => total + plan.targets.filter(isConnected).length, 0);

/** Every target but the ones somebody is connected to; the user may check those too. */
export const initialChoice = (plans: HostPlan[]): ReadonlySet<string> =>
  new Set(plans.flatMap(({ hostId, plan }) => plan.targets.filter((server) => !isConnected(server)).map((server) => targetKey(hostId, server))));

export const withChoice = (checkedKeys: ReadonlySet<string>, key: string, isChecked: boolean): ReadonlySet<string> => {
  const next = new Set(checkedKeys);
  if (isChecked) next.add(key);
  else next.delete(key);
  return next;
};

/** The plans cut down to the checked targets, without the Hosts that have none left. */
export const chosenPlans = (plans: HostPlan[], checkedKeys: ReadonlySet<string>): HostPlan[] =>
  plans.flatMap(({ hostId, hostName, plan }) => {
    const targets = plan.targets.filter((server) => checkedKeys.has(targetKey(hostId, server)));
    if (targets.length === 0) return [];
    const freedBytes = targets.reduce((total, server) => total + server.memory_bytes, 0);
    return [{ hostId, hostName, plan: { ...plan, targets, freed_memory_bytes: freedBytes } }];
  });
