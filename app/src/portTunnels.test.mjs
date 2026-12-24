import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { loopbackOnlyPorts, needsTunnel, portsWithTunnelChoice, tunnelsOf } from './portTunnels.ts';

const server = ({ ports, loopback = [] }) => ({ ports, loopback_only_ports: loopback });

const mac = { id: 'local', remote: null, tunnels: [] };
const n97 = {
  id: 'ssh:n97',
  remote: { alias: 'n97', name: 'N97', browser_address: 'n97.tailnet.ts.net' },
  tunnels: [
    { port: 5173, state: { status: 'open', local_port: 5173 } },
    { port: 9229, state: { status: 'failed', reason: 'timed_out', detail: '' } },
  ],
};

describe('portTunnels', () => {
  describe('loopbackOnlyPorts', () => {
    it('gathers the loopback ports of every server of a Preset', () => {
      assert.deepEqual(loopbackOnlyPorts([server({ ports: [3000, 9229], loopback: [9229] }), server({ ports: [5173], loopback: [5173] })]), [9229, 5173]);
    });

    it('leaves out a port that another server of the Preset opens to the outside', () => {
      assert.deepEqual(loopbackOnlyPorts([server({ ports: [5173], loopback: [5173] }), server({ ports: [5173] })]), []);
    });
  });

  describe('needsTunnel', () => {
    it('is for a port only a remote Host itself can reach', () => {
      assert.equal(needsTunnel(n97, 5173, [5173]), true);
      assert.equal(needsTunnel(n97, 8787, [5173]), false);
    });

    it('is never for this Mac', () => {
      assert.equal(needsTunnel(mac, 5173, [5173]), false);
    });
  });

  describe('portsWithTunnelChoice', () => {
    it('offers localhost for the ports whose link goes elsewhere', () => {
      assert.deepEqual(portsWithTunnelChoice(n97, [8787, 9230], [9230]), [8787]);
    });

    it('offers nothing on this Mac', () => {
      assert.deepEqual(portsWithTunnelChoice(mac, [5173], []), []);
    });
  });

  it('finds the tunnels of the ports on one row only', () => {
    assert.deepEqual(tunnelsOf(n97, [9229, 3000]).map(({ port }) => port), [9229]);
  });
});
