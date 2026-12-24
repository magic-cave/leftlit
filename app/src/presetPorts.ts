import { serverLabel, uptimeSeconds } from './format.ts';
import type { PortConflict } from './protocol/PortConflict';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { PresetView } from './protocol/PresetView';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';

// Goal: a server that opens a debug port just before its expected port does not flash as shifted.
const SETTLED_UPTIME_SECONDS = 5;

/** Expected ports nothing of the Preset listens on, and at most as many ports its servers opened instead. */
export type PortShift = { expected: number[]; actual: number[] };

/** A server on ports a Preset expects. */
export type PortBlocker = { server: Server; ports: number[] };

/** `null` while a Preset is merely slow: some expected ports still closed, but no other port open. */
export const findPortShift = (preset: PresetView, snapshot: Snapshot): PortShift | null => {
  if (preset.state.state !== 'starting') return null;
  const { name, ports: expectedPorts } = preset.definition;
  const expected = expectedPorts.filter((port) => !preset.ports.includes(port));
  const unexpected = snapshot.servers
    .filter((server) => server.preset === name && uptimeSeconds(server, snapshot.sampled_at_ms) > SETTLED_UPTIME_SECONDS)
    .flatMap((server) => server.ports)
    .filter((port) => !expectedPorts.includes(port));
  const actual = pickSubstitutes(expected, sortedUnique(unexpected));
  return actual.length > 0 ? { expected, actual } : null;
};

/**
 * One opened port per closed one, the next higher first, since a dev server counts up from a taken port.
 * The rest are debug or random ports: saved as expected, they would keep the next run from ever counting as running.
 */
const pickSubstitutes = (expected: number[], unexpected: number[]): number[] => {
  const remaining = new Set(unexpected);
  for (const port of sortedUnique(expected)) {
    const candidates = [...remaining];
    const substitute = candidates.find((candidate) => candidate > port) ?? candidates[0];
    if (substitute !== undefined) remaining.delete(substitute);
  }
  return unexpected.filter((port) => !remaining.has(port));
};

/** The definition with the ports the server really opened in place of the ones it did not, every other value kept. */
export const expectActualPorts = (definition: PresetDefinition, { expected, actual }: PortShift): PresetDefinition => ({
  ...definition,
  ports: definition.ports.flatMap((port) => {
    if (!expected.includes(port)) return [port];
    return port === expected[0] ? actual : [];
  }),
});

/** The same answer the Agent gives when it refuses a start, read from the latest sample. */
export const findPortHolders = (ports: number[], snapshot: Snapshot): PortConflict[] =>
  snapshot.servers.flatMap((server) =>
    server.ports.filter((port) => ports.includes(port)).map((port) => ({ port, pid: server.pid, name: server.name })),
  );

/** `unlisted` holds the conflicts whose process no longer holds the port in the snapshot, usually because it exited meanwhile. */
export const groupByBlocker = (conflicts: PortConflict[], snapshot: Snapshot): { blockers: PortBlocker[]; unlisted: PortConflict[] } => {
  const blockers = new Map<string, PortBlocker>();
  const unlisted: PortConflict[] = [];
  for (const { port, pid, name } of conflicts) {
    const server = snapshot.servers.find((each) => each.pid === pid && each.ports.includes(port));
    if (!server) {
      unlisted.push({ port, pid, name });
      continue;
    }
    // Stopping a Preset stops all of its servers, so they count as one.
    const key = server.preset === null ? `pid:${pid}` : `preset:${server.preset}`;
    const blocker = blockers.get(key);
    blockers.set(key, { server: blocker?.server ?? server, ports: sortedUnique([...(blocker?.ports ?? []), port]) });
  }
  return { blockers: [...blockers.values()], unlisted };
};

export const blockerTitle = ({ server }: PortBlocker): string => server.preset ?? serverLabel(server);

/** Mirrors what the Agent accepts: a Preset, or a Leftover it does not refuse. */
export const isBlockerStoppable = ({ server }: PortBlocker): boolean => server.preset !== null || (server.role === 'leftover' && server.is_stoppable);

export const formatPorts = (ports: number[]): string => ports.join(', ');

const sortedUnique = (ports: number[]): number[] => [...new Set(ports)].sort((left, right) => left - right);
