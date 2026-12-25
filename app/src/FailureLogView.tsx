import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { readLogTail } from './agent';
import { useScopedHost } from './hostScope';
import { useTranslate } from './i18n';
import { failureLogNote, failureLogText, toFailureLog, type FailureLog } from './presetFailure.ts';
import { logFailure } from './requestFailure';

const FAILURE_LOG_LINES = 40;

/** Reads the end of the Preset's log each time `isShown` turns true, and again when `startCount` says that another run failed. */
export const useFailureLog = ({ name, isShown, startCount }: { name: string; isShown: boolean; startCount: number }): FailureLog => {
  const { id: hostId } = useScopedHost();
  const [log, setLog] = useState<FailureLog>({ kind: 'loading' });

  useEffect(() => {
    if (!isShown) return;
    let isActive = true;
    setLog({ kind: 'loading' });
    readLogTail(hostId, name, FAILURE_LOG_LINES)
      .then((lines) => {
        if (isActive) setLog(toFailureLog(lines));
      })
      .catch((error: unknown) => {
        const { code } = logFailure(`Reading the log of Preset ${name}`, error);
        if (isActive) setLog({ kind: 'unreadable', code });
      });
    return () => {
      isActive = false;
    };
  }, [hostId, name, isShown, startCount]);

  return log;
};

/** The last lines in a box that scrolls on its own and starts at its end, where the reason usually is. */
export const FailureLogView = ({ name, log }: { name: string; log: FailureLog }) => {
  const t = useTranslate();
  const boxRef = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const box = boxRef.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [log]);

  if (failureLogNote(t, log) !== null) return <div className="ll-detail-note">{failureLogText(t, log)}</div>;
  return (
    <div ref={boxRef} className="ll-failure-log" role="region" aria-label={t('presetFailureLog', { name })} tabIndex={0}>
      {failureLogText(t, log)}
    </div>
  );
};
