import type { HostEntry } from './host/HostEntry';
import type { PresetState } from './protocol/PresetState';
import type { PresetView } from './protocol/PresetView';
import type { Snapshot } from './protocol/Snapshot';

/** What the popover remembers of one Preset's row from sample to sample. */
export type PresetRow = {
  isOpen: boolean;
  isFailed: boolean;
  /** The sample `isFailed` was read from. */
  sampledAtMs: number;
  /** Whether a start the user asked for from this row is still unanswered. */
  isStarting: boolean;
  /** How many runs the user started from this row, which tells the log of one failed run from the next. */
  startCount: number;
};

/** By Host id, then by Preset name. */
export type PresetRows = Record<string, Record<string, PresetRow>>;

/** A run that ended on its own with anything but 0; `null` is a run that was forced to end. */
export const hasFailed = (state: PresetState): boolean => state.state === 'exited' && state.code !== 0;

/** Opens the row of each Preset that failed since the last sample. A Host that is not connected keeps its rows as they were. */
export const observePresets = (rows: PresetRows, hosts: HostEntry[]): PresetRows =>
  Object.fromEntries(hosts.map(({ id, view }) => [id, view.status === 'connected' ? observeSnapshot(rows[id] ?? {}, view.snapshot) : (rows[id] ?? {})]));

const observeSnapshot = (rows: Record<string, PresetRow>, snapshot: Snapshot): Record<string, PresetRow> =>
  Object.fromEntries(
    snapshot.presets.map((preset) => [preset.definition.name, observePreset(rows[preset.definition.name], preset, snapshot.sampled_at_ms)]),
  );

const observePreset = (row: PresetRow | undefined, preset: PresetView, sampledAtMs: number): PresetRow => {
  const isFailed = hasFailed(preset.state);
  // A failure from before the app looked is old news, so its row stays closed.
  if (!row) return { isOpen: false, isFailed, sampledAtMs, isStarting: false, startCount: 0 };
  // A Host view is also sent again with the sample it had, which after a start still shows the run before it.
  if (row.sampledAtMs === sampledAtMs) return row;
  const isNewFailure = isFailed && !row.isFailed && !row.isStarting;
  return { ...row, isOpen: row.isOpen || isNewFailure, isFailed, sampledAtMs };
};

export const beginStart = (row: PresetRow): PresetRow => ({ ...row, isStarting: true });

/** `isStarted` is false when the start was refused or failed, which leaves the last run's failure in place. */
export const finishStart = (row: PresetRow, isStarted: boolean): PresetRow => {
  if (!isStarted) return { ...row, isStarting: false };
  // Constraint: a sample that arrived before the answer may have been taken before the start, and nothing in it tells which
  // run failed. The Agent answers only after a sample of the new run, so the next one says whether that run failed too.
  return { ...row, isFailed: false, isStarting: false, startCount: row.startCount + 1 };
};

/** Nothing of the last run's failure shows once a new start is under way. */
export const isFailureShown = (row: PresetRow): boolean => row.isFailed && !row.isStarting;
