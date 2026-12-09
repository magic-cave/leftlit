import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { refreshHost } from './agent';
import type { HostEntry } from './host/HostEntry';
import { lastSeenText } from './hostScope';
import { useLocale, useTranslate } from './i18n';

export const LingerBanner = ({ hostName: name, command }: { hostName: string; command: string }) => {
  const t = useTranslate();
  return <Banner status="warning" title={t('lingerWarning', { name })} description={t('lingerHint', { command })} />;
};

export const HostStatus = ({ host }: { host: HostEntry }) => {
  const t = useTranslate();
  const locale = useLocale();
  const { view } = host;
  switch (view.status) {
    case 'connecting':
      return <Spinner size="sm" label={t('agentConnecting')} />;
    case 'installing':
      return <Spinner size="sm" label={t('hostInstalling')} />;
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
            {host.remote ? `${lastSeenText(t, locale, host)} — ${view.detail}` : t('agentUnreachableDetail', { detail: view.detail })}
          </Text>
          <Button
            variant="secondary"
            size="sm"
            label={t('retry')}
            onClick={() => void refreshHost(host.id).catch((error: unknown) => console.error('Refreshing the Host failed:', error))}
          />
        </Stack>
      );
  }
};
