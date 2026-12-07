import { Button } from '@astryxdesign/core/Button';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { List } from '@astryxdesign/core/List';
import { Section } from '@astryxdesign/core/Section';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import type { ReactNode } from 'react';
import { refreshHost } from './agent';
import { folderName, formatBytes } from './format';
import type { HostView } from './host/HostView';
import { useLocale, useTranslate } from './i18n';
import type { DuplicateGroup } from './protocol/DuplicateGroup';
import type { Server } from './protocol/Server';
import type { Snapshot } from './protocol/Snapshot';
import { PresetSection } from './PresetSection';
import { ServerRow } from './ServerRow';
import { useSweep } from './SweepDialog';
import type { SweepSelection } from './protocol/SweepSelection';

export const HostSection = ({ view, isShowingAll }: { view: HostView; isShowingAll: boolean }) => {
  const t = useTranslate();
  // Lives above the server list so a running Sweep keeps its sheet when the list changes.
  const { begin: beginSweep, dialog: sweepDialog } = useSweep();
  return (
    <Section padding={3} dividers={['bottom']}>
      <Stack gap={2}>
        <Stack direction="horizontal" gap={2} vAlign="center">
          <Heading level={5}>{t('hostThisMac')}</Heading>
          <HostStatus view={view} />
        </Stack>
        {sweepDialog}
        {view.status === 'connected' && <HostServers snapshot={view.snapshot} isShowingAll={isShowingAll} onSweep={beginSweep} />}
      </Stack>
    </Section>
  );
};

const HostStatus = ({ view }: { view: HostView }) => {
  const t = useTranslate();
  switch (view.status) {
    case 'connecting':
      return <Spinner size="sm" label={t('agentConnecting')} />;
    case 'connected':
      return (
        <Stack gap={0.5}>
          <Text type="supporting" color="secondary">
            {t('agentDetail', { version: view.hello.agent_version, os: view.hello.os, arch: view.hello.arch })}
          </Text>
          {view.snapshot.sampling_error && (
            <Stack direction="horizontal" gap={1} vAlign="center">
              <Icon icon="warning" color="warning" size="xsm" />
              <Text type="supporting" color="secondary" maxLines={2} hasTruncateTooltip>
                {t('samplingFailed', { detail: view.snapshot.sampling_error })}
              </Text>
            </Stack>
          )}
        </Stack>
      );
    case 'unreachable':
      return (
        <Stack direction="horizontal" gap={2} vAlign="center">
          <Text type="supporting" color="secondary" maxLines={2} hasTruncateTooltip>
            {t('agentUnreachableDetail', { detail: view.detail })}
          </Text>
          <Button variant="secondary" size="sm" label={t('retry')} onClick={() => void refreshHost()} />
        </Stack>
      );
  }
};

const byMemoryDescending = (left: Server, right: Server) => right.memory_bytes - left.memory_bytes;

const HostServers = ({
  snapshot,
  isShowingAll,
  onSweep,
}: {
  snapshot: Snapshot;
  isShowingAll: boolean;
  onSweep: (selection: SweepSelection) => void;
}) => {
  const t = useTranslate();
  const serverByPid = new Map(snapshot.servers.map((server) => [server.pid, server]));
  const groupedPids = new Set(snapshot.duplicate_groups.flatMap((group) => group.pids));
  const loneLeftovers = snapshot.servers
    .filter((server) => server.role === 'leftover' && !groupedPids.has(server.pid))
    .sort(byMemoryDescending);
  const hidden = snapshot.servers.filter((server) => server.role === 'hidden').sort(byMemoryDescending);
  const newestStart = (group: DuplicateGroup) => Math.max(...group.pids.map((pid) => serverByPid.get(pid)?.started_at ?? 0));
  const groups = [...snapshot.duplicate_groups].sort((left, right) => newestStart(right) - newestStart(left));
  const row = (server: Server) => (
    <ServerRow key={server.pid} server={server} home={snapshot.home} sampledAtMs={snapshot.sampled_at_ms} />
  );

  const presetSection = (snapshot.presets.length > 0 || snapshot.preset_config_error) && (
    <PresetSection presets={snapshot.presets} configError={snapshot.preset_config_error} home={snapshot.home} />
  );

  if (snapshot.summary.server_count === 0 && !isShowingAll) {
    return (
      <Stack gap={2}>
        {presetSection}
        <Text type="supporting" color="secondary">
          {t('noServers')}
        </Text>
      </Stack>
    );
  }
  return (
    <Stack gap={2}>
      {groups.length > 0 && (
        <Button variant="primary" label={t('sweepKeepNewestAll')} onClick={() => onSweep({ kind: 'keep_newest', cwd: null })} />
      )}
      {presetSection}
      {groups.map((group) => (
        <DuplicateGroupBlock key={group.cwd} group={group} onSweep={onSweep}>
          {group.pids.flatMap((pid) => {
            const server = serverByPid.get(pid);
            return server ? [row(server)] : [];
          })}
        </DuplicateGroupBlock>
      ))}
      {loneLeftovers.length > 0 && (
        <List header={t('leftoverServers')} density="compact" hasDividers>
          {loneLeftovers.map(row)}
        </List>
      )}
      {isShowingAll && hidden.length > 0 && (
        <List header={t('hiddenListeners')} density="compact" hasDividers>
          {hidden.map(row)}
        </List>
      )}
    </Stack>
  );
};

const DuplicateGroupBlock = ({
  group,
  onSweep,
  children,
}: {
  group: DuplicateGroup;
  onSweep: (selection: SweepSelection) => void;
  children: ReactNode;
}) => {
  const t = useTranslate();
  const locale = useLocale();
  return (
    <Section variant="muted" padding={2} style={{ borderRadius: 'var(--radius-container)', borderInlineStart: '3px solid var(--color-warning)' }}>
      <Stack gap={1}>
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Icon icon="warning" color="warning" size="sm" />
          <Text weight="semibold">{t('duplicateGroupTitle', { project: folderName(group.cwd), count: group.pids.length })}</Text>
          <Text type="supporting" color="secondary">
            {t('duplicateGroupWaste', { memory: formatBytes(locale, group.redundant_memory_bytes) })}
          </Text>
        </Stack>
        <Stack direction="horizontal" hAlign="end">
          <Button variant="secondary" size="sm" label={t('sweepKeepNewest')} onClick={() => onSweep({ kind: 'keep_newest', cwd: group.cwd })} />
        </Stack>
        <List density="compact" hasDividers>
          {children}
        </List>
      </Stack>
    </Section>
  );
};
