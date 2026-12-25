import { serverTitle, shortenPath } from './format.ts';
import type { PresetDraft } from './host/PresetDraft';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';

const FALLBACK_NAME = 'server';
// Constraint: the opposite of the characters the Agent allows in a Preset name.
const DISALLOWED_IN_NAME = /[^A-Za-z0-9._-]+/g;
const NAME_EDGES = /^[-.]+|-+$/g;
const FIRST_SUFFIX = 2;

export const emptyDraft = (hostId: string): PresetDraft => ({
  host_id: hostId,
  definition: { name: '', command: '', cwd: '', ports: [], env: {} },
  leftover: null,
});

/** What a running server tells about the Preset that would start it. The command is the one the system ran, not always the one the user typed. */
export const draftFromServer = (hostId: string, server: Server, snapshot: Snapshot): PresetDraft => ({
  host_id: hostId,
  definition: {
    name: suggestPresetName(server, snapshot),
    command: server.command_line,
    cwd: server.cwd ? shortenPath(server.cwd, snapshot.home) : '',
    ports: server.ports,
    env: {},
  },
  leftover: server.role === 'leftover' && server.is_stoppable ? { pid: server.pid, started_at: server.started_at } : null,
});

/** The server's title in the letters a Preset name allows, numbered when a Preset or a run left from a removed one has it already. */
const suggestPresetName = (server: Server, snapshot: Snapshot): string => {
  const base = [serverTitle(server), server.name].map(toPresetName).find(Boolean) ?? FALLBACK_NAME;
  const takenNames = new Set(snapshot.presets.map((preset) => preset.definition.name));
  let name = base;
  for (let suffix = FIRST_SUFFIX; takenNames.has(name); suffix += 1) name = `${base}-${suffix}`;
  return name;
};

const toPresetName = (text: string): string => text.replace(DISALLOWED_IN_NAME, '-').replace(NAME_EDGES, '');
