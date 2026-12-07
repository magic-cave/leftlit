import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Item } from '@astryxdesign/core/Item';
import { List } from '@astryxdesign/core/List';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useRef, useState, type ReactNode } from 'react';
import { planSweep, sweep } from './agent';
import { folderName, formatBytes } from './format';
import { useLocale, useTranslate } from './i18n';
import type { Server } from './protocol/Server';
import type { SweepPlan } from './protocol/SweepPlan';
import type { SweepResult } from './protocol/SweepResult';
import type { SweepSelection } from './protocol/SweepSelection';
import { describeFailure, reasonFor } from './requestFailure';

type Phase =
  | { kind: 'closed' }
  | { kind: 'planning' }
  | { kind: 'confirm'; plan: SweepPlan }
  | { kind: 'running'; plan: SweepPlan }
  | { kind: 'done'; plan: SweepPlan; result: SweepResult }
  | { kind: 'failed'; reason: string };

const DIALOG_WIDTH = 360;

const serverTitle = (server: Server) => (server.cwd ? folderName(server.cwd) : server.name);

/**
 * A Sweep in three steps: plan, confirm in a sheet, then the outcome; cancelling stops nothing.
 * `onSwept` runs once a confirmed Sweep has finished.
 */
export const useSweep = ({ onSwept }: { onSwept?: () => void } = {}): { begin: (selection: SweepSelection) => void; dialog: ReactNode } => {
  const t = useTranslate();
  const [phase, setPhase] = useState<Phase>({ kind: 'closed' });
  // Goal: a plan that arrives after the sheet was closed, or after a newer request, is ignored.
  const latestRequest = useRef(0);

  const begin = (selection: SweepSelection) => {
    const request = ++latestRequest.current;
    const isCurrent = () => request === latestRequest.current;
    setPhase({ kind: 'planning' });
    planSweep(selection)
      .then((plan) => {
        if (isCurrent()) setPhase({ kind: 'confirm', plan });
      })
      .catch((error: unknown) => {
        const reason = describeFailure(t, 'Planning a Sweep', error);
        if (isCurrent()) setPhase({ kind: 'failed', reason });
      });
  };

  const confirm = (plan: SweepPlan) => {
    const request = ++latestRequest.current;
    setPhase({ kind: 'running', plan });
    sweep(plan.targets.map((server) => ({ pid: server.pid, started_at: server.started_at })))
      .then((result) => {
        for (const failure of result.failed) console.error(`Sweeping PID ${failure.pid} failed:`, failure.error);
        onSwept?.();
        if (request === latestRequest.current) setPhase({ kind: 'done', plan, result });
      })
      .catch((error: unknown) => {
        const reason = describeFailure(t, 'Sweeping', error);
        if (request === latestRequest.current) setPhase({ kind: 'failed', reason });
      });
  };

  const close = () => {
    latestRequest.current += 1;
    setPhase({ kind: 'closed' });
  };
  const dialog = (
    <Dialog
      isOpen={phase.kind !== 'closed'}
      onOpenChange={(isOpen) => {
        if (!isOpen && phase.kind !== 'running') close();
      }}
      width={DIALOG_WIDTH}
      purpose={phase.kind === 'running' ? 'required' : 'info'}
      padding={3}
    >
      <SweepSheet phase={phase} onConfirm={confirm} onClose={close} />
    </Dialog>
  );
  return { begin, dialog };
};

const SweepSheet = ({ phase, onConfirm, onClose }: { phase: Phase; onConfirm: (plan: SweepPlan) => void; onClose: () => void }) => {
  const t = useTranslate();
  const locale = useLocale();
  switch (phase.kind) {
    case 'closed':
      return null;
    case 'planning':
      return <Spinner label={t('sweepPlanning')} />;
    case 'failed':
      return (
        <Stack gap={2}>
          <DialogHeader title={t('sweepFailedTitle')} subtitle={phase.reason} onOpenChange={onClose} />
          <Button label={t('close')} onClick={onClose} />
        </Stack>
      );
    case 'confirm':
    case 'running': {
      const { plan } = phase;
      const isRunning = phase.kind === 'running';
      if (plan.targets.length === 0) {
        return (
          <Stack gap={2}>
            <DialogHeader title={t('sweepNothing')} onOpenChange={onClose} />
            <Button label={t('close')} onClick={onClose} />
          </Stack>
        );
      }
      return (
        <Stack gap={2}>
          <DialogHeader
            title={t('sweepConfirmTitle', { count: plan.targets.length })}
            subtitle={t('sweepFreed', { memory: formatBytes(locale, plan.freed_memory_bytes) })}
          />
          <List density="compact" hasDividers>
            {plan.targets.map((server) => (
              <Item
                key={server.pid}
                label={t('sweepTarget', { project: serverTitle(server), pid: server.pid })}
                description={server.ports.map((port) => `:${port}`).join(' ')}
                endContent={<Text type="supporting">{formatBytes(locale, server.memory_bytes)}</Text>}
              />
            ))}
          </List>
          <Stack direction="horizontal" gap={1} hAlign="end">
            <Button variant="secondary" label={t('cancel')} isDisabled={isRunning} onClick={onClose} />
            <Button variant="destructive" label={t('sweepConfirm', { count: plan.targets.length })} isLoading={isRunning} onClick={() => onConfirm(plan)} />
          </Stack>
        </Stack>
      );
    }
    case 'done': {
      const { plan, result } = phase;
      const byPid = new Map(plan.targets.map((server) => [server.pid, server]));
      return (
        <Stack gap={2}>
          <DialogHeader
            title={t('sweepDone', { stopped: result.stopped.length, failed: result.failed.length })}
            subtitle={
              result.failed.length === 0
                ? t('sweepFreed', {
                    memory: formatBytes(
                      locale,
                      result.stopped.reduce((total, stopped) => total + (byPid.get(stopped.pid)?.memory_bytes ?? 0), 0),
                    ),
                  })
                : undefined
            }
            onOpenChange={onClose}
          />
          {result.failed.length > 0 && (
            <List header={t('sweepFailedList')} density="compact" hasDividers>
              {result.failed.map((failure) => {
                const server = byPid.get(failure.pid);
                return (
                  <Item
                    key={failure.pid}
                    label={t('sweepTarget', { project: server ? serverTitle(server) : failure.pid, pid: failure.pid })}
                    description={reasonFor(t, failure.error.code)}
                  />
                );
              })}
            </List>
          )}
          <Button label={t('close')} onClick={onClose} />
        </Stack>
      );
    }
  }
};
