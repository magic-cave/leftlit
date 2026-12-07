import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Divider } from '@astryxdesign/core/Divider';
import { Heading } from '@astryxdesign/core/Heading';
import { Item } from '@astryxdesign/core/Item';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { List } from '@astryxdesign/core/List';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Stack } from '@astryxdesign/core/Stack';
import { Switch } from '@astryxdesign/core/Switch';
import { Text } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { useEffect, useState, type ReactNode } from 'react';
import { deletePreset, fetchLoginItemEnabled, reinstallAgent, removeRemoteHost, setLoginItemEnabled } from './agent';
import { shortenPath } from './format';
import type { HostEntry } from './host/HostEntry';
import type { HostView } from './host/HostView';
import { hostChangeReasonMessage, readHostChangeFailure } from './hostChangeFailure';
import { HostFormDialog } from './HostFormDialog';
import { hostName } from './hostScope';
import { HostStatus, LingerBanner } from './HostSection';
import { useTranslate } from './i18n';
import { PresetFormDialog } from './PresetFormDialog';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { Snapshot } from './protocol/Snapshot';
import { describeFailure } from './requestFailure';
import { useHosts } from './useHosts';

type LoginItemState = { status: 'loading' } | { status: 'ready'; isEnabled: boolean } | { status: 'failed' };
/** `original` is the Preset being edited; `null` adds a new one. */
type PresetFormTarget = { original: PresetDefinition | null };

/** Sections stack in one scrolling page. */
export const SettingsWindow = () => {
  const t = useTranslate();
  const hosts = useHosts();
  return (
    <Layout
      header={
        <LayoutHeader hasDivider>
          <Heading level={4}>{t('settings')}</Heading>
        </LayoutHeader>
      }
      content={
        <LayoutContent isScrollable padding={4}>
          <Stack gap={4}>
            <HostSettings hosts={hosts} />
            <Divider />
            {hosts.map((host) => (
              <PresetSettings key={host.id} host={host} title={hosts.length > 1 ? t('presetsOnHost', { host: hostName(t, host) }) : t('presets')} />
            ))}
            <Divider />
            <GeneralSettings />
          </Stack>
        </LayoutContent>
      }
    />
  );
};

const SettingsSectionHeader = ({ title, description, endContent }: { title: string; description?: string; endContent?: ReactNode }) => (
  <Stack direction="horizontal" gap={2} vAlign="center" hAlign="between">
    <Stack gap={0.5}>
      <Heading level={5}>{title}</Heading>
      {description && (
        <Text type="supporting" color="secondary">
          {description}
        </Text>
      )}
    </Stack>
    {endContent}
  </Stack>
);

const HostSettings = ({ hosts }: { hosts: HostEntry[] }) => {
  const t = useTranslate();
  const [isAdding, setIsAdding] = useState(false);
  const [removing, setRemoving] = useState<HostEntry | null>(null);
  return (
    <Stack gap={2}>
      <SettingsSectionHeader
        title={t('hosts')}
        description={t('hostsDescription')}
        endContent={<Button variant="secondary" size="sm" label={t('hostAdd')} onClick={() => setIsAdding(true)} />}
      />
      <List density="compact" hasDividers>
        {hosts.map((host) => (
          <HostRow key={host.id} host={host} onRemove={setRemoving} />
        ))}
      </List>
      {isAdding && <HostFormDialog onClose={() => setIsAdding(false)} />}
      {removing && <HostRemoveDialog host={removing} onClose={() => setRemoving(null)} />}
    </Stack>
  );
};

const HostRow = ({ host, onRemove }: { host: HostEntry; onRemove: (host: HostEntry) => void }) => {
  const t = useTranslate();
  const showToast = useToast();
  const name = hostName(t, host);
  const reinstall = async () => {
    try {
      await reinstallAgent(host.id);
      showToast({ body: t('hostReinstallStarted', { name }), uniqueID: `host-reinstall-${host.id}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Reinstalling the Agent on ${name}`, error);
      showToast({ type: 'error', body: t('hostChangeFailed', { reason }), uniqueID: `host-reinstall-${host.id}` });
    }
  };
  return (
    <Item
      label={
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Text weight="semibold">{name}</Text>
          {host.remote && host.remote.alias !== name && (
            <Text type="code" color="secondary">
              {host.remote.alias}
            </Text>
          )}
        </Stack>
      }
      description={
        <Stack gap={1}>
          <HostStatus host={host} />
          {host.linger_command && <LingerBanner hostName={name} command={host.linger_command} />}
        </Stack>
      }
      endContent={
        host.remote && (
          <Stack direction="horizontal" gap={1} vAlign="center">
            <Button variant="ghost" size="sm" label={t('hostReinstall')} isDisabled={host.view.status === 'installing'} clickAction={reinstall} />
            <Button variant="ghost" size="sm" label={t('hostRemove')} onClick={() => onRemove(host)} />
          </Stack>
        )
      }
    />
  );
};

/** Mount it to open it. */
const HostRemoveDialog = ({ host, onClose }: { host: HostEntry; onClose: () => void }) => {
  const t = useTranslate();
  const showToast = useToast();
  const [isRemoving, setIsRemoving] = useState(false);
  const name = hostName(t, host);

  const confirmRemove = async () => {
    if (isRemoving) return;
    setIsRemoving(true);
    try {
      await removeRemoteHost(host.id);
      showToast({ body: t('hostRemoved', { name }), uniqueID: `host-remove-${host.id}` });
    } catch (error: unknown) {
      const reason = readHostChangeFailure(`Removing Host ${name}`, error);
      showToast({
        type: 'error',
        body: t('hostChangeFailed', { reason: reason ? hostChangeReasonMessage(t, reason) : t('reasonUnavailable') }),
        uniqueID: `host-remove-${host.id}`,
      });
    }
    setIsRemoving(false);
    onClose();
  };

  return (
    <AlertDialog
      isOpen
      onOpenChange={(isOpen) => {
        if (!isOpen && !isRemoving) onClose();
      }}
      title={t('hostRemoveTitle', { name })}
      description={t('hostRemoveDescription')}
      actionLabel={t('hostRemove')}
      cancelLabel={t('cancel')}
      isActionLoading={isRemoving}
      onAction={() => void confirmRemove()}
    />
  );
};

const PresetSettings = ({ host, title }: { host: HostEntry; title: string }) => {
  const t = useTranslate();
  const [formTarget, setFormTarget] = useState<PresetFormTarget | null>(null);
  const [deletingName, setDeletingName] = useState<string | null>(null);
  const { view } = host;
  const definitions = view.status === 'connected' ? view.snapshot.presets.filter((preset) => preset.is_defined).map((preset) => preset.definition) : [];

  return (
    <Stack gap={2}>
      <SettingsSectionHeader
        title={title}
        description={t('presetsDescription')}
        endContent={
          <Button
            variant="secondary"
            size="sm"
            label={t('presetAdd')}
            isDisabled={view.status !== 'connected'}
            onClick={() => setFormTarget({ original: null })}
          />
        }
      />
      <PresetSettingsBody
        view={view}
        definitions={definitions}
        onEdit={(definition) => setFormTarget({ original: definition })}
        onDelete={setDeletingName}
      />
      {formTarget && (
        <PresetFormDialog
          hostId={host.id}
          original={formTarget.original}
          definedNames={definitions.map((definition) => definition.name)}
          onClose={() => setFormTarget(null)}
        />
      )}
      {deletingName !== null && <PresetDeleteDialog hostId={host.id} name={deletingName} onClose={() => setDeletingName(null)} />}
    </Stack>
  );
};

const PresetSettingsBody = ({
  view,
  definitions,
  onEdit,
  onDelete,
}: {
  view: HostView;
  definitions: PresetDefinition[];
  onEdit: (definition: PresetDefinition) => void;
  onDelete: (name: string) => void;
}) => {
  const t = useTranslate();
  if (view.status === 'connecting') return <Spinner size="sm" label={t('agentConnecting')} />;
  if (view.status === 'installing') return <Spinner size="sm" label={t('hostInstalling')} />;
  if (view.status === 'unreachable') {
    return (
      <Text type="supporting" color="secondary">
        {t('agentUnreachableDetail', { detail: view.detail })}
      </Text>
    );
  }
  return (
    <Stack gap={2}>
      {view.snapshot.preset_config_error && <Banner status="warning" title={t('presetConfigError', { detail: view.snapshot.preset_config_error })} />}
      {definitions.length === 0 ? (
        <Text type="supporting" color="secondary">
          {t('presetsEmpty')}
        </Text>
      ) : (
        <List density="compact" hasDividers>
          {definitions.map((definition) => (
            <PresetDefinitionRow key={definition.name} definition={definition} snapshot={view.snapshot} onEdit={onEdit} onDelete={onDelete} />
          ))}
        </List>
      )}
    </Stack>
  );
};

const PresetDefinitionRow = ({
  definition,
  snapshot,
  onEdit,
  onDelete,
}: {
  definition: PresetDefinition;
  snapshot: Snapshot;
  onEdit: (definition: PresetDefinition) => void;
  onDelete: (name: string) => void;
}) => {
  const t = useTranslate();
  const cwd = shortenPath(definition.cwd, snapshot.home);
  const ports = definition.ports.map((port) => `:${port}`).join(' ');
  return (
    <Item
      label={<Text weight="semibold">{definition.name}</Text>}
      description={
        <Stack gap={0.5}>
          <Text type="code" color="secondary" maxLines={1} hasTruncateTooltip>
            {definition.command}
          </Text>
          <Text type="supporting" color="secondary" maxLines={1} hasTruncateTooltip>
            {ports ? t('presetSummary', { cwd, ports }) : cwd}
          </Text>
        </Stack>
      }
      endContent={
        <Stack direction="horizontal" gap={1} vAlign="center">
          <Button variant="ghost" size="sm" label={t('presetEdit')} onClick={() => onEdit(definition)} />
          <Button variant="ghost" size="sm" label={t('presetDelete')} onClick={() => onDelete(definition.name)} />
        </Stack>
      }
    />
  );
};

/** Mount it to open it. */
const PresetDeleteDialog = ({ hostId, name, onClose }: { hostId: string; name: string; onClose: () => void }) => {
  const t = useTranslate();
  const showToast = useToast();
  const [isDeleting, setIsDeleting] = useState(false);

  const confirmDelete = async () => {
    if (isDeleting) return;
    setIsDeleting(true);
    try {
      await deletePreset(hostId, name);
      showToast({ body: t('presetDeleted', { name }), uniqueID: `preset-delete-${name}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Deleting Preset ${name}`, error);
      showToast({ type: 'error', body: t('presetFailed', { name, reason }), uniqueID: `preset-delete-${name}` });
    }
    setIsDeleting(false);
    onClose();
  };

  return (
    <AlertDialog
      isOpen
      onOpenChange={(isOpen) => {
        if (!isOpen && !isDeleting) onClose();
      }}
      title={t('presetDeleteTitle', { name })}
      description={t('presetDeleteDescription')}
      actionLabel={t('presetDelete')}
      cancelLabel={t('cancel')}
      isActionLoading={isDeleting}
      onAction={() => void confirmDelete()}
    />
  );
};

const GeneralSettings = () => {
  const t = useTranslate();
  const showToast = useToast();
  const [loginItem, setLoginItem] = useState<LoginItemState>({ status: 'loading' });

  useEffect(() => {
    let isActive = true;
    fetchLoginItemEnabled()
      .then((isEnabled) => {
        if (isActive) setLoginItem({ status: 'ready', isEnabled });
      })
      .catch((error: unknown) => {
        console.error('Reading the login item failed:', error);
        if (isActive) setLoginItem({ status: 'failed' });
      });
    return () => {
      isActive = false;
    };
  }, []);

  const changeLoginItem = async (isEnabled: boolean) => {
    try {
      await setLoginItemEnabled(isEnabled);
      setLoginItem({ status: 'ready', isEnabled });
    } catch (error: unknown) {
      console.error('Changing the login item failed:', error);
      showToast({ type: 'error', body: t('loginItemChangeFailed'), uniqueID: 'login-item' });
    }
  };

  return (
    <Stack gap={2}>
      <SettingsSectionHeader title={t('settingsGeneral')} />
      <Switch
        label={t('loginItem')}
        description={t('loginItemDescription')}
        value={loginItem.status === 'ready' && loginItem.isEnabled}
        isLoading={loginItem.status === 'loading'}
        isDisabled={loginItem.status !== 'ready'}
        status={loginItem.status === 'failed' ? { type: 'error', message: t('loginItemReadFailed') } : undefined}
        labelPosition="start"
        labelSpacing="spread"
        changeAction={changeLoginItem}
      />
    </Stack>
  );
};
