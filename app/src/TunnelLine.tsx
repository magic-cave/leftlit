import { Icon } from '@astryxdesign/core/Icon';
import { closeTunnel } from './agent';
import type { HostEntry } from './host/HostEntry';
import type { PortTunnel } from './host/PortTunnel';
import { useScopedHost } from './hostScope';
import { useTranslate } from './i18n';
import { openOnLocalhost, SmallButton } from './PopoverLine';
import { portsWithTunnelChoice, tunnelReasonKeys, tunnelsOf } from './portTunnels.ts';

/** One line under the row for each of its ports that has a tunnel, whether or not the row is opened. */
export const TunnelLines = ({ ports }: { ports: number[] }) => {
  const host = useScopedHost();
  return tunnelsOf(host, ports).map((tunnel) => <TunnelLine key={tunnel.port} host={host} tunnel={tunnel} />);
};

const TunnelLine = ({ host, tunnel: { port, state } }: { host: HostEntry; tunnel: PortTunnel }) => {
  const t = useTranslate();
  const close = () => void closeTunnel(host.id, port).catch((error: unknown) => console.error('Closing the tunnel failed:', error));
  switch (state.status) {
    case 'opening':
      return (
        <div className="ll-tunnel" role="status">
          <span className="ll-tunnel-text">{t('tunnelOpening', { port })}</span>
          <SmallButton label={t('cancel')} onClick={close} />
        </div>
      );
    case 'open':
      return (
        <div className="ll-tunnel" role="status">
          <span className="ll-tunnel-text">
            {t(state.local_port === port ? 'tunnelOpen' : 'tunnelOpenElsewhere', { port, localPort: state.local_port })}
          </span>
          <SmallButton label={t('tunnelClose')} onClick={close} />
        </div>
      );
    case 'failed':
      return (
        <div className="ll-tunnel" role="alert">
          <Icon icon="warning" color="warning" size="xsm" />
          <span className="ll-tunnel-text" title={state.detail}>
            {t('tunnelFailed', { port, reason: t(tunnelReasonKeys[state.reason]) })}
          </span>
          <SmallButton label={t('retry')} onClick={() => openOnLocalhost(host, port)} />
          <SmallButton label={t('close')} onClick={close} />
        </div>
      );
  }
};

/** For an opened row: the other way to open a port that its link opens at the Host's address. */
export const LocalhostButtons = ({ ports, loopbackPorts }: { ports: number[]; loopbackPorts: number[] }) => {
  const t = useTranslate();
  const host = useScopedHost();
  const choices = portsWithTunnelChoice(host, ports, loopbackPorts);
  return choices.map((port) => (
    <SmallButton
      key={port}
      label={choices.length === 1 ? t('tunnelOpenOnLocalhost') : t('tunnelOpenPortOnLocalhost', { port })}
      onClick={() => openOnLocalhost(host, port)}
    />
  ));
};
