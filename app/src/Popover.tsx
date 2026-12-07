import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { Heading } from '@astryxdesign/core/Heading';
import { Item } from '@astryxdesign/core/Item';
import { Layout, LayoutContent, LayoutFooter, LayoutHeader } from '@astryxdesign/core/Layout';
import { List } from '@astryxdesign/core/List';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { quitApp } from './agent';
import { useTranslate } from './i18n';
import { useAgentHello, type AgentStatus } from './useAgentHello';

export const Popover = () => {
  const t = useTranslate();
  const { status, retry } = useAgentHello();

  return (
    <Layout
      header={
        <LayoutHeader hasDivider>
          <Heading level={4}>Leftlit</Heading>
        </LayoutHeader>
      }
      content={
        <LayoutContent isScrollable>
          <List header={t('hostsLabel')} hasDividers>
            <Item
              label={t('hostThisMac')}
              description={<AgentDescription status={status} />}
              endContent={<AgentBadge status={status} onRetry={retry} />}
            />
          </List>
        </LayoutContent>
      }
      footer={
        <LayoutFooter hasDivider>
          <Stack direction="horizontal" hAlign="end">
            <Button variant="ghost" size="sm" label={t('quit')} onClick={() => void quitApp()} />
          </Stack>
        </LayoutFooter>
      }
    />
  );
};

const AgentDescription = ({ status }: { status: AgentStatus }) => {
  const t = useTranslate();
  switch (status.state) {
    case 'connecting':
      return t('agentConnecting');
    case 'connected':
      return t('agentDetail', { version: status.hello.agent_version, os: status.hello.os, arch: status.hello.arch });
    case 'unreachable':
      return t('agentUnreachableDetail', { detail: status.detail });
  }
};

const AgentBadge = ({ status, onRetry }: { status: AgentStatus; onRetry: () => void }) => {
  const t = useTranslate();
  switch (status.state) {
    case 'connecting':
      return <Spinner size="sm" />;
    case 'connected':
      return <Badge variant="success" label={t('agentConnected')} />;
    case 'unreachable':
      return <Button variant="secondary" size="sm" label={t('retry')} onClick={onRetry} />;
  }
};
