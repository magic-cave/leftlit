import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Switch } from '@astryxdesign/core/Switch';
import { useToast } from '@astryxdesign/core/Toast';
import { Plus } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { deletePreset, fetchLoginItemEnabled, refreshHost, reinstallAgent, removeRemoteHost, setLoginItemEnabled } from './agent';
import { shortenPath } from './format';
import type { HostEntry } from './host/HostEntry';
import type { HostView } from './host/HostView';
import type { PresetDraft } from './host/PresetDraft';
import { hostChangeReasonMessage, readHostChangeFailure } from './hostChangeFailure';
import { HostFormDialog } from './HostFormDialog';
import { hostName, lastSeenText } from './hostScope';
import { useLocale, useTranslate, type Locale, type Translate } from './i18n';
import { PresetFormDialog } from './PresetFormDialog';
import type { PresetDefinition } from './protocol/PresetDefinition';
import { describeFailure } from './requestFailure';
import { TitleBar } from './TitleBar';
import { useHosts } from './useHosts';
import { usePresetDraft } from './usePresetDraft';
import './SettingsWindow.css';

type LoginItemState = { status: 'loading' } | { status: 'ready'; isEnabled: boolean } | { status: 'failed' };
/** `original` is the Preset being edited; `null` adds a new one, filled from `draft` when the popover started it. */
type PresetFormTarget = { hostId: string; original: PresetDefinition | null; draft: PresetDraft | null };
/** `openingId` differs between openings: a form that takes the place of an open one starts anew, and the old one cannot close it. */
type OpenPresetForm = PresetFormTarget & { openingId: number };

/** Sections stack in one scrolling page, each a titled box of equal rows. */
export const SettingsWindow = () => {
  const t = useTranslate();
  const hosts = useHosts();
  // Lives above the sections because a Preset started in the popover can come before its Host is listed here.
  const [presetForm, setPresetForm] = useState<OpenPresetForm | null>(null);
  const lastOpeningId = useRef(0);
  const openPresetForm = useCallback((target: PresetFormTarget) => {
    lastOpeningId.current += 1;
    setPresetForm({ ...target, openingId: lastOpeningId.current });
  }, []);
  const closePresetForm = (openingId: number) => setPresetForm((current) => (current?.openingId === openingId ? null : current));
  usePresetDraft(useCallback((draft: PresetDraft) => openPresetForm({ hostId: draft.host_id, original: null, draft }), [openPresetForm]));
  return (
    <div className="ll-window">
      <TitleBar title={t('settings')} />
      <div className="ll-settings">
        <div className="ll-settings-inner">
          <HostSettings hosts={hosts} />
          {hosts.map((host) => (
            <PresetSettings
              key={host.id}
              host={host}
              title={hosts.length > 1 ? t('presetsOnHost', { host: hostName(t, host) }) : t('presets')}
              form={presetForm?.hostId === host.id ? presetForm : null}
              onOpenForm={openPresetForm}
              onCloseForm={closePresetForm}
            />
          ))}
          <GeneralSettings />
        </div>
      </div>
    </div>
  );
};

const SettingsGroup = ({ title, description, action, children }: { title: string; description?: string; action?: ReactNode; children: ReactNode }) => (
  <section className="ll-settings-group">
    <div className="ll-group-head">
      <div>
        <h2 className="ll-group-title">{title}</h2>
        {description && <p className="ll-group-description">{description}</p>}
      </div>
      <span className="ll-spacer" />
      {action}
    </div>
    <div className="ll-card">{children}</div>
  </section>
);

const AddButton = ({ label, isDisabled = false, onClick }: { label: string; isDisabled?: boolean; onClick: () => void }) => (
  <Button variant="secondary" size="sm" icon={<Icon icon={Plus} />} label={label} isDisabled={isDisabled} onClick={onClick} />
);

const SettingRow = ({ title, detail, children }: { title: ReactNode; detail?: ReactNode; children?: ReactNode }) => (
  <div className="ll-setting-row">
    <div className="ll-setting-main">
      <div className="ll-setting-name">{title}</div>
      {detail && <div className="ll-setting-detail">{detail}</div>}
    </div>
    {children}
  </div>
);

/** A quiet line inside a box that explains the row above it or stands in for missing rows. */
const SettingNote = ({ isWarning = false, children }: { isWarning?: boolean; children: ReactNode }) => (
  <div className="ll-setting-note">
    {isWarning && <Icon icon="warning" size="xsm" color="warning" />}
    {children}
  </div>
);

const HostSettings = ({ hosts }: { hosts: HostEntry[] }) => {
  const t = useTranslate();
  const [isAdding, setIsAdding] = useState(false);
  const [removing, setRemoving] = useState<HostEntry | null>(null);
  return (
    <SettingsGroup title={t('hosts')} description={t('hostsDescription')} action={<AddButton label={t('hostAdd')} onClick={() => setIsAdding(true)} />}>
      {hosts.map((host) => (
        <HostRow key={host.id} host={host} onRemove={setRemoving} />
      ))}
      {isAdding && <HostFormDialog onClose={() => setIsAdding(false)} />}
      {removing && <HostRemoveDialog host={removing} onClose={() => setRemoving(null)} />}
    </SettingsGroup>
  );
};

const hostStatusLine = (t: Translate, locale: Locale, host: HostEntry): string => {
  const { view } = host;
  switch (view.status) {
    case 'connecting':
      return t('agentConnecting');
    case 'installing':
      return t('hostInstalling');
    case 'connected':
      return t('agentDetail', { version: view.hello.agent_version, os: view.hello.os, arch: view.hello.arch });
    case 'unreachable':
      return host.remote ? `${lastSeenText(t, locale, host)} — ${view.detail}` : t('agentUnreachableDetail', { detail: view.detail });
  }
};

const HostRow = ({ host, onRemove }: { host: HostEntry; onRemove: (host: HostEntry) => void }) => {
  const t = useTranslate();
  const locale = useLocale();
  const showToast = useToast();
  const name = hostName(t, host);
  const status = hostStatusLine(t, locale, host);

  const reinstall = async () => {
    try {
      await reinstallAgent(host.id);
      showToast({ body: t('hostReinstallStarted', { name }), uniqueID: `host-reinstall-${host.id}` });
    } catch (error: unknown) {
      const reason = describeFailure(t, `Reinstalling the Agent on ${name}`, error);
      showToast({ type: 'error', body: t('hostChangeFailed', { reason }), uniqueID: `host-reinstall-${host.id}` });
    }
  };

  const copyLingerCommand = (command: string) => {
    // The clipboard API is missing outside a secure context (the review server on a LAN address), so its absence fails the same way.
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(command))
      .catch((error: unknown) => console.error(t('copyFailed'), error));
  };

  return (
    <>
      <SettingRow
        title={
          <>
            {name}
            {host.remote && host.remote.alias !== name && <span className="ll-mono ll-setting-alias">{host.remote.alias}</span>}
          </>
        }
        detail={<span title={status}>{status}</span>}
      >
        {host.view.status === 'unreachable' && (
          <Button
            variant="secondary"
            size="sm"
            label={t('retry')}
            onClick={() => void refreshHost(host.id).catch((error: unknown) => console.error('Refreshing the Host failed:', error))}
          />
        )}
        {host.remote && (
          <MoreMenu
            size="sm"
            label={t('rowActions', { name })}
            alignment="end"
            items={[
              { id: 'reinstall', label: t('hostReinstall'), isDisabled: host.view.status === 'installing', onClick: () => void reinstall() },
              { type: 'divider' },
              { id: 'remove', label: t('hostRemove'), variant: 'destructive', onClick: () => onRemove(host) },
            ]}
          />
        )}
      </SettingRow>
      {host.linger_command && (
        <SettingNote isWarning>
          <span className="ll-setting-note-text">
            {t('lingerNote', { name })} <code className="ll-mono">{host.linger_command}</code>
          </span>
          <IconButton
            variant="ghost"
            size="sm"
            icon={<Icon icon="copy" />}
            label={t('copy')}
            tooltip={t('copy')}
            onClick={() => copyLingerCommand(host.linger_command ?? '')}
          />
        </SettingNote>
      )}
    </>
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

const PresetSettings = ({
  host,
  title,
  form,
  onOpenForm,
  onCloseForm,
}: {
  host: HostEntry;
  title: string;
  form: OpenPresetForm | null;
  onOpenForm: (target: PresetFormTarget) => void;
  onCloseForm: (openingId: number) => void;
}) => {
  const t = useTranslate();
  const [deletingName, setDeletingName] = useState<string | null>(null);
  const { view } = host;
  const definitions = view.status === 'connected' ? view.snapshot.presets.filter((preset) => preset.is_defined).map((preset) => preset.definition) : [];

  const openForm = (original: PresetDefinition | null) => onOpenForm({ hostId: host.id, original, draft: null });

  return (
    <SettingsGroup
      title={title}
      description={t('presetsDescription')}
      action={<AddButton label={t('presetAdd')} isDisabled={view.status !== 'connected'} onClick={() => openForm(null)} />}
    >
      <PresetSettingsBody
        view={view}
        definitions={definitions}
        onEdit={openForm}
        onDelete={setDeletingName}
      />
      {form && (
        <PresetFormDialog
          key={form.openingId}
          hostId={host.id}
          original={form.original}
          draft={form.draft}
          definedNames={definitions.map((definition) => definition.name)}
          onClose={() => onCloseForm(form.openingId)}
        />
      )}
      {deletingName !== null && <PresetDeleteDialog hostId={host.id} name={deletingName} onClose={() => setDeletingName(null)} />}
    </SettingsGroup>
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
  switch (view.status) {
    case 'connecting':
      return <SettingNote>{t('agentConnecting')}</SettingNote>;
    case 'installing':
      return <SettingNote>{t('hostInstalling')}</SettingNote>;
    case 'unreachable':
      return <SettingNote>{t('agentUnreachableDetail', { detail: view.detail })}</SettingNote>;
    case 'connected':
      return (
        <>
          {view.snapshot.preset_config_error && (
            <SettingNote isWarning>
              <span className="ll-setting-note-text">{t('presetConfigError', { detail: view.snapshot.preset_config_error })}</span>
            </SettingNote>
          )}
          {definitions.length === 0 && <SettingNote>{t('presetsEmpty')}</SettingNote>}
          {definitions.map((definition) => (
            <PresetDefinitionRow key={definition.name} definition={definition} home={view.snapshot.home} onEdit={onEdit} onDelete={onDelete} />
          ))}
        </>
      );
  }
};

const PresetDefinitionRow = ({
  definition,
  home,
  onEdit,
  onDelete,
}: {
  definition: PresetDefinition;
  home: string;
  onEdit: (definition: PresetDefinition) => void;
  onDelete: (name: string) => void;
}) => {
  const t = useTranslate();
  const placeAndPorts = [shortenPath(definition.cwd, home), ...definition.ports.map((port) => `:${port}`)].join(' · ');
  return (
    <SettingRow
      title={definition.name}
      detail={
        <span title={`${definition.command} · ${placeAndPorts}`}>
          <span className="ll-mono">{definition.command}</span> · {placeAndPorts}
        </span>
      }
    >
      <MoreMenu
        size="sm"
        label={t('rowActions', { name: definition.name })}
        alignment="end"
        items={[
          { id: 'edit', label: t('presetEdit'), onClick: () => onEdit(definition) },
          { type: 'divider' },
          { id: 'delete', label: t('presetDelete'), variant: 'destructive', onClick: () => onDelete(definition.name) },
        ]}
      />
    </SettingRow>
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
    <SettingsGroup title={t('settingsGeneral')}>
      <SettingRow
        title={t('loginItem')}
        detail={loginItem.status === 'failed' ? <span className="ll-setting-error">{t('loginItemReadFailed')}</span> : t('loginItemDescription')}
      >
        <Switch
          size="sm"
          label={t('loginItem')}
          isLabelHidden
          value={loginItem.status === 'ready' && loginItem.isEnabled}
          isLoading={loginItem.status === 'loading'}
          isDisabled={loginItem.status !== 'ready'}
          changeAction={changeLoginItem}
        />
      </SettingRow>
    </SettingsGroup>
  );
};
