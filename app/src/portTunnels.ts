import type { HostEntry } from './host/HostEntry';
import type { PortTunnel } from './host/PortTunnel';
import type { TunnelFailureReason } from './host/TunnelFailureReason';
import type { MessageKey } from './i18n/en';
import type { Server } from './protocol/Server';

/** Ports of these servers that no program outside their Host can connect to, whichever of the servers holds them. */
export const loopbackOnlyPorts = (servers: Server[]): number[] => {
  const isReachable = (port: number) => servers.some((server) => server.ports.includes(port) && !server.loopback_only_ports.includes(port));
  return [...new Set(servers.flatMap((server) => server.loopback_only_ports))].filter((port) => !isReachable(port));
};

/** Whether the port's link has to go through a tunnel: this Mac's own ports are on its localhost already. */
export const needsTunnel = (host: HostEntry, port: number, loopbackPorts: number[]): boolean => host.remote !== null && loopbackPorts.includes(port);

/** Open ports whose link goes to the Host's own address, so opening them on localhost is a choice of its own. */
export const portsWithTunnelChoice = (host: HostEntry, openPorts: number[], loopbackPorts: number[]): number[] =>
  host.remote === null ? [] : openPorts.filter((port) => !loopbackPorts.includes(port));

export const tunnelsOf = (host: HostEntry, ports: number[]): PortTunnel[] => host.tunnels.filter((tunnel) => ports.includes(tunnel.port));

export const tunnelReasonKeys: Record<TunnelFailureReason, MessageKey> = {
  disconnected: 'tunnelReasonDisconnected',
  forwarding_refused: 'tunnelReasonForwarding',
  host_unreachable: 'tunnelReasonHost',
  local_port_taken: 'tunnelReasonLocalPort',
  login_refused: 'tunnelReasonLogin',
  server_unreachable: 'tunnelReasonServer',
  timed_out: 'tunnelReasonTimeout',
};
