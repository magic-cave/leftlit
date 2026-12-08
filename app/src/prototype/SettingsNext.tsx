// PROTOTYPE: the settings window redrawn as bordered groups with one menu per row. Menus and buttons change nothing here.
import { Button } from '@astryxdesign/core/Button';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { Switch } from '@astryxdesign/core/Switch';
import { useState, type ReactNode } from 'react';
import { refreshHost } from '../agent';
import type { HostEntry } from '../host/HostEntry';
import { hostName, lastSeenText } from '../hostScope';
import { useLocale, useTranslate } from '../i18n';
import type { PresetView } from '../protocol/PresetView';
import { useHosts } from '../useHosts';
import { PlusIcon } from './icons';
import './prototype.css';

export const SettingsNext = () => {
  const t = useTranslate();
  const hosts = useHosts();
  const [isLoginItem, setIsLoginItem] = useState(true);

  return (
    <div className="lx-window">
      <div className="lx-titlebar">
        <span className="lx-title">{t('settings')}</span>
      </div>
      <div className="lx-settings">
        <div className="lx-settings-inner">
          <Group title="Host" hint="원격 Host를 ssh 별칭으로 추가하면 Leftlit이 Agent를 설치하고 업데이트해요." addLabel={t('hostAdd')}>
            {hosts.map((host) => (
              <HostRow key={host.id} host={host} />
            ))}
          </Group>
          {hosts.map(
            (host) =>
              host.view.status === 'connected' && (
                <Group key={host.id} title={`${hostName(t, host)}의 Preset`} hint="자주 켜는 개발 서버예요. Host의 presets.toml에 저장해요." addLabel={t('presetAdd')}>
                  {host.view.snapshot.presets.map((preset) => (
                    <PresetRow key={preset.definition.name} preset={preset} />
                  ))}
                </Group>
              ),
          )}
          <Group title="일반">
            <div className="lx-setting-row">
              <div className="lx-setting-main">
                <div className="lx-setting-name">{t('loginItem')}</div>
                <div className="lx-setting-sub">{t('loginItemDescription')}</div>
              </div>
              <Switch size="sm" label={t('loginItem')} isLabelHidden value={isLoginItem} onChange={setIsLoginItem} />
            </div>
          </Group>
        </div>
      </div>
    </div>
  );
};

const Group = ({ title, hint, addLabel, children }: { title: string; hint?: string; addLabel?: string; children: ReactNode }) => (
  <section>
    <div className="lx-section-head">
      <div>
        <div className="lx-section-title">{title}</div>
        {hint && <div className="lx-section-hint">{hint}</div>}
      </div>
      <span className="lx-spacer" />
      {addLabel && <Button variant="secondary" size="sm" icon={<Icon icon={PlusIcon} />} label={addLabel} />}
    </div>
    <div className="lx-card">{children}</div>
  </section>
);

const HostRow = ({ host }: { host: HostEntry }) => {
  const t = useTranslate();
  const locale = useLocale();
  const name = hostName(t, host);
  const { view } = host;
  const status =
    view.status === 'connected'
      ? t('agentDetail', { version: view.hello.agent_version, os: view.hello.os, arch: view.hello.arch })
      : view.status === 'unreachable'
        ? `${lastSeenText(t, locale, host)} — ${view.detail}`
        : t('agentConnecting');
  const copyLingerCommand = () => void navigator.clipboard.writeText(host.linger_command ?? '').catch((error: unknown) => console.error('Copying failed:', error));

  return (
    <>
      <div className="lx-setting-row">
        <div className="lx-setting-main">
          <div className="lx-setting-name">
            {name}
            {host.remote && host.remote.alias !== name && <span className="lx-mono lx-dim"> {host.remote.alias}</span>}
          </div>
          <div className="lx-setting-sub" title={status}>
            {status}
          </div>
        </div>
        {view.status === 'unreachable' && (
          <Button variant="secondary" size="sm" label={t('retry')} onClick={() => void refreshHost(host.id).catch((error: unknown) => console.error('Refreshing the Host failed:', error))} />
        )}
        {host.remote && (
          <MoreMenu
            size="sm"
            alignment="end"
            items={[{ id: 'reinstall', label: t('hostReinstall') }, { type: 'divider' }, { id: 'remove', label: `${name} ${t('hostRemove')}`, variant: 'destructive' }]}
          />
        )}
      </div>
      {host.linger_command && (
        <div className="lx-setting-note">
          <Icon icon="warning" size="xsm" color="warning" />
          <span className="lx-setting-main">
            {t('lingerWarning', { name })}. 계속 돌게 하려면 Host에서 실행하세요: <code>{host.linger_command}</code>
          </span>
          <IconButton variant="ghost" size="sm" icon={<Icon icon="copy" />} label={t('copy')} tooltip={t('copy')} onClick={copyLingerCommand} />
        </div>
      )}
    </>
  );
};

const PresetRow = ({ preset }: { preset: PresetView }) => {
  const t = useTranslate();
  const { name, command, cwd, ports } = preset.definition;
  return (
    <div className="lx-setting-row">
      <div className="lx-setting-main">
        <div className="lx-setting-name">{name}</div>
        <div className="lx-setting-sub">
          <span className="lx-mono">{command}</span> · {cwd}
          {ports.map((port) => ` · :${port}`)}
        </div>
      </div>
      <MoreMenu size="sm" alignment="end" items={[{ id: 'edit', label: t('presetEdit') }, { type: 'divider' }, { id: 'delete', label: t('presetDelete'), variant: 'destructive' }]} />
    </div>
  );
};
