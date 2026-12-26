import type { Locale, Translate } from './i18n';
import type { Server } from './protocol/Server';

const MILLISECONDS_PER_SECOND = 1000;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;
const SECONDS_PER_DAY = 86400;
const BYTES_PER_MEGABYTE = 1024 * 1024;
const MEGABYTES_PER_GIGABYTE = 1024;

export const formatBytes = (locale: Locale, bytes: number): string => {
  const megabytes = bytes / BYTES_PER_MEGABYTE;
  const [value, unit] = megabytes >= MEGABYTES_PER_GIGABYTE ? [megabytes / MEGABYTES_PER_GIGABYTE, 'gigabyte'] : [megabytes, 'megabyte'];
  return new Intl.NumberFormat(locale, {
    style: 'unit',
    unit,
    maximumFractionDigits: value < 10 ? 1 : 0,
  }).format(value);
};

export const formatUptime = (t: Translate, seconds: number): string => {
  const days = Math.floor(seconds / SECONDS_PER_DAY);
  const hours = Math.floor((seconds % SECONDS_PER_DAY) / SECONDS_PER_HOUR);
  const minutes = Math.floor((seconds % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE);
  if (days > 0) return t('uptimeDays', { days, hours });
  if (hours > 0) return t('uptimeHours', { hours, minutes });
  if (minutes > 0) return t('uptimeMinutes', { minutes });
  return t('uptimeUnderMinute');
};

/** The largest unit alone, such as `2 days`: enough to judge by, and short. */
const largestUnit = (seconds: number): { value: number; unit: 'day' | 'hour' | 'minute' | 'second' } => {
  if (seconds >= SECONDS_PER_DAY) return { value: Math.floor(seconds / SECONDS_PER_DAY), unit: 'day' };
  if (seconds >= SECONDS_PER_HOUR) return { value: Math.floor(seconds / SECONDS_PER_HOUR), unit: 'hour' };
  if (seconds >= SECONDS_PER_MINUTE) return { value: Math.floor(seconds / SECONDS_PER_MINUTE), unit: 'minute' };
  return { value: Math.floor(seconds), unit: 'second' };
};

export const formatDuration = (locale: Locale, seconds: number): string => {
  const { value, unit } = largestUnit(seconds);
  return new Intl.NumberFormat(locale, { style: 'unit', unit, unitDisplay: 'short' }).format(value);
};

export const formatAgo = (locale: Locale, seconds: number): string => {
  const { value, unit } = largestUnit(seconds);
  return new Intl.RelativeTimeFormat(locale, { style: 'short' }).format(-value, unit);
};

/** How long the server has run when the snapshot was sampled. */
export const uptimeSeconds = (server: Server, sampledAtMs: number): number =>
  Math.max(0, sampledAtMs / MILLISECONDS_PER_SECOND - server.started_at);

/** The time alone when it was today, the date and time otherwise. */
export const formatLastSeen = (locale: Locale, epochMs: number): string => {
  const seen = new Date(epochMs);
  const isToday = seen.toDateString() === new Date().toDateString();
  return new Intl.DateTimeFormat(locale, isToday ? { timeStyle: 'short' } : { dateStyle: 'short', timeStyle: 'short' }).format(seen);
};

/** `/Users/me/dev/web` → `~/dev/web`, so the project reads at a glance. */
export const shortenPath = (path: string, home: string): string =>
  home && (path === home || path.startsWith(`${home}/`)) ? `~${path.slice(home.length)}` : path;

export const folderName = (path: string): string => path.split('/').filter(Boolean).pop() ?? path;

/**
 * The repository and the folder inside it, such as `leftlit / app`. Outside a repository, the working folder's name,
 * or the process name for an app or service running from `/`.
 */
export const serverTitle = (server: Server): string => {
  if (server.project) return [server.project.repository, server.project.path].filter(Boolean).join(' / ');
  const folder = server.cwd ? folderName(server.cwd) : '';
  return folder && folder !== '/' ? folder : server.name;
};

/** The title for a narrow row: only the last folder, so the branch beside it stays readable. */
export const serverShortTitle = (server: Server): string => {
  if (!server.project?.path) return serverTitle(server);
  return `${server.project.repository} / ${folderName(server.project.path)}`;
};

/** The branch to show beside the title: only where it tells checkouts of one repository apart. */
export const serverBranch = (server: Server): string | null => {
  const { project } = server;
  return project && (project.is_worktree || !project.is_default_branch) ? project.branch : null;
};

/** The title and that branch in one text, for a sentence that names the server away from its row. */
export const serverLabel = (server: Server): string => [serverTitle(server), serverBranch(server)].filter(Boolean).join(' · ');
