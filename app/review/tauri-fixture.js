// Stands in for the Tauri side when the frontend runs in a plain browser (Vite dev), so every
// window renders the same Hosts on every load. Inline it before the app's module script.
//
// The window comes from the URL: `/` popover, `/?window=table`, `/?window=settings`,
// `/?window=log&host=n97&preset=web-console`. `&locale=en` switches the language (default ko).
// Review cases: `&hosts=1` keeps only this Mac; `&conflict=<preset>` puts another server on that
// Preset's expected ports, so starting it answers with a port conflict; `&shifted=<preset>` shows it
// running on other ports than expected. `&blocker=` says who holds the expected ports in both cases:
// `leftover` (default), `hidden` (Leftlit does not stop it), `preset` (another running Preset of the
// Host) or `none` (free again). Stopping, starting and saving Presets change what the windows show.
// `&failing=<preset>` shows that Preset running and ends it a moment later, and again each time it is
// started; `&exit=` is its exit code: 1 (default), 0 or `unknown` (forced to end). `&log=` makes the log
// of a Preset that ended `empty` or `unreadable`; without it the lines hold the colour codes a real tool writes.
// `&tunnel=` puts n97's foresight, which listens inside its Host only, in a tunnel that is `open`, open
// on another number (`elsewhere`), `opening` or `failed`; opening any other port on localhost then ends
// the same way. Without it nothing is connected yet, and opening one works.
// `&presets=none` leaves every Host without a Preset, and `&servers=none` without a server too. "Save as Preset"
// and the button of a Host without Presets lead to the settings window with its form open. There, docs-site,
// market/apps/web and n97's foresight have run commands in their folders; the other folders have none.
// Connections: someone is connected to storefront, to the second newest docs-site and to n97's web-console; notes was
// used 3 minutes ago; the newest docs-site was only just met; nobody has connected to the others for as long as they run.
// `leftlitFixture.handOver(draft)` hands a draft to a settings window that is open already.
(() => {
  const MEGABYTE = 1024 * 1024;
  const SAMPLED_AT_MS = Date.now();
  const SAMPLED_AT_SECONDS = Math.floor(SAMPLED_AT_MS / 1000);
  const MINUTE = 60;
  const HOUR = 3600;
  const LOCAL_HOST_ID = 'local';
  const HOSTS_VIEW_EVENT = 'hosts-view';
  const PRESET_DRAFT_EVENT = 'preset-draft';
  /** Outlives the page, as opening another window loads a new one here. */
  const PRESET_DRAFT_KEY = 'leftlit-review-preset-draft';

  const query = new URLSearchParams(window.location.search);
  const windowLabel = query.get('window') ?? 'popover';
  const locale = query.get('locale') === 'en' ? 'en-US' : 'ko-KR';
  const hostLimit = Number(query.get('hosts')) || Infinity;
  const conflictPreset = query.get('conflict');
  const shiftedPreset = query.get('shifted');
  const blockerKind = query.get('blocker') ?? 'leftover';
  const tunnelCase = query.get('tunnel');
  const failingPreset = query.get('failing');
  const exitCode = query.get('exit') === 'unknown' ? null : Number(query.get('exit') ?? 1);
  const logCase = query.get('log');
  const hasNoServers = query.get('servers') === 'none';
  const hasNoPresets = hasNoServers || query.get('presets') === 'none';
  const KEPT_QUERY_KEYS = ['locale', 'hosts', 'conflict', 'shifted', 'blocker', 'tunnel', 'failing', 'exit', 'log', 'presets', 'servers'];

  /** A repository in `~/dev` on its default branch, unless a case says otherwise. */
  const project = ({ repository, path = null, branch = 'main', isWorktree = false, isDefaultBranch = branch === 'main' }) => ({
    repository,
    path,
    branch,
    is_default_branch: isDefaultBranch,
    is_worktree: isWorktree,
  });

  const projectAt = (cwd) => {
    const [, repository, path] = cwd?.match(/\/dev\/([^/]+)(?:\/(.+))?$/) ?? [];
    return repository ? project({ repository, path }) : null;
  };

  const server = ({ pid, ports, loopbackOnlyPorts = [], megabytes, cpu, ageSeconds, cwd, project = projectAt(cwd), commandLine, name, role = 'leftover', preset = null, isStoppable = true, connections = 0, idleSeconds = connections > 0 ? 0 : null }) => ({
    pid,
    ports,
    loopback_only_ports: loopbackOnlyPorts,
    memory_bytes: megabytes * MEGABYTE,
    cpu_percent: cpu,
    started_at: SAMPLED_AT_SECONDS - ageSeconds,
    cwd,
    project,
    command_line: commandLine,
    name,
    role,
    preset,
    is_stoppable: role === 'leftover' && isStoppable,
    connection_count: connections,
    last_connected_at_ms: idleSeconds === null ? null : SAMPLED_AT_MS - idleSeconds * 1000,
    watched_since_ms: SAMPLED_AT_MS - ageSeconds * 1000,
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

  const snapshot = ({ sampledAtMs = SAMPLED_AT_MS, home, servers, presets, duplicateGroups, samplingError = null, presetConfigError = null }) => {
    const byPid = new Map(servers.map((each) => [each.pid, each]));
    const groups = duplicateGroups.map(({ cwd, pids }) => ({
      cwd,
      pids,
      redundant_memory_bytes: sumMegabytes(pids.slice(1).map((pid) => byPid.get(pid))),
    }));
    const duplicateBytes = groups.reduce((total, group) => total + group.redundant_memory_bytes, 0);
    const shown = servers.filter((each) => each.role !== 'hidden');
    return {
      sampled_at_ms: sampledAtMs,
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
      server({ pid: 48211, ports: [5173], megabytes: 412, cpu: 1.8, ageSeconds: 42 * MINUTE, cwd: `${MAC_HOME}/dev/storefront`, commandLine: 'node node_modules/vite/bin/vite.js --port 5173', name: 'node', role: 'preset', preset: 'storefront', connections: 3 }),
      server({ pid: 51907, ports: [3000], megabytes: 618, cpu: 0.4, ageSeconds: 9 * MINUTE, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server' }),
      server({ pid: 44102, ports: [3001], megabytes: 571, cpu: 0.0, ageSeconds: 3 * HOUR + 12 * MINUTE, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server', connections: 2 }),
      server({ pid: 30988, ports: [3002], megabytes: 544, cpu: 0.0, ageSeconds: 26 * HOUR, cwd: `${MAC_HOME}/dev/docs-site`, commandLine: 'next-server (v15.1.0)', name: 'next-server' }),
      // One folder, two different servers: no Duplicate group.
      server({ pid: 46010, ports: [5174], megabytes: 305, cpu: 0.9, ageSeconds: 51 * MINUTE, cwd: `${MAC_HOME}/dev/shop`, commandLine: 'node ./node_modules/.bin/vite', name: 'node' }),
      server({ pid: 46011, ports: [4000], megabytes: 148, cpu: 0.2, ageSeconds: 51 * MINUTE, cwd: `${MAC_HOME}/dev/shop`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts', name: 'node' }),
      // One folder, two Duplicate groups: the web server twice and the API twice.
      server({ pid: 47200, ports: [5176], megabytes: 288, cpu: 0.7, ageSeconds: 14 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: `node ${MAC_HOME}/dev/booking/node_modules/.bin/vite --config ${MAC_HOME}/dev/booking/config/vite.development.config.ts --host 127.0.0.1 --port 5176`, name: 'node' }),
      server({ pid: 43150, ports: [5175], megabytes: 274, cpu: 0.0, ageSeconds: 7 * HOUR + 5 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: `node ${MAC_HOME}/dev/booking/node_modules/.bin/vite --config ${MAC_HOME}/dev/booking/config/vite.development.config.ts --host 127.0.0.1 --port 5175`, name: 'node' }),
      server({ pid: 47201, ports: [4002], megabytes: 131, cpu: 0.1, ageSeconds: 13 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts --port 4002', name: 'node' }),
      server({ pid: 43151, ports: [4001], megabytes: 126, cpu: 0.0, ageSeconds: 7 * HOUR + 4 * MINUTE, cwd: `${MAC_HOME}/dev/booking`, commandLine: 'node ./node_modules/.bin/tsx server/index.ts --port 4001', name: 'node' }),
      server({ pid: 39120, ports: [8000], megabytes: 96, cpu: 0.0, ageSeconds: 5 * HOUR + 40 * MINUTE, cwd: `${MAC_HOME}/dev/notes`, project: null, commandLine: 'python3 -m http.server 8000', name: 'python3', idleSeconds: 3 * MINUTE }),
      // One monorepo: two of its folders, and one of them again in two worktrees, the second with names too long for a row.
      server({ pid: 52110, ports: [5180], megabytes: 233, cpu: 0.6, ageSeconds: 33 * MINUTE, cwd: `${MAC_HOME}/dev/market/apps/web`, project: project({ repository: 'market', path: 'apps/web', branch: 'feat/search' }), commandLine: 'node ./node_modules/.bin/vite --port 5180', name: 'node' }),
      server({ pid: 52111, ports: [4100], megabytes: 117, cpu: 0.1, ageSeconds: 33 * MINUTE, cwd: `${MAC_HOME}/dev/market/apps/api`, project: project({ repository: 'market', path: 'apps/api', branch: 'feat/search' }), commandLine: 'node ./node_modules/.bin/tsx src/index.ts', name: 'node' }),
      server({ pid: 52340, ports: [5181], megabytes: 226, cpu: 0.3, ageSeconds: 18 * MINUTE, cwd: `${MAC_HOME}/dev/market/.worktrees/fix-cart/apps/web`, project: project({ repository: 'market', path: 'apps/web', branch: 'fix-cart', isWorktree: true }), commandLine: 'node ./node_modules/.bin/vite --port 5181', name: 'node' }),
      server({ pid: 52477, ports: [5182], megabytes: 219, cpu: 0.2, ageSeconds: 11 * MINUTE, cwd: `${MAC_HOME}/dev/market/.worktrees/checkout/packages/checkout-experience/storybook`, project: project({ repository: 'market', path: 'packages/checkout-experience/storybook', branch: 'feature/MARKET-1482-keep-the-cart-when-the-session-expires', isWorktree: true }), commandLine: 'node ./node_modules/.bin/storybook dev --port 5182', name: 'node' }),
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
      server({ pid: 3478830, ports: [5197], megabytes: 616, cpu: 2.3, ageSeconds: 29 * MINUTE, cwd: `${N97_HOME}/dev/web-console`, commandLine: './node_modules/.bin/vite --host 100.64.0.7 --port 5197', name: 'node', role: 'preset', preset: 'web-console', connections: 1 }),
      server({ pid: 3535537, ports: [34397], loopbackOnlyPorts: [34397], megabytes: 358, cpu: 0.0, ageSeconds: 16 * MINUTE, cwd: `${N97_HOME}/dev/foresight`, commandLine: `${N97_HOME}/.local/share/pnpm/node ./node_modules/.bin/astro dev --port 34397`, name: 'node' }),
      server({ pid: 3301245, ports: [8787, 9230], loopbackOnlyPorts: [9230], megabytes: 281, cpu: 0.6, ageSeconds: 2 * 24 * HOUR + 4 * HOUR, cwd: `${N97_HOME}/dev/edge-worker`, commandLine: 'workerd serve --experimental --socket-addr=entry=0.0.0.0:8787', name: 'workerd' }),
      server({ pid: 901, ports: [22], megabytes: 9, cpu: 0.0, ageSeconds: 19 * 24 * HOUR, cwd: '/', commandLine: 'sshd: /usr/sbin/sshd -D [listener]', name: 'sshd', role: 'hidden' }),
    ],
    presets: [
      preset({ name: 'web-console', command: './node_modules/.bin/vite --host 100.64.0.7 --port 5197', cwd: '~/dev/web-console', ports: [5197], state: { state: 'running' }, pid: 3478830, megabytes: 616 }),
      preset({ name: 'data-api', command: 'just dev', cwd: '~/dev/data-api', ports: [4000, 4001], state: { state: 'starting' }, pid: 3540112, megabytes: 74, livePorts: [4000] }),
    ],
    duplicateGroups: [],
  });

  const FORESIGHT_PORT = 34397;

  /** How a tunnel to this port ends up in the `&tunnel=` case under review. */
  const tunnelState = (port) => {
    if (tunnelCase === 'opening') return { status: 'opening' };
    if (tunnelCase === 'failed') return { status: 'failed', reason: 'forwarding_refused', detail: 'channel 2: open failed: administratively prohibited: open failed' };
    return { status: 'open', local_port: tunnelCase === 'elsewhere' ? 50123 : port };
  };

  const allHosts = [
    {
      id: LOCAL_HOST_ID,
      remote: null,
      view: { status: 'connected', hello: { agent_version: '0.1.0', protocol_version: 7, os: 'macos', arch: 'aarch64' }, snapshot: macSnapshot },
      last_seen_at_ms: SAMPLED_AT_MS,
      linger_command: null,
      tunnels: [],
    },
    {
      id: 'n97',
      remote: { alias: 'n97', name: 'n97', browser_address: 'n97.tailnet.ts.net' },
      view: { status: 'connected', hello: { agent_version: '0.1.0', protocol_version: 7, os: 'linux', arch: 'x86_64' }, snapshot: n97Snapshot },
      last_seen_at_ms: SAMPLED_AT_MS,
      linger_command: 'loginctl enable-linger me',
      tunnels: tunnelCase ? [{ port: FORESIGHT_PORT, state: tunnelState(FORESIGHT_PORT) }] : [],
    },
    {
      id: 'studio',
      remote: { alias: 'studio', name: 'studio', browser_address: 'studio.tailnet.ts.net' },
      view: { status: 'unreachable', detail: 'ssh: connect to host studio port 22: Operation timed out' },
      last_seen_at_ms: SAMPLED_AT_MS - 26 * HOUR * 1000,
      linger_command: null,
      tunnels: [],
    },
  ];
  const hosts = allHosts.slice(0, hostLimit);

  const BLOCKER_PID = 40877;
  const TUNNEL_OPENING_MS = 900;
  const FAILING_RUN_MS = 1500;
  let nextRunPid = 60001;

  const findPreset = (current, name) => current.presets.find((each) => each.definition.name === name);

  /** The same Host sampled again after its servers or Presets changed: groups and totals follow. */
  const rebuild = (current, { servers = current.servers, presets = current.presets }) => {
    const pids = new Set(servers.map((each) => each.pid));
    const duplicateGroups = current.duplicate_groups
      .map((group) => ({ cwd: group.cwd, pids: group.pids.filter((pid) => pids.has(pid)) }))
      .filter((group) => group.pids.length > 1);
    return snapshot({ sampledAtMs: current.sampled_at_ms + 1, home: current.home, servers, presets, duplicateGroups });
  };

  const withPreset = (current, name, change) =>
    current.presets.map((each) => (each.definition.name === name ? { ...each, ...change } : each));

  const withoutRun = (current, name, state = { state: 'stopped' }) =>
    rebuild(current, {
      servers: current.servers.filter((each) => each.preset !== name),
      presets: withPreset(current, name, { state, pid: null, ports: [], memory_bytes: 0 }),
    });

  /** Runs the Preset; each expected port someone else holds moves up to the next free one, as Vite does. */
  const withRun = (current, name, ageSeconds) => {
    const { definition } = findPreset(current, name);
    const usedPorts = new Set(current.servers.flatMap((each) => each.ports));
    const ports = definition.ports.map((expectedPort) => {
      let port = expectedPort;
      while (usedPorts.has(port)) port += 1;
      usedPorts.add(port);
      return port;
    });
    const run = server({ pid: nextRunPid++, ports, megabytes: 236, cpu: 1.1, ageSeconds, cwd: definition.cwd.replace('~', current.home), commandLine: definition.command, name: 'node', role: 'preset', preset: name });
    const state = { state: definition.ports.every((port) => ports.includes(port)) ? 'running' : 'starting' };
    return rebuild(current, {
      servers: [...current.servers, run],
      presets: withPreset(current, name, { state, pid: run.pid, ports, memory_bytes: run.memory_bytes }),
    });
  };

  /** Puts the `&blocker=` kind of server on the Preset's expected ports. */
  const withBlocker = (current, name, kind) => {
    const { ports } = findPreset(current, name).definition;
    const cwd = `${current.home}/dev/landing-page`;
    const blocker = { pid: BLOCKER_PID, ports, megabytes: 334, cpu: 0.0, ageSeconds: 3 * HOUR + 12 * MINUTE, cwd };
    if (kind === 'hidden') return rebuild(current, { servers: [...current.servers, server({ ...blocker, commandLine: 'codex app-server', name: 'codex', role: 'hidden' })] });
    if (kind === 'preset') {
      const owner = current.presets.find((each) => each.pid !== null && each.definition.name !== name);
      if (!owner) throw new Error(`&blocker=preset needs another running Preset beside ${name}`);
      const ownerName = owner.definition.name;
      return rebuild(current, {
        servers: [...current.servers, server({ ...blocker, commandLine: owner.definition.command, name: 'node', role: 'preset', preset: ownerName })],
        presets: withPreset(current, ownerName, { ports: [...owner.ports, ...ports] }),
      });
    }
    return rebuild(current, { servers: [...current.servers, server({ ...blocker, commandLine: 'node node_modules/vite/bin/vite.js', name: 'node' })] });
  };

  const withoutServer = (current, pid) => rebuild(current, { servers: current.servers.filter((each) => each.pid !== pid) });

  const withConflict = (current, name) => (blockerKind === 'none' ? current : withBlocker(withoutRun(current, name), name, blockerKind));

  const withShift = (current, name) => {
    const isFreeAgain = blockerKind === 'none';
    const blocked = withBlocker(withoutRun(current, name), name, isFreeAgain ? 'leftover' : blockerKind);
    const shifted = withRun(blocked, name, 21 * MINUTE);
    return isFreeAgain ? withoutServer(shifted, BLOCKER_PID) : shifted;
  };

  const withoutPresets = (current) =>
    rebuild(current, { servers: current.servers.filter((each) => each.role === 'hidden' || (each.role === 'leftover' && !hasNoServers)), presets: [] });

  if (hasNoPresets) {
    for (const { view } of hosts) {
      if (view.status === 'connected') view.snapshot = withoutPresets(view.snapshot);
    }
  }

  const withFailingRun = (current, name) => (findPreset(current, name).pid === null ? withRun(current, name, MINUTE) : current);

  for (const [name, applyCase] of [[conflictPreset, withConflict], [shiftedPreset, withShift], [failingPreset, withFailingRun]]) {
    for (const { view } of hosts) {
      if (view.status === 'connected' && findPreset(view.snapshot, name)) view.snapshot = applyCase(view.snapshot, name);
    }
  }

  /** Like the Agent, a change is already in the Host view when its answer arrives. */
  const changeHost = (hostId, change) => {
    const { view } = hosts.find((each) => each.id === hostId);
    view.snapshot = change(view.snapshot);
    window.leftlitFixture.emitHosts();
  };

  const endRunSoon = (hostId, name) => {
    const { pid } = findPreset(findSnapshot(hostId), name);
    setTimeout(() => {
      const isSameRun = findPreset(findSnapshot(hostId), name).pid === pid;
      if (isSameRun) changeHost(hostId, (current) => withoutRun(current, name, { state: 'exited', code: exitCode }));
    }, FAILING_RUN_MS);
  };

  const startPreset = ({ hostId, name, isPortConflictAccepted }) => {
    const current = findSnapshot(hostId);
    const expectedPorts = findPreset(current, name).definition.ports;
    const conflicts = current.servers
      .filter((each) => each.preset !== name)
      .flatMap((each) => each.ports.filter((port) => expectedPorts.includes(port)).map((port) => ({ port, pid: each.pid, name: each.name })));
    const isStarted = conflicts.length === 0 || isPortConflictAccepted;
    if (isStarted) changeHost(hostId, (latest) => withRun(latest, name, 0));
    if (isStarted && name === failingPreset) endRunSoon(hostId, name);
    return { name, is_started: isStarted, port_conflicts: conflicts };
  };

  const stopPreset = ({ hostId, name }) => {
    changeHost(hostId, (current) => withoutRun(current, name));
    return { name, outcome: 'terminated' };
  };

  const restartPreset = (request) => {
    stopPreset(request);
    return startPreset(request);
  };

  const stopServer = ({ hostId, pid }) => {
    changeHost(hostId, (current) => withoutServer(current, pid));
    return { pid, outcome: 'terminated' };
  };

  const setTunnel = (hostId, port, state) => {
    const host = hosts.find((each) => each.id === hostId);
    const others = host.tunnels.filter((each) => each.port !== port);
    host.tunnels = state === null ? others : [...others, { port, state }].sort((left, right) => left.port - right.port);
    window.leftlitFixture.emitHosts();
  };

  /** Shows the wait first, as a real ssh login takes a moment. */
  const openPortOnLocalhost = ({ hostId, port }) => {
    setTunnel(hostId, port, { status: 'opening' });
    setTimeout(() => {
      const isStillWanted = hosts.find((each) => each.id === hostId).tunnels.some((each) => each.port === port);
      if (isStillWanted) setTunnel(hostId, port, tunnelState(port));
    }, TUNNEL_OPENING_MS);
    return null;
  };

  const savePreset = ({ hostId, originalName, definition }) => {
    const added = { definition, is_defined: true, ports: [], state: { state: 'stopped' }, pid: null, memory_bytes: 0 };
    const edit = (each) => {
      if (each.definition.name !== originalName) return each;
      const isRunning = definition.ports.every((port) => each.ports.includes(port));
      return { ...each, definition, state: each.pid === null ? each.state : { state: isRunning ? 'running' : 'starting' } };
    };
    changeHost(hostId, (current) => rebuild(current, { presets: originalName === null ? [...current.presets, added] : current.presets.map(edit) }));
    return null;
  };

  /** Working folders with a `package.json`, by the command that runs their scripts, in the Agent's order. */
  const RUN_COMMANDS = {
    '~/dev/docs-site': { dev: 'npm run dev', start: 'npm run start', build: 'npm run build', lint: 'npm run lint' },
    '~/dev/market/apps/web': {
      dev: 'pnpm dev',
      preview: 'pnpm preview',
      'dev:mock': 'pnpm run dev:mock',
      build: 'pnpm run build',
      'codegen:graphql': 'pnpm run codegen:graphql',
      lint: 'pnpm run lint',
      test: 'pnpm run test',
      typecheck: 'pnpm run typecheck',
    },
    '~/dev/foresight': { dev: 'pnpm dev', build: 'pnpm run build' },
  };

  const readRunCommands = ({ hostId, folder }) => {
    const home = findSnapshot(hostId)?.home;
    const scripts = RUN_COMMANDS[folder.replace(home, '~')] ?? {};
    return Object.entries(scripts).map(([script, command]) => ({ script, command }));
  };

  const putPresetDraft = (draft) => window.sessionStorage.setItem(PRESET_DRAFT_KEY, JSON.stringify(draft));

  const takePresetDraft = () => {
    const draft = window.sessionStorage.getItem(PRESET_DRAFT_KEY);
    window.sessionStorage.removeItem(PRESET_DRAFT_KEY);
    return JSON.parse(draft);
  };

  const ESCAPE = '\u001b';
  const LOG_LINES = [
    '> web-console@0.4.2 dev',
    '> vite --host 100.64.0.7 --port 5197',
    '',
    `  ${ESCAPE}[32m${ESCAPE}[1mVITE${ESCAPE}[22m v8.4.1${ESCAPE}[39m  ${ESCAPE}[2mready in ${ESCAPE}[0m${ESCAPE}[1m149${ESCAPE}[22m${ESCAPE}[2m${ESCAPE}[0m ms${ESCAPE}[22m`,
    '',
    `  ${ESCAPE}[32m➜${ESCAPE}[39m  ${ESCAPE}[1mNetwork${ESCAPE}[22m: ${ESCAPE}[36mhttp://100.64.0.7:${ESCAPE}[1m5197${ESCAPE}[22m/${ESCAPE}[39m`,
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

  /** More lines than the box in a row holds, with the reason at the end. */
  const FAILED_LOG_LINES = [
    '',
    '> storefront@1.8.0 worker:dev',
    '> vite-node --watch src/worker/index.ts',
    '',
    `${ESCAPE}[2K${ESCAPE}[1G${ESCAPE}[33mwarn${ESCAPE}[39m  The CJS build of the Node API is deprecated.`,
    `${ESCAPE}[31mfailed to load config from /Users/me/dev/storefront/vite.config.ts${ESCAPE}[39m`,
    'node:internal/modules/package_json_reader:316',
    '  throw new ERR_MODULE_NOT_FOUND(packageName, fileURLToPath(base), null);',
    '        ^',
    '',
    `${ESCAPE}[31mError: Cannot find module 'vite'${ESCAPE}[39m`,
    `${ESCAPE}[90m    at Module._resolveFilename (node:internal/modules/cjs/loader:1420:15)${ESCAPE}[39m`,
    `${ESCAPE}[90m    at require (node:internal/modules/helpers:152:16)${ESCAPE}[39m`,
    `    at Object.<anonymous> (${ESCAPE}]8;;file:///Users/me/dev/storefront/src/worker/index.ts${ESCAPE}\\src/worker/index.ts:3:16${ESCAPE}]8;;${ESCAPE}\\)`,
    `${ESCAPE}[41m${ESCAPE}[30m ELIFECYCLE ${ESCAPE}[39m${ESCAPE}[49m ${ESCAPE}[31mCommand failed with exit code 1.${ESCAPE}[39m`,
  ];

  /** The current run's log: a Preset that ended shows why it did. */
  const logLines = (hostId, name) => {
    if (findPreset(findSnapshot(hostId), name)?.state.state !== 'exited') return LOG_LINES;
    if (logCase === 'unreadable') throw { code: 'log_unreadable', detail: 'cannot read the Preset log: Permission denied (os error 13)' };
    return logCase === 'empty' ? [] : FAILED_LOG_LINES;
  };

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

  const sendLog = (channel, lines) => {
    const send = callbacks.get(channel.id);
    if (!send) return;
    send({ index: 0, message: { kind: 'lines', data: { lines, is_new_run: false } } });
    if (lines === LOG_LINES) send({ index: 1, message: { kind: 'lines', data: { lines: LOG_LINES_AFTER_RESTART, is_new_run: true } } });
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
    // Starts the clock of `&failing=` here, so the window has seen the Preset running however long it took to load.
    hosts_view: () => {
      for (const { id, view } of hosts) {
        if (view.status === 'connected' && findPreset(view.snapshot, failingPreset)?.pid) endRunSoon(id, failingPreset);
      }
      return structuredClone(hosts);
    },
    system_locale: () => locale,
    login_item_enabled: () => true,
    follow_log: ({ hostId, name, onEvent }) => {
      const lines = logLines(hostId, name);
      setTimeout(() => sendLog(onEvent, lines), 0);
    },
    read_log_tail: ({ hostId, name, lines }) => logLines(hostId, name).slice(-lines),
    plan_sweep: planSweep,
    sweep: ({ targets }) => ({ stopped: targets.map(({ pid }) => ({ pid, outcome: 'terminated' })), failed: [] }),
    stop_server: stopServer,
    start_preset: startPreset,
    restart_preset: restartPreset,
    stop_preset: stopPreset,
    save_preset: savePreset,
    read_run_commands: readRunCommands,
    open_preset_form: ({ draft }) => {
      putPresetDraft(draft);
      openWindow({ window: 'settings' });
    },
    take_preset_draft: takePresetDraft,
    open_port_on_localhost: openPortOnLocalhost,
    close_tunnel: ({ hostId, port }) => void setTunnel(hostId, port, null),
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

  const emitEvent = (name, payload) => {
    for (const [handler, event] of eventHandlers) {
      if (event === name) callbacks.get(handler)?.({ event, id: handler, payload });
    }
  };

  window.leftlitFixture = {
    hosts,
    /** Re-sends the Hosts to every window listener, for trying a changed view from the console. A copy, as a real event delivers fresh objects. */
    emitHosts: () => emitEvent(HOSTS_VIEW_EVENT, structuredClone(hosts)),
    /** What the popover does while the settings window is open. */
    handOver: (draft) => {
      putPresetDraft(draft);
      emitEvent(PRESET_DRAFT_EVENT, null);
    },
  };
})();
