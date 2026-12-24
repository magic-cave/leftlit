// Stands in for the Tauri side when the frontend runs in a plain browser (Vite dev), so every
// window renders the same Hosts on every load. Inline it before the app's module script.
//
// The window comes from the URL: `/` popover, `/?window=table`, `/?window=settings`,
// `/?window=log&host=n97&preset=web-console`. `&locale=en` switches the language (default ko).
// Review cases: `&hosts=1` keeps only this Mac; `&conflict=<preset>` makes starting that Preset
// answer with a port conflict until it is started anyway.
(() => {
  const MEGABYTE = 1024 * 1024;
  const SAMPLED_AT_MS = Date.now();
  const SAMPLED_AT_SECONDS = Math.floor(SAMPLED_AT_MS / 1000);
  const MINUTE = 60;
  const HOUR = 3600;
  const LOCAL_HOST_ID = 'local';
  const HOSTS_VIEW_EVENT = 'hosts-view';

  const query = new URLSearchParams(window.location.search);
  const windowLabel = query.get('window') ?? 'popover';
  const locale = query.get('locale') === 'en' ? 'en-US' : 'ko-KR';
  const hostLimit = Number(query.get('hosts')) || Infinity;
  const conflictPreset = query.get('conflict');
  const KEPT_QUERY_KEYS = ['locale', 'hosts', 'conflict'];

  const server = ({ pid, ports, megabytes, cpu, ageSeconds, cwd, commandLine, name, role = 'leftover', preset = null, isStoppable = true }) => ({
    pid,
    ports,
    memory_bytes: megabytes * MEGABYTE,
    cpu_percent: cpu,
    started_at: SAMPLED_AT_SECONDS - ageSeconds,
    cwd,
    command_line: commandLine,
    name,
    role,
    preset,
    is_stoppable: role === 'leftover' && isStoppable,
  });

  const preset = ({ name, command, cwd, ports, state, pid = null, megabytes = 0, isDefined = true, livePorts = pid === null ? [] : ports }) => ({
    definition: { name, command, cwd, ports, env: {} },
    is_defined: isDefined,
    ports: livePorts,
    state,
    pid,
    memory_bytes: megabytes * MEGABYTE,
  });

  const sumMegabytes = (servers) => servers.reduce((total, each) => total + each.memory_bytes, 0);

  const snapshot = ({ home, servers, presets, duplicateGroups, samplingError = null, presetConfigError = null }) => {
    const byPid = new Map(servers.map((each) => [each.pid, each]));
    const groups = duplicateGroups.map(({ cwd, pids }) => ({
      cwd,
      pids,
      redundant_memory_bytes: sumMegabytes(pids.slice(1).map((pid) => byPid.get(pid))),
    }));
    const duplicateBytes = groups.reduce((total, group) => total + group.redundant_memory_bytes, 0);
    const shown = servers.filter((each) => each.role !== 'hidden');
    return {
      sampled_at_ms: SAMPLED_AT_MS,
      home,
      sampling_error: samplingError,
      servers,
      presets,
      preset_config_error: presetConfigError,
      duplicate_groups: groups,
      summary: {
        server_count: shown.length,
        preset_bytes: sumMegabytes(shown.filter((each) => each.role === 'preset')),
        leftover_bytes: sumMegabytes(shown.filter((each) => each.role === 'leftover')) - duplicateBytes,
        duplicate_bytes: duplicateBytes,
      },
    };
  };

  const MAC_HOME = '/Users/me';
  const macSnapshot = snapshot({
    home: MAC_HOME,
    servers: [
      server({ pid: 48211, ports: [5173], megabytes: 412, cpu: 1.8, ageSeconds: 42 * MINUTE, cwd: `${MAC_HOME}/dev/storefront`, commandLine: 'node node_modules/vite/bin/vite.js --port 5173', name: 'node', role: 'preset', preset: 'storefront' }),
      server({ pid: 51907, ports: [3000], megabytes: 618, cpu: 0.4, ageSeconds: 9 * MINUTE, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server' }),
      server({ pid: 44102, ports: [3001], megabytes: 571, cpu: 0.0, ageSeconds: 3 * HOUR + 12 * MINUTE, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server' }),
      server({ pid: 30988, ports: [3002], megabytes: 544, cpu: 0.0, ageSeconds: 26 * HOUR, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server' }),
      // One folder, two different servers: no Duplicate group.
      server({ pid: 46010, ports: [5174], megabytes: 305, cpu: 0.9, ageSeconds: 51 * MINUTE, cwd: `${MAC_HOME}/dev/shop`, commandLine: 'node ./node_modules/.bin/vite', name: 'node' }),
      server({ pid: 46011, ports: [4000], megabytes: 148, cpu: 0.2, ageSeconds: 51 * MINUTE, cwd: `${MAC_HOME}/dev/shop`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts', name: 'node' }),
      // One folder, two Duplicate groups: the web server twice and the API twice.
      server({ pid: 47200, ports: [5176], megabytes: 288, cpu: 0.7, ageSeconds: 14 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: `node ${MAC_HOME}/dev/booking/node_modules/.bin/vite --config ${MAC_HOME}/dev/booking/config/vite.development.config.ts --host 127.0.0.1 --port 5176`, name: 'node' }),
      server({ pid: 43150, ports: [5175], megabytes: 274, cpu: 0.0, ageSeconds: 7 * HOUR + 5 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: `node ${MAC_HOME}/dev/booking/node_modules/.bin/vite --config ${MAC_HOME}/dev/booking/config/vite.development.config.ts --host 127.0.0.1 --port 5175`, name: 'node' }),
      server({ pid: 47201, ports: [4002], megabytes: 131, cpu: 0.1, ageSeconds: 13 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts --port 4002', name: 'node' }),
      server({ pid: 43151, ports: [4001], megabytes: 126, cpu: 0.0, ageSeconds: 7 * HOUR + 4 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts --port 4001', name: 'node' }),
      server({ pid: 39120, ports: [8000], megabytes: 96, cpu: 0.0, ageSeconds: 5 * HOUR + 40 * MINUTE, cwd: `${MAC_HOME}/dev/notes`, commandLine: 'python3 -m http.server 8000', name: 'python3' }),
      server({ pid: 612, ports: [5000, 7000], megabytes: 38, cpu: 0.0, ageSeconds: 6 * 24 * HOUR, cwd: null, commandLine: '/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter', name: 'ControlCenter', role: 'hidden' }),
    ],
    presets: [
      preset({ name: 'storefront', command: 'pnpm dev', cwd: '~/dev/storefront', ports: [5173], state: { state: 'running' }, pid: 48211, megabytes: 412 }),
      preset({ name: 'api', command: 'cargo run -p api-server', cwd: '~/dev/api', ports: [8080], state: { state: 'stopped' } }),
      preset({ name: 'worker', command: 'pnpm worker:dev', cwd: '~/dev/storefront', ports: [9229], state: { state: 'exited', code: 1 } }),
    ],
    duplicateGroups: [
      { cwd: `${MAC_HOME}/dev/docs-site`, pids: [51907, 44102, 30988] },
      { cwd: `${MAC_HOME}/dev/booking`, pids: [47200, 43150] },
      { cwd: `${MAC_HOME}/dev/booking`, pids: [47201, 43151] },
    ],
  });

  const N97_HOME = '/home/me';
  const n97Snapshot = snapshot({
    home: N97_HOME,
    servers: [
      server({ pid: 3478830, ports: [5197], megabytes: 616, cpu: 2.3, ageSeconds: 29 * MINUTE, cwd: `${N97_HOME}/dev/web-console`, commandLine: './node_modules/.bin/vite --host 100.64.0.7 --port 5197', name: 'node', role: 'preset', preset: 'web-console' }),
      server({ pid: 3535537, ports: [34397], megabytes: 358, cpu: 0.0, ageSeconds: 16 * MINUTE, cwd: `${N97_HOME}/dev/foresight`, commandLine: `${N97_HOME}/.local/share/pnpm/node ./node_modules/.bin/astro dev --port 34397`, name: 'node' }),
      server({ pid: 3301245, ports: [8787, 9230], megabytes: 281, cpu: 0.6, ageSeconds: 2 * 24 * HOUR + 4 * HOUR, cwd: `${N97_HOME}/dev/edge-worker`, commandLine: 'workerd serve --experimental --socket-addr=entry=0.0.0.0:8787', name: 'workerd' }),
      server({ pid: 901, ports: [22], megabytes: 9, cpu: 0.0, ageSeconds: 19 * 24 * HOUR, cwd: '/', commandLine: 'sshd: /usr/sbin/sshd -D [listener]', name: 'sshd', role: 'hidden' }),
    ],
    presets: [
      preset({ name: 'web-console', command: './node_modules/.bin/vite --host 100.64.0.7 --port 5197', cwd: '~/dev/web-console', ports: [5197], state: { state: 'running' }, pid: 3478830, megabytes: 616 }),
      preset({ name: 'data-api', command: 'just dev', cwd: '~/dev/data-api', ports: [4000, 4001], state: { state: 'starting' }, pid: 3540112, megabytes: 74, livePorts: [4000] }),
    ],
    duplicateGroups: [],
  });

  const allHosts = [
    {
      id: LOCAL_HOST_ID,
      remote: null,
      view: { status: 'connected', hello: { agent_version: '0.1.0', protocol_version: 7, os: 'macos', arch: 'aarch64' }, snapshot: macSnapshot },
      last_seen_at_ms: SAMPLED_AT_MS,
      linger_command: null,
    },
    {
      id: 'n97',
      remote: { alias: 'n97', name: 'n97', browser_address: 'n97.tailnet.ts.net' },
      view: { status: 'connected', hello: { agent_version: '0.1.0', protocol_version: 7, os: 'linux', arch: 'x86_64' }, snapshot: n97Snapshot },
      last_seen_at_ms: SAMPLED_AT_MS,
      linger_command: 'loginctl enable-linger me',
    },
    {
      id: 'studio',
      remote: { alias: 'studio', name: 'studio', browser_address: 'studio.tailnet.ts.net' },
      view: { status: 'unreachable', detail: 'ssh: connect to host studio port 22: Operation timed out' },
      last_seen_at_ms: SAMPLED_AT_MS - 26 * HOUR * 1000,
      linger_command: null,
    },
  ];
  const hosts = allHosts.slice(0, hostLimit);

  const conflictingProcess = { port: 0, pid: 70412, name: 'node' };
  const startPreset = ({ hostId, name, isPortConflictAccepted }) => {
    const expectedPorts = findSnapshot(hostId)?.presets.find((each) => each.definition.name === name)?.definition.ports ?? [];
    const isConflicting = name === conflictPreset && !isPortConflictAccepted;
    return {
      name,
      is_started: !isConflicting,
      port_conflicts: isConflicting ? expectedPorts.map((port) => ({ ...conflictingProcess, port })) : [],
    };
  };

  const LOG_LINES = [
    '> web-console@0.4.2 dev',
    '> vite --host 100.64.0.7 --port 5197',
    '',
    '  VITE v8.4.1  ready in 149 ms',
    '',
    '  ➜  Network: http://100.64.0.7:5197/',
    '  ➜  press h + enter to show help',
    '12:04:11 [vite] (client) hmr update /src/routes/reports/ReportTable.tsx',
    '12:04:38 [vite] (client) hmr update /src/routes/reports/ReportTable.tsx, /src/styles/table.css',
    '12:06:02 [vite] (client) page reload src/routes/reports/columns.ts',
    '12:06:03 [vite] (ssr) Error: Failed to resolve import "./columnz" from "src/routes/reports/ReportTable.tsx". Does the file exist?',
    '    at TransformPluginContext._formatLog (file:///home/me/dev/web-console/node_modules/vite/dist/node/chunks/dep-B2k3.js:42499:41)',
    '    at TransformPluginContext.error (file:///home/me/dev/web-console/node_modules/vite/dist/node/chunks/dep-B2k3.js:42496:16)',
    '12:06:19 [vite] (client) hmr update /src/routes/reports/ReportTable.tsx',
  ];
  const LOG_LINES_AFTER_RESTART = ['> web-console@0.4.2 dev', '> vite --host 100.64.0.7 --port 5197', '', '  VITE v8.4.1  ready in 131 ms', '', '  ➜  Network: http://100.64.0.7:5197/'];

  const callbacks = new Map();
  let nextCallbackId = 1;
  const eventHandlers = new Map();

  const findSnapshot = (hostId) => {
    const host = hosts.find((each) => each.id === hostId);
    return host?.view.status === 'connected' ? host.view.snapshot : null;
  };

  const planSweep = ({ hostId, selection }) => {
    const current = findSnapshot(hostId);
    if (!current) return { sampled_at_ms: SAMPLED_AT_MS, targets: [], freed_memory_bytes: 0 };
    const pids =
      selection.kind === 'checked'
        ? selection.targets.map((target) => target.pid)
        : current.duplicate_groups.flatMap((group) => group.pids.slice(1)).filter((pid) => selection.pids === null || selection.pids.includes(pid));
    const targets = current.servers.filter((each) => pids.includes(each.pid) && each.is_stoppable);
    return { sampled_at_ms: current.sampled_at_ms, targets, freed_memory_bytes: sumMegabytes(targets) };
  };

  const sendLog = (channel) => {
    const send = callbacks.get(channel.id);
    if (!send) return;
    send({ index: 0, message: { kind: 'lines', data: { lines: LOG_LINES, is_new_run: false } } });
    send({ index: 1, message: { kind: 'lines', data: { lines: LOG_LINES_AFTER_RESTART, is_new_run: true } } });
  };

  const openWindow = (search) => {
    const next = new URLSearchParams(search);
    for (const key of KEPT_QUERY_KEYS) {
      if (query.get(key)) next.set(key, query.get(key));
    }
    const text = next.toString();
    window.location.assign(text ? `/?${text}` : '/');
  };

  const commands = {
    hosts_view: () => hosts,
    system_locale: () => locale,
    login_item_enabled: () => true,
    follow_log: ({ onEvent }) => void setTimeout(() => sendLog(onEvent), 0),
    plan_sweep: planSweep,
    sweep: ({ targets }) => ({ stopped: targets.map(({ pid }) => ({ pid, outcome: 'terminated' })), failed: [] }),
    stop_server: ({ pid }) => ({ pid, outcome: 'terminated' }),
    start_preset: startPreset,
    restart_preset: startPreset,
    stop_preset: ({ name }) => ({ name, outcome: 'terminated' }),
    open_table_window: () => openWindow({ window: 'table' }),
    open_settings_window: () => openWindow({ window: 'settings' }),
    open_log_window: ({ hostId, name }) => openWindow({ window: 'log', host: hostId, preset: name }),
    back_to_popover: () => openWindow({}),
    'plugin:event|listen': ({ event, handler }) => {
      eventHandlers.set(handler, event);
      return handler;
    },
    'plugin:event|unlisten': ({ eventId }) => void eventHandlers.delete(eventId),
  };

  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: windowLabel }, currentWebview: { windowLabel, label: windowLabel } },
    transformCallback: (callback) => {
      const id = nextCallbackId++;
      callbacks.set(id, callback);
      return id;
    },
    unregisterCallback: (id) => void callbacks.delete(id),
    // Commands without an entry change nothing here and answer like a successful `()`.
    invoke: async (command, args = {}) => commands[command]?.(args) ?? null,
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_event, eventId) => void eventHandlers.delete(eventId) };

  /** Re-sends the Hosts to every window listener, for trying a changed view from the console. A copy, as a real event delivers fresh objects. */
  window.leftlitFixture = {
    hosts,
    emitHosts: () => {
      for (const [handler, event] of eventHandlers) {
        if (event === HOSTS_VIEW_EVENT) callbacks.get(handler)?.({ event, id: handler, payload: structuredClone(hosts) });
      }
    },
  };
})();
