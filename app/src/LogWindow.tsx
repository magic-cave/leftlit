import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Divider } from '@astryxdesign/core/Divider';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { followLog, unfollowLog } from './agent';
import { stripEscapeCodes } from './escapeCodes.ts';
import type { LogEvent } from './host/LogEvent';
import { useTranslate } from './i18n';
import type { LogLines } from './protocol/LogLines';
import type { ProtocolErrorCode } from './protocol/ProtocolErrorCode';
import { logFailure, reasonFor } from './requestFailure';
import { presetStateLabel, presetTone, StatusDot } from './StatusDot';
import { TitleBar } from './TitleBar';
import { useHost } from './useHosts';
import './LogWindow.css';

// Goal: a scroll this close to the end still counts as following the newest lines.
const BOTTOM_TOLERANCE_PIXELS = 24;
const INITIAL_LINES = 500;
const MAX_LINES = 2000;

type FollowStatus = { kind: 'loading' } | { kind: 'following' } | { kind: 'ended'; detail: string } | { kind: 'failed'; code: ProtocolErrorCode | null };
/** Lines of one run of the Preset; a segment that starts a new run gets a divider above it. */
type LogSegment = { id: number; isNewRun: boolean; lines: string[] };

// Goal: a follow starts only after this window's previous unfollow has been handled, so a late
// unfollow (React's StrictMode remount, a retry) never cancels the stream that replaced it.
let lastUnfollow: Promise<void> = Promise.resolve();

export const LogWindow = ({ hostId, presetName }: { hostId: string; presetName: string }) => {
  const t = useTranslate();
  const view = useHost(hostId)?.view;
  const [attempt, setAttempt] = useState(0);
  const { segments, status } = useLogFollow({ hostId, presetName, attempt });
  const scrollRef = useStickToBottom(segments);
  const snapshot = view?.status === 'connected' ? view.snapshot : undefined;
  const preset = snapshot?.presets.find((each) => each.definition.name === presetName);
  const retry = () => setAttempt((current) => current + 1);

  return (
    <div className="ll-window">
      <TitleBar
        title={presetName}
        meta={
          snapshot &&
          preset && (
            <span className="ll-log-state" data-tone={presetTone(preset, snapshot)}>
              <StatusDot tone={presetTone(preset, snapshot)} />
              {presetStateLabel(t, preset, snapshot)}
            </span>
          )
        }
      />
      <FollowBanner status={status} onRetry={retry} />
      <div ref={scrollRef} className="ll-log-body">
        <LogBody segments={segments} status={status} />
      </div>
    </div>
  );
};

const useLogFollow = ({ hostId, presetName, attempt }: { hostId: string; presetName: string; attempt: number }) => {
  const [segments, setSegments] = useState<LogSegment[]>([]);
  const [status, setStatus] = useState<FollowStatus>({ kind: 'loading' });

  useEffect(() => {
    let isActive = true;
    let nextSegmentId = 0;
    // A fresh follow resends the recent lines, so it starts from an empty view.
    setSegments([]);
    setStatus({ kind: 'loading' });

    const receive = (event: LogEvent) => {
      if (!isActive) return;
      if (event.kind === 'ended') {
        setStatus({ kind: 'ended', detail: event.data.detail });
        return;
      }
      const segmentId = nextSegmentId++;
      const batch = { ...event.data, lines: event.data.lines.map(stripEscapeCodes) };
      setSegments((current) => appendBatch({ segments: current, batch, segmentId }));
      setStatus({ kind: 'following' });
    };

    lastUnfollow
      .then(() => (isActive ? followLog(hostId, presetName, INITIAL_LINES, receive) : undefined))
      .catch((error: unknown) => {
        const { code } = logFailure(`Following the log of Preset ${presetName}`, error);
        if (isActive) setStatus({ kind: 'failed', code });
      });

    return () => {
      isActive = false;
      lastUnfollow = unfollowLog().catch((error: unknown) => console.error('Unfollowing the log failed:', error));
    };
  }, [hostId, presetName, attempt]);

  return { segments, status };
};

/** Keeps the newest line in view while the user is at the bottom, and leaves the scroll alone otherwise. */
const useStickToBottom = (segments: LogSegment[]) => {
  const scrollRef = useRef<HTMLDivElement>(null);
  const isAtBottom = useRef(true);

  useEffect(() => {
    const element = scrollRef.current;
    if (!element) return;
    const track = () => {
      isAtBottom.current = element.scrollHeight - element.scrollTop - element.clientHeight <= BOTTOM_TOLERANCE_PIXELS;
    };
    element.addEventListener('scroll', track, { passive: true });
    return () => element.removeEventListener('scroll', track);
  }, []);

  useLayoutEffect(() => {
    const element = scrollRef.current;
    if (element && isAtBottom.current) element.scrollTop = element.scrollHeight;
  }, [segments]);

  return scrollRef;
};

const FollowBanner = ({ status, onRetry }: { status: FollowStatus; onRetry: () => void }) => {
  const t = useTranslate();
  const retryButton = <Button variant="secondary" size="sm" label={t('retry')} onClick={onRetry} />;
  if (status.kind === 'ended') {
    return (
      <div className="ll-log-banner">
        <Banner status="warning" title={t('logEnded')} description={status.detail} endContent={retryButton} />
      </div>
    );
  }
  if (status.kind === 'failed') {
    return (
      <div className="ll-log-banner">
        <Banner status="error" title={t('logFollowFailed', { reason: reasonFor(t, status.code) })} endContent={retryButton} />
      </div>
    );
  }
  return null;
};

const LogBody = ({ segments, status }: { segments: LogSegment[]; status: FollowStatus }) => {
  const t = useTranslate();
  if (status.kind === 'loading') return <Spinner size="sm" label={t('logLoading')} />;
  if (segments.every((segment) => segment.lines.length === 0)) {
    return status.kind === 'following' ? (
      <Text type="supporting" color="secondary">
        {t('logEmpty')}
      </Text>
    ) : null;
  }
  return (
    // Constraint: log lines keep their indentation and long tokens still wrap; no Astryx prop sets white-space.
    <Stack gap={1} style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
      {segments.map((segment, index) => (
        <Fragment key={segment.id}>
          {segment.isNewRun && index > 0 && <Divider label={t('logNewRun')} />}
          <Text type="code">{segment.lines.join('\n')}</Text>
        </Fragment>
      ))}
    </Stack>
  );
};

const appendBatch = ({ segments, batch, segmentId }: { segments: LogSegment[]; batch: LogLines; segmentId: number }): LogSegment[] => {
  // An empty first batch (the Preset never ran) must not put a divider above its first run.
  const shown = segments.filter((segment) => segment.lines.length > 0);
  const last = shown.at(-1);
  const appended =
    batch.is_new_run || !last
      ? [...shown, { id: segmentId, isNewRun: batch.is_new_run, lines: batch.lines }]
      : [...shown.slice(0, -1), { ...last, lines: [...last.lines, ...batch.lines] }];
  return dropOldestLines(appended, countLines(appended) - MAX_LINES);
};

const countLines = (segments: LogSegment[]) => segments.reduce((total, segment) => total + segment.lines.length, 0);

/** Drops `excess` lines from the start; a run cut at its start loses its divider, which no longer marks where it began. */
const dropOldestLines = (segments: LogSegment[], excess: number): LogSegment[] => {
  const [first, ...rest] = segments;
  if (!first || excess <= 0) return segments;
  if (excess >= first.lines.length) return dropOldestLines(rest, excess - first.lines.length);
  return [{ ...first, isNewRun: false, lines: first.lines.slice(excess) }, ...rest];
};
