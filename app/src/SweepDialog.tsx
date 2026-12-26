import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Item } from '@astryxdesign/core/Item';
import { List } from '@astryxdesign/core/List';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useRef, useState, type ReactNode } from 'react';
import './shared.css';
import { planSweep, sweep } from './agent';
import { connectionText } from './connections.ts';
import { formatBytes, formatUptime, serverBranch, serverLabel, serverTitle, uptimeSeconds } from './format';
import { useLocale, useTranslate } from './i18n';
import type { Server } from './protocol/Server';
import type { SweepResult } from './protocol/SweepResult';
import type { SweepSelection } from './protocol/SweepSelection';
import { describeFailure, reasonFor } from './requestFailure';
import { chosenPlans, countConnectedTargets, initialChoice, targetKey, withChoice, type HostPlan } from './sweepChoice.ts';

/** One Host's part of a Sweep: what to plan there, and the name its targets are listed under. */
export type HostSweep = { hostId: string; hostName: string; selection: SweepSelection };
type HostOutcome = HostPlan & { result: SweepResult };
/** A Host whose part could not be planned or run; the other Hosts go on without it. */
type HostFailure = { hostName: string; reason: string };

type Phase =
  | { kind: 'closed' }
  | { kind: 'planning' }
  | { kind: 'confirm' | 'running'; plans: HostPlan[]; checkedKeys: ReadonlySet<string>; skipped: HostFailure[] }
  | { kind: 'done'; outcomes: HostOutcome[]; hostFailures: HostFailure[] }
  | { kind: 'failed'; reason: string };

/** Splits settled per-Host requests into what came back and which Hosts failed, logging why. */
const partition = <T,>(
  settled: PromiseSettledResult<T>[],
  hostNames: string[],
  describe: (error: unknown) => string,
): { values: T[]; failures: HostFailure[] } => {
  const values: T[] = [];
  const failures: HostFailure[] = [];
  settled.forEach((each, index) => {
    if (each.status === 'fulfilled') values.push(each.value);
    else failures.push({ hostName: hostNames[index] ?? '', reason: describe(each.reason) });
  });
  return { values, failures };
};

const DIALOG_WIDTH = 360;
// Goal: a long repository path never cuts off the PID that ends the label.
const SWEEP_LABEL_LINES = 2;

const totalTargets = (plans: HostPlan[]) => plans.reduce((total, { plan }) => total + plan.targets.length, 0);
const totalFreed = (plans: HostPlan[]) => plans.reduce((total, { plan }) => total + plan.freed_memory_bytes, 0);

/**
 * A Sweep in three steps: plan on every Host involved, confirm in one sheet, then the outcome;
 * cancelling stops nothing. `onSwept` runs once a confirmed Sweep has finished.
 */
export const useSweep = ({ onSwept }: { onSwept?: () => void } = {}): { begin: (sweeps: HostSweep[]) => void; dialog: ReactNode } => {
  const t = useTranslate();
  const [phase, setPhase] = useState<Phase>({ kind: 'closed' });
  // Goal: a plan that arrives after the sheet was closed, or after a newer request, is ignored.
  const latestRequest = useRef(0);

  const begin = (sweeps: HostSweep[]) => {
    const request = ++latestRequest.current;
    const isCurrent = () => request === latestRequest.current;
    setPhase({ kind: 'planning' });
    void Promise.allSettled(
      sweeps.map(async ({ hostId, hostName, selection }) => ({ hostId, hostName, plan: await planSweep(hostId, selection) })),
    ).then((settled) => {
      const { values: plans, failures } = partition(
        settled,
        sweeps.map((each) => each.hostName),
        (error) => describeFailure(t, 'Planning a Sweep', error),
      );
      if (!isCurrent()) return;
      const [onlyFailure] = failures;
      if (plans.length === 0 && onlyFailure) setPhase({ kind: 'failed', reason: onlyFailure.reason });
      else {
        const plansWithTargets = plans.filter(({ plan }) => plan.targets.length > 0);
        setPhase({ kind: 'confirm', plans: plansWithTargets, checkedKeys: initialChoice(plansWithTargets), skipped: failures });
      }
    });
  };

  const toggleTarget = (key: string, isChecked: boolean) =>
    setPhase((current) => (current.kind === 'confirm' ? { ...current, checkedKeys: withChoice(current.checkedKeys, key, isChecked) } : current));

  const confirm = (plans: HostPlan[], checkedKeys: ReadonlySet<string>, skipped: HostFailure[]) => {
    const request = ++latestRequest.current;
    const chosen = chosenPlans(plans, checkedKeys);
    setPhase({ kind: 'running', plans, checkedKeys, skipped });
    void Promise.allSettled(
      chosen.map(async (hostPlan) => {
        const targets = hostPlan.plan.targets.map((server) => ({ pid: server.pid, started_at: server.started_at }));
        return { ...hostPlan, result: await sweep(hostPlan.hostId, targets) };
      }),
    ).then((settled) => {
      const { values: outcomes, failures } = partition(
        settled,
        chosen.map((each) => each.hostName),
        (error) => describeFailure(t, 'Sweeping', error),
      );
      for (const { hostName, result } of outcomes) {
        for (const failure of result.failed) console.error(`Sweeping PID ${failure.pid} on ${hostName} failed:`, failure.error);
      }
      if (outcomes.length > 0) onSwept?.();
      if (request === latestRequest.current) setPhase({ kind: 'done', outcomes, hostFailures: [...skipped, ...failures] });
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
      // The other phases are named by their DialogHeader.
      aria-label={phase.kind === 'planning' ? t('sweepPlanning') : undefined}
    >
      <SweepSheet phase={phase} onToggleTarget={toggleTarget} onConfirm={confirm} onClose={close} />
    </Dialog>
  );
  return { begin, dialog };
};

const SweepSheet = ({
  phase,
  onToggleTarget,
  onConfirm,
  onClose,
}: {
  phase: Phase;
  onToggleTarget: (key: string, isChecked: boolean) => void;
  onConfirm: (plans: HostPlan[], checkedKeys: ReadonlySet<string>, skipped: HostFailure[]) => void;
  onClose: () => void;
}) => {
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
      const { plans, checkedKeys, skipped } = phase;
      const isRunning = phase.kind === 'running';
      const skippedBanner = skipped.length > 0 && <HostFailureList title={t('sweepHostsSkipped')} failures={skipped} />;
      if (plans.length === 0) {
        return (
          <Stack gap={2}>
            <DialogHeader title={t('sweepNothing')} onOpenChange={onClose} />
            {skippedBanner}
            <Button label={t('close')} onClick={onClose} />
          </Stack>
        );
      }
      const chosen = chosenPlans(plans, checkedKeys);
      const count = totalTargets(chosen);
      const connectedCount = countConnectedTargets(plans);
      return (
        <Stack gap={2}>
          <DialogHeader
            title={count === 0 ? t('sweepChooseTitle') : t('sweepConfirmTitle', { count })}
            subtitle={t('sweepFreed', { memory: formatBytes(locale, totalFreed(chosen)) })}
          />
          {skippedBanner}
          {connectedCount > 0 && <Text type="supporting">{t('sweepConnectedUnchecked', { count: connectedCount })}</Text>}
          <div className="ll-sweep-targets">
            {plans.map(({ hostId, hostName, plan }) => (
              <List key={hostId} header={plans.length > 1 ? hostName : undefined} density="compact" hasDividers>
                {plan.targets.map((server) => {
                  const key = targetKey(hostId, server);
                  return (
                    <SweepTarget
                      key={key}
                      server={server}
                      sampledAtMs={plan.sampled_at_ms}
                      isChecked={checkedKeys.has(key)}
                      isDisabled={isRunning}
                      onToggle={(isChecked) => onToggleTarget(key, isChecked)}
                    />
                  );
                })}
              </List>
            ))}
          </div>
          <Stack direction="horizontal" gap={1} hAlign="end">
            <Button variant="secondary" label={t('cancel')} isDisabled={isRunning} onClick={onClose} />
            <Button
              variant="destructive"
              label={t('sweepConfirm', { count })}
              isDisabled={count === 0}
              isLoading={isRunning}
              onClick={() => onConfirm(plans, checkedKeys, skipped)}
            />
          </Stack>
        </Stack>
      );
    }
    case 'done': {
      const { outcomes, hostFailures } = phase;
      const stopped = outcomes.reduce((total, { result }) => total + result.stopped.length, 0);
      const failed = outcomes.flatMap(({ hostName, plan, result }) => {
        const byPid = new Map(plan.targets.map((server) => [server.pid, server]));
        return result.failed.map((failure) => ({ hostName, failure, server: byPid.get(failure.pid) }));
      });
      const freed = outcomes.reduce((total, { plan, result }) => {
        const byPid = new Map(plan.targets.map((server) => [server.pid, server]));
        return total + result.stopped.reduce((sum, each) => sum + (byPid.get(each.pid)?.memory_bytes ?? 0), 0);
      }, 0);
      return (
        <Stack gap={2}>
          <DialogHeader
            title={t('sweepDone', { stopped, failed: failed.length })}
            subtitle={failed.length === 0 && hostFailures.length === 0 ? t('sweepFreed', { memory: formatBytes(locale, freed) }) : undefined}
            onOpenChange={onClose}
          />
          {hostFailures.length > 0 && <HostFailureList title={t('sweepHostsFailed')} failures={hostFailures} />}
          {failed.length > 0 && (
            <List header={t('sweepFailedList')} density="compact" hasDividers>
              {failed.map(({ hostName, failure, server }) => (
                <Item
                  key={`${hostName}:${failure.pid}`}
                  label={t('sweepTarget', { project: server ? serverLabel(server) : failure.pid, pid: failure.pid })}
                  labelLines={SWEEP_LABEL_LINES}
                  description={outcomes.length > 1 ? `${hostName} · ${reasonFor(t, failure.error.code)}` : reasonFor(t, failure.error.code)}
                />
              ))}
            </List>
          )}
          <Button label={t('close')} onClick={onClose} />
        </Stack>
      );
    }
  }
};

const SweepTarget = ({
  server,
  sampledAtMs,
  isChecked,
  isDisabled,
  onToggle,
}: {
  server: Server;
  sampledAtMs: number;
  isChecked: boolean;
  isDisabled: boolean;
  onToggle: (isChecked: boolean) => void;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  const checkbox = useRef<HTMLInputElement>(null);
  const label = t('sweepTarget', { project: serverTitle(server), pid: server.pid });
  return (
    <Item
      label={label}
      labelLines={SWEEP_LABEL_LINES}
      interactiveRef={checkbox}
      startContent={<CheckboxInput ref={checkbox} size="sm" label={label} isLabelHidden value={isChecked} isDisabled={isDisabled} onChange={onToggle} />}
      description={<TargetDetail server={server} sampledAtMs={sampledAtMs} />}
      endContent={<Text type="supporting">{formatBytes(locale, server.memory_bytes)}</Text>}
    />
  );
};

/** Tells apart targets of the same name: the members of one Duplicate group, or one folder in several worktrees. */
const TargetDetail = ({ server, sampledAtMs }: { server: Server; sampledAtMs: number }) => {
  const t = useTranslate();
  const locale = useLocale();
  const isConnected = server.connection_count > 0;
  const ports = server.ports.map((port) => `:${port}`).join(' ');
  const facts = [
    serverBranch(server),
    ports,
    formatUptime(t, uptimeSeconds(server, sampledAtMs)),
    !isConnected && connectionText(t, locale, server, sampledAtMs),
  ]
    .filter(Boolean)
    .join(' · ');
  return (
    <>
      {isConnected && <span className="ll-sweep-connected ll-num">{t('sweepConnected', { count: server.connection_count })}</span>}
      <span className="ll-sweep-facts ll-num">{facts}</span>
      <span className="ll-sweep-command ll-mono" title={server.command_line}>
        {server.command_line}
      </span>
    </>
  );
};

const HostFailureList = ({ title, failures }: { title: string; failures: HostFailure[] }) => {
  const t = useTranslate();
  return (
    <Banner
      status="warning"
      title={title}
      description={failures.map((failure) => t('sweepHostFailure', { host: failure.hostName, reason: failure.reason })).join('\n')}
    />
  );
};
