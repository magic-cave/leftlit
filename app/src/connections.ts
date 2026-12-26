import { formatAgo, formatDuration } from './format.ts';
import type { Locale, Translate } from './i18n';
import type { Server } from './protocol/Server';

const MILLISECONDS_PER_SECOND = 1000;
/** Goal: a server the Agent has only just met is never called unused. */
const MIN_WATCHED_SECONDS = 10 * 60;

export type ConnectionRecord = Pick<Server, 'connection_count' | 'last_connected_at_ms' | 'watched_since_ms'>;

type ConnectionState =
  | { kind: 'open'; count: number }
  | { kind: 'ended'; idleSeconds: number }
  | { kind: 'none'; watchedSeconds: number }
  /** Watched too briefly to say that nobody connects. */
  | { kind: 'watching' };

const secondsBetween = (startMs: number, endMs: number) => Math.max(0, endMs - startMs) / MILLISECONDS_PER_SECOND;

const connectionState = (record: ConnectionRecord, sampledAtMs: number): ConnectionState => {
  if (record.connection_count > 0) return { kind: 'open', count: record.connection_count };
  if (record.last_connected_at_ms !== null) return { kind: 'ended', idleSeconds: secondsBetween(record.last_connected_at_ms, sampledAtMs) };
  const watchedSeconds = secondsBetween(record.watched_since_ms, sampledAtMs);
  return watchedSeconds < MIN_WATCHED_SECONDS ? { kind: 'watching' } : { kind: 'none', watchedSeconds };
};

export const connectionText = (t: Translate, locale: Locale, record: ConnectionRecord, sampledAtMs: number): string => {
  const state = connectionState(record, sampledAtMs);
  switch (state.kind) {
    case 'open':
      return t('connectionsOpen', { count: state.count });
    case 'ended':
      return t('connectionsLastSeen', { time: formatAgo(locale, state.idleSeconds) });
    case 'none':
      return t('connectionsNone', { duration: formatDuration(locale, state.watchedSeconds) });
    case 'watching':
      return t('connectionsWatching');
  }
};

/** The same for a narrow column whose header already says what it counts. */
export const connectionCellText = (t: Translate, locale: Locale, record: ConnectionRecord, sampledAtMs: number): string => {
  const state = connectionState(record, sampledAtMs);
  switch (state.kind) {
    case 'open':
      return String(state.count);
    case 'ended':
      return formatAgo(locale, state.idleSeconds);
    case 'none':
      return t('connectionsCellNone', { duration: formatDuration(locale, state.watchedSeconds) });
    case 'watching':
      return '–';
  }
};

/** Orders servers from the longest without a connection (below 0) to the most connected (above 0). */
export const connectionRank = (record: ConnectionRecord, sampledAtMs: number): number =>
  record.connection_count > 0 ? record.connection_count : -secondsBetween(record.last_connected_at_ms ?? record.watched_since_ms, sampledAtMs);

/** The servers of one Preset as one record; `null` without any. Watched only as long as the one met last. */
export const mergeConnections = (records: ConnectionRecord[]): ConnectionRecord | null => {
  if (records.length === 0) return null;
  const lastSeen = records.flatMap((record) => record.last_connected_at_ms ?? []);
  return {
    connection_count: records.reduce((total, record) => total + record.connection_count, 0),
    last_connected_at_ms: lastSeen.length > 0 ? Math.max(...lastSeen) : null,
    watched_since_ms: Math.max(...records.map((record) => record.watched_since_ms)),
  };
};
