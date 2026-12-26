//! Turns a raw Host sample into the servers, Duplicate groups and memory summary the app shows.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::SocketAddr;

use crate::observation::{HostSample, PresetRun, PresetSample, ProcessSample, TcpConnection};
use crate::protocol::{
    DuplicateGroup, MemorySummary, PresetState, PresetView, Server, ServerRole, Snapshot,
};
use crate::server_command::comparable_command;

/// macOS apps and system services run with `/` as their working folder; dev servers do not.
const SYSTEM_CWD: &str = "/";

/// Coding agents open a port of their own while they run, from the project they work in.
const CODING_AGENT_PROGRAMS: [&str; 2] = ["claude", "codex"];
/// Paseo names its processes by title, such as `Paseo Daemon` and `Paseo Supervisor`.
const CODING_AGENT_TITLE_PREFIX: &str = "Paseo";

pub fn build_snapshot(sample: &HostSample) -> Snapshot {
    let tree = ProcessTree::new(&sample.processes);
    let live_leaders = live_preset_leaders(&sample.presets, &tree);
    let servers = collect_servers(sample, &tree, &live_leaders);
    let presets = describe_presets(&sample.presets, &tree, &servers);
    let duplicate_groups = find_duplicate_groups(&servers);
    let summary = summarize(&servers, &presets, &duplicate_groups);
    Snapshot {
        sampled_at_ms: sample.sampled_at_ms,
        home: sample.home.clone(),
        sampling_error: None,
        servers,
        presets,
        preset_config_error: sample.preset_config_error.clone(),
        duplicate_groups,
        summary,
    }
}

/// Group ID (the leader's PID) → Preset name, for runs that still have processes.
fn live_preset_leaders<'a>(
    presets: &'a [PresetSample],
    tree: &ProcessTree,
) -> HashMap<u32, &'a str> {
    presets
        .iter()
        .filter_map(|preset| {
            let run = preset.run.as_ref()?;
            is_run_live(run, tree).then_some((run.leader_pid, preset.definition.name.as_str()))
        })
        .collect()
}

/// A run lives while its leader does, or after the leader's shell exited while other members
/// of its process group remain. A group ID cannot be reused while the group has members, but a
/// leader PID now held by a process with another start time means the group is long gone.
fn is_run_live(run: &PresetRun, tree: &ProcessTree) -> bool {
    match tree.by_pid.get(&run.leader_pid) {
        Some(leader) => leader.started_at == run.started_at,
        None => run.is_group_alive,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopRefusal {
    OtherUser,
    /// The Agent itself or one of its ancestors; stopping it would cut the Agent off.
    AgentLineage,
}

/// Why the Agent will not stop this process, or `None` when it may.
pub fn stop_refusal(
    pid: u32,
    uid: Option<u32>,
    current_uid: u32,
    agent_lineage: &[u32],
) -> Option<StopRefusal> {
    if uid != Some(current_uid) {
        return Some(StopRefusal::OtherUser);
    }
    if agent_lineage.contains(&pid) {
        return Some(StopRefusal::AgentLineage);
    }
    None
}

/// Told by the program the process was started as, since the executable may be named after
/// its version.
fn is_coding_agent(process: &ProcessSample) -> bool {
    process.program_name.as_deref().is_some_and(|program| {
        CODING_AGENT_PROGRAMS.contains(&program) || program.starts_with(CODING_AGENT_TITLE_PREFIX)
    })
}

/// Apps and services run from `/` on macOS and from the home folder itself as systemd user
/// services on Linux; a dev server runs from a project folder.
pub fn is_in_default_view(process: &ProcessSample, current_uid: u32, home: &str) -> bool {
    process.uid == Some(current_uid)
        && process.cwd.as_deref().is_some_and(|cwd| {
            cwd != SYSTEM_CWD && cwd.trim_end_matches('/') != home.trim_end_matches('/')
        })
}

struct ProcessTree<'a> {
    by_pid: HashMap<u32, &'a ProcessSample>,
    children: HashMap<u32, Vec<u32>>,
}

impl<'a> ProcessTree<'a> {
    fn new(processes: &'a [ProcessSample]) -> Self {
        let by_pid: HashMap<u32, &ProcessSample> = processes
            .iter()
            .map(|process| (process.pid, process))
            .collect();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for process in processes {
            if let Some(parent) = process.parent_pid.filter(|parent| *parent != process.pid) {
                children.entry(parent).or_default().push(process.pid);
            }
        }
        Self { by_pid, children }
    }

    /// Folds a listener into its parent while the parent also listens from the same working
    /// folder, so a dev server and the listening children it spawned count as one server. The
    /// chain stops at the first non-listening parent (a shell, a package manager), so a server
    /// started from a terminal inside a listening app (an IDE, a terminal multiplexer) stays its own.
    fn server_root(&self, pid: u32, listening: &BTreeSet<u32>) -> u32 {
        let cwd = self
            .by_pid
            .get(&pid)
            .and_then(|process| process.cwd.as_deref());
        let mut root = pid;
        let mut visited = HashSet::from([pid]);
        while let Some(parent) = self
            .by_pid
            .get(&root)
            .and_then(|process| process.parent_pid)
        {
            let parent_cwd = self
                .by_pid
                .get(&parent)
                .and_then(|process| process.cwd.as_deref());
            let is_same_server = listening.contains(&parent) && cwd.is_some() && parent_cwd == cwd;
            if !is_same_server || !visited.insert(parent) {
                break;
            }
            root = parent;
        }
        root
    }

    /// The Preset whose live process group holds this process, or whose leader is this process
    /// or one of its ancestors.
    fn owning_preset<'b>(&self, pid: u32, live_leaders: &HashMap<u32, &'b str>) -> Option<&'b str> {
        let group = self
            .by_pid
            .get(&pid)
            .and_then(|process| process.process_group);
        if let Some(name) = group.and_then(|group| live_leaders.get(&group)) {
            return Some(name);
        }
        let mut current = Some(pid);
        let mut visited = HashSet::new();
        while let Some(pid) = current.filter(|pid| visited.insert(*pid)) {
            if let Some(name) = live_leaders.get(&pid) {
                return Some(name);
            }
            current = self.by_pid.get(&pid).and_then(|process| process.parent_pid);
        }
        None
    }

    /// The server that took a connection on `port`: the process holding it, or else its nearest
    /// ancestor, since a server may hand a connection to a worker that does not listen. Workers
    /// that share one listening socket are siblings, and the library names only one of them as
    /// its listener on Linux; the others' connections go to that one while no other server
    /// listens on the port.
    fn connected_server(
        &self,
        pid: u32,
        port: u16,
        ports_by_root: &BTreeMap<u32, BTreeMap<u16, bool>>,
    ) -> Option<u32> {
        let mut current = Some(pid);
        let mut visited = HashSet::new();
        while let Some(pid) = current.filter(|pid| visited.insert(*pid)) {
            if ports_by_root
                .get(&pid)
                .is_some_and(|ports| ports.contains_key(&port))
            {
                return Some(pid);
            }
            current = self.by_pid.get(&pid).and_then(|process| process.parent_pid);
        }
        let mut servers_on_port = ports_by_root
            .iter()
            .filter(|(_, ports)| ports.contains_key(&port))
            .map(|(root, _)| *root);
        let only_server = servers_on_port.next()?;
        servers_on_port.next().is_none().then_some(only_server)
    }

    /// Memory of the process and its descendants, stopping at descendants that are servers of
    /// their own so no memory is counted twice.
    fn subtree_memory(&self, root: u32, other_servers: &BTreeSet<u32>) -> u64 {
        let mut total = 0;
        let mut visited = HashSet::new();
        let mut pending = vec![root];
        while let Some(pid) = pending.pop() {
            if !visited.insert(pid) || (pid != root && other_servers.contains(&pid)) {
                continue;
            }
            if let Some(process) = self.by_pid.get(&pid) {
                total += process.memory_bytes;
            }
            if let Some(children) = self.children.get(&pid) {
                pending.extend(children);
            }
        }
        total
    }
}

fn collect_servers(
    sample: &HostSample,
    tree: &ProcessTree,
    live_leaders: &HashMap<u32, &str>,
) -> Vec<Server> {
    let listening: BTreeSet<u32> = sample
        .sockets
        .iter()
        .map(|socket| socket.pid)
        .filter(|pid| tree.by_pid.contains_key(pid))
        .collect();
    // Port → whether every socket the server has on it is bound to a loopback address.
    let mut ports_by_root: BTreeMap<u32, BTreeMap<u16, bool>> = BTreeMap::new();
    for socket in sample
        .sockets
        .iter()
        .filter(|socket| listening.contains(&socket.pid))
    {
        let root = tree.server_root(socket.pid, &listening);
        let is_loopback_only = ports_by_root
            .entry(root)
            .or_default()
            .entry(socket.port)
            .or_insert(true);
        *is_loopback_only &= socket.is_loopback;
    }
    let roots: BTreeSet<u32> = ports_by_root.keys().copied().collect();
    let connection_counts = count_connections(&sample.connections, tree, &ports_by_root);
    ports_by_root
        .into_iter()
        .filter_map(|(pid, ports)| {
            let process = tree.by_pid.get(&pid)?;
            let preset = tree.owning_preset(pid, live_leaders);
            let connection_count = connection_counts.get(&pid).copied().unwrap_or(0);
            let role = if preset.is_some() {
                ServerRole::Preset
            } else if !is_coding_agent(process)
                && is_in_default_view(process, sample.current_uid, &sample.home)
            {
                ServerRole::Leftover
            } else {
                ServerRole::Hidden
            };
            Some(Server {
                pid,
                ports: ports.keys().copied().collect(),
                loopback_only_ports: ports
                    .iter()
                    .filter(|(_, is_loopback_only)| **is_loopback_only)
                    .map(|(port, _)| *port)
                    .collect(),
                memory_bytes: tree.subtree_memory(pid, &roots),
                cpu_percent: process.cpu_percent,
                started_at: process.started_at,
                cwd: process.cwd.clone(),
                project: process.project.clone(),
                command_line: process.command_line.clone(),
                name: process.name.clone(),
                role,
                preset: preset.map(str::to_string),
                is_stoppable: role == ServerRole::Leftover
                    && stop_refusal(pid, process.uid, sample.current_uid, &sample.agent_lineage)
                        .is_none(),
                connection_count,
                // One sample knows no earlier ones; `ConnectionHistory` adds what they saw.
                last_connected_at_ms: (connection_count > 0).then_some(sample.sampled_at_ms),
                watched_since_ms: sample.sampled_at_ms,
            })
        })
        .collect()
}

/// Server PID → connections open to its ports. The client end of a connection made on the same
/// Host has a port of its own, which its process does not listen on, so it is not counted.
fn count_connections(
    connections: &[TcpConnection],
    tree: &ProcessTree,
    ports_by_root: &BTreeMap<u32, BTreeMap<u16, bool>>,
) -> HashMap<u32, u32> {
    // Processes that share a socket, as after a fork, each report the same connection.
    let mut ends_by_server: HashMap<u32, HashSet<(SocketAddr, Option<SocketAddr>)>> =
        HashMap::new();
    for connection in connections {
        let port = connection.local.port();
        if let Some(server) = tree.connected_server(connection.pid, port, ports_by_root) {
            ends_by_server
                .entry(server)
                .or_default()
                .insert((connection.local, connection.peer));
        }
    }
    ends_by_server
        .into_iter()
        .map(|(server, ends)| (server, u32::try_from(ends.len()).unwrap_or(u32::MAX)))
        .collect()
}

fn describe_presets(
    presets: &[PresetSample],
    tree: &ProcessTree,
    servers: &[Server],
) -> Vec<PresetView> {
    presets
        .iter()
        .map(|preset| {
            let definition = &preset.definition;
            let owned_servers = servers
                .iter()
                .filter(|server| server.preset.as_deref() == Some(definition.name.as_str()));
            let ports: BTreeSet<u16> = owned_servers
                .clone()
                .flat_map(|server| server.ports.iter().copied())
                .collect();
            let live_leader = preset.run.as_ref().filter(|run| is_run_live(run, tree));
            let state = match (&preset.run, live_leader) {
                (None, _) => PresetState::Stopped,
                (Some(_), Some(_)) if definition.ports.iter().all(|port| ports.contains(port)) => {
                    PresetState::Running
                }
                (Some(_), Some(_)) => PresetState::Starting,
                (Some(run), None) => PresetState::Exited {
                    code: run.exit_code,
                },
            };
            let memory_bytes = match live_leader {
                Some(run) if tree.by_pid.contains_key(&run.leader_pid) => {
                    tree.subtree_memory(run.leader_pid, &BTreeSet::new())
                }
                Some(_) => owned_servers
                    .clone()
                    .map(|server| server.memory_bytes)
                    .sum(),
                None => 0,
            };
            PresetView {
                definition: definition.clone(),
                is_defined: preset.is_defined,
                ports: ports.into_iter().collect(),
                state,
                pid: live_leader.map(|run| run.leader_pid),
                memory_bytes,
            }
        })
        .collect()
}

fn find_duplicate_groups(servers: &[Server]) -> Vec<DuplicateGroup> {
    let mut by_cwd: BTreeMap<&str, Vec<&Server>> = BTreeMap::new();
    for server in servers
        .iter()
        .filter(|server| server.role == ServerRole::Leftover)
    {
        if let Some(cwd) = server.cwd.as_deref() {
            by_cwd.entry(cwd).or_default().push(server);
        }
    }
    by_cwd
        .into_iter()
        .flat_map(|(cwd, leftovers)| {
            split_by_command(cwd, &leftovers)
                .into_iter()
                .filter(|members| members.len() >= 2)
                .map(move |members| describe_duplicate_group(cwd, members))
        })
        .collect()
}

/// A Leftover whose command cannot be compared is left out, so it is never taken for a duplicate.
fn split_by_command<'a>(cwd: &str, leftovers: &[&'a Server]) -> Vec<Vec<&'a Server>> {
    let folder_ports: BTreeSet<u16> = leftovers
        .iter()
        .flat_map(|server| server.ports.iter().copied())
        .collect();
    let mut by_command: BTreeMap<Vec<String>, Vec<&Server>> = BTreeMap::new();
    for &server in leftovers {
        if let Some(command) = comparable_command(&server.command_line, cwd, &folder_ports) {
            by_command.entry(command).or_default().push(server);
        }
    }
    by_command.into_values().collect()
}

fn describe_duplicate_group(cwd: &str, mut members: Vec<&Server>) -> DuplicateGroup {
    members.sort_by_key(|server| std::cmp::Reverse((server.started_at, server.pid)));
    DuplicateGroup {
        cwd: cwd.to_string(),
        pids: members.iter().map(|server| server.pid).collect(),
        redundant_memory_bytes: members
            .iter()
            .skip(1)
            .map(|server| server.memory_bytes)
            .sum(),
    }
}

fn summarize(
    servers: &[Server],
    presets: &[PresetView],
    duplicate_groups: &[DuplicateGroup],
) -> MemorySummary {
    let running_presets = presets.iter().filter(|preset| preset.pid.is_some());
    let leftovers = servers
        .iter()
        .filter(|server| server.role == ServerRole::Leftover);
    let leftover_total: u64 = leftovers.clone().map(|server| server.memory_bytes).sum();
    let duplicate_bytes: u64 = duplicate_groups
        .iter()
        .map(|group| group.redundant_memory_bytes)
        .sum();
    MemorySummary {
        server_count: u32::try_from(leftovers.count() + running_presets.clone().count())
            .unwrap_or(u32::MAX),
        preset_bytes: running_presets.map(|preset| preset.memory_bytes).sum(),
        leftover_bytes: leftover_total - duplicate_bytes,
        duplicate_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observation::ListenerSocket;
    use crate::protocol::Project;

    const ME: u32 = 501;
    const SOMEONE_ELSE: u32 = 0;
    const HOME: &str = "/Users/me";
    const PROJECT: &str = "/Users/me/dev/web";
    const MIB: u64 = 1024 * 1024;
    const AGENT: u32 = 77;

    fn process(pid: u32, parent_pid: u32, cwd: &str) -> ProcessSample {
        ProcessSample {
            pid,
            parent_pid: Some(parent_pid),
            uid: Some(ME),
            memory_bytes: 100 * MIB,
            cpu_percent: 1.0,
            started_at: 1_000 + u64::from(pid),
            cwd: Some(cwd.to_string()),
            project: None,
            command_line: "node ./node_modules/.bin/vite".to_string(),
            program_name: Some("node".to_string()),
            name: "node".to_string(),
            process_group: None,
        }
    }

    fn listen(pid: u32, port: u16) -> ListenerSocket {
        ListenerSocket {
            pid,
            port,
            is_loopback: false,
        }
    }

    fn listen_on_loopback(pid: u32, port: u16) -> ListenerSocket {
        ListenerSocket {
            is_loopback: true,
            ..listen(pid, port)
        }
    }

    fn sample(processes: Vec<ProcessSample>, sockets: Vec<ListenerSocket>) -> HostSample {
        HostSample {
            sampled_at_ms: 42,
            home: "/Users/me".to_string(),
            current_uid: ME,
            agent_lineage: vec![AGENT, 1],
            sockets,
            connections: Vec::new(),
            processes,
            presets: Vec::new(),
            preset_config_error: None,
        }
    }

    fn server(snapshot: &Snapshot, pid: u32) -> &Server {
        snapshot
            .servers
            .iter()
            .find(|server| server.pid == pid)
            .unwrap()
    }

    mod default_view {
        use super::*;

        #[test]
        fn shows_my_process_started_in_a_project_folder() {
            assert!(is_in_default_view(&process(10, 1, PROJECT), ME, HOME));
        }

        #[test]
        fn hides_apps_and_services_whose_working_folder_is_root() {
            assert!(!is_in_default_view(&process(10, 1, "/"), ME, HOME));
        }

        #[test]
        fn hides_user_services_whose_working_folder_is_the_home_folder() {
            assert!(!is_in_default_view(&process(10, 1, HOME), ME, HOME));
            assert!(!is_in_default_view(&process(11, 1, "/Users/me/"), ME, HOME));
        }

        #[test]
        fn hides_another_users_process() {
            let mut other = process(10, 1, PROJECT);
            other.uid = Some(SOMEONE_ELSE);

            assert!(!is_in_default_view(&other, ME, HOME));
        }

        #[test]
        fn hides_a_process_whose_folder_or_owner_is_unreadable() {
            let mut no_cwd = process(10, 1, PROJECT);
            no_cwd.cwd = None;
            let mut no_owner = process(11, 1, PROJECT);
            no_owner.uid = None;

            assert!(!is_in_default_view(&no_cwd, ME, HOME));
            assert!(!is_in_default_view(&no_owner, ME, HOME));
        }
    }

    mod presets {
        use super::*;
        use crate::observation::{PresetRun, PresetSample};
        use crate::preset::PresetDefinition;

        const LEADER: u32 = 50;

        fn preset(run: Option<PresetRun>, ports: Vec<u16>) -> PresetSample {
            PresetSample {
                definition: PresetDefinition {
                    name: "web".into(),
                    command: "pnpm dev".into(),
                    cwd: PROJECT.into(),
                    ports,
                    env: Default::default(),
                },
                is_defined: true,
                run,
            }
        }

        fn live_run() -> PresetRun {
            PresetRun {
                leader_pid: LEADER,
                started_at: 1_000 + u64::from(LEADER),
                exit_code: None,
                is_group_alive: true,
            }
        }

        /// A wrapper shell (the leader), the dev server under it and a listening grandchild.
        fn preset_host(run: Option<PresetRun>, ports: Vec<u16>) -> HostSample {
            let mut host = sample(
                vec![
                    process(LEADER, 1, PROJECT),
                    process(51, LEADER, PROJECT),
                    process(52, 51, PROJECT),
                    process(10, 1, PROJECT),
                ],
                vec![listen(51, 5173), listen(52, 24678), listen(10, 5174)],
            );
            host.presets = vec![preset(run, ports)];
            host
        }

        #[test]
        fn marks_listeners_under_a_live_leader_as_the_presets_and_keeps_them_from_leftovers() {
            let snapshot = build_snapshot(&preset_host(Some(live_run()), vec![5173]));

            let owned = server(&snapshot, 51);
            assert_eq!(owned.role, ServerRole::Preset);
            assert_eq!(owned.preset.as_deref(), Some("web"));
            assert!(!owned.is_stoppable);
            assert_eq!(server(&snapshot, 10).role, ServerRole::Leftover);
            assert!(snapshot.duplicate_groups.is_empty());
        }

        #[test]
        fn is_running_once_every_expected_port_listens() {
            let snapshot = build_snapshot(&preset_host(Some(live_run()), vec![5173]));

            let view = &snapshot.presets[0];
            assert_eq!(view.state, PresetState::Running);
            assert_eq!(view.ports, vec![5173, 24678]);
            assert_eq!(view.pid, Some(LEADER));
            assert_eq!(view.memory_bytes, 300 * MIB);
            assert_eq!(snapshot.summary.preset_bytes, 300 * MIB);
            assert_eq!(snapshot.summary.server_count, 2);
        }

        #[test]
        fn is_starting_while_an_expected_port_is_closed() {
            let snapshot = build_snapshot(&preset_host(Some(live_run()), vec![5173, 7004]));

            assert_eq!(snapshot.presets[0].state, PresetState::Starting);
        }

        #[test]
        fn has_exited_when_the_leader_is_gone_or_its_pid_was_reused() {
            let mut reused = live_run();
            reused.started_at += 1;
            reused.exit_code = Some(3);

            let snapshot = build_snapshot(&preset_host(Some(reused), vec![5173]));

            assert_eq!(
                snapshot.presets[0].state,
                PresetState::Exited { code: Some(3) }
            );
            assert_eq!(snapshot.presets[0].pid, None);
            assert_eq!(server(&snapshot, 51).role, ServerRole::Leftover);
        }

        #[test]
        fn keeps_a_server_in_its_group_after_the_leader_exited() {
            let mut orphan = process(53, 1, PROJECT);
            orphan.process_group = Some(LEADER);
            let mut host = sample(vec![orphan], vec![listen(53, 5173)]);
            host.presets = vec![preset(Some(live_run()), vec![5173])];

            let snapshot = build_snapshot(&host);

            assert_eq!(server(&snapshot, 53).role, ServerRole::Preset);
            assert_eq!(snapshot.presets[0].state, PresetState::Running);
            assert_eq!(snapshot.presets[0].memory_bytes, 100 * MIB);
        }

        #[test]
        fn has_exited_once_the_leader_and_its_group_are_gone() {
            let mut run = live_run();
            run.is_group_alive = false;
            run.exit_code = Some(0);
            let mut host = sample(vec![process(10, 1, PROJECT)], vec![listen(10, 5173)]);
            host.presets = vec![preset(Some(run), vec![5173])];

            let snapshot = build_snapshot(&host);

            assert_eq!(
                snapshot.presets[0].state,
                PresetState::Exited { code: Some(0) }
            );
            assert_eq!(server(&snapshot, 10).role, ServerRole::Leftover);
        }

        #[test]
        fn is_stopped_without_a_recorded_run() {
            let snapshot = build_snapshot(&preset_host(None, vec![5173]));

            assert_eq!(snapshot.presets[0].state, PresetState::Stopped);
            assert_eq!(snapshot.summary.preset_bytes, 0);
        }
    }

    mod coding_agents {
        use super::*;
        use crate::observation::{PresetRun, PresetSample};
        use crate::preset::PresetDefinition;

        fn session(pid: u32, parent_pid: u32, program: &str) -> ProcessSample {
            let mut session = process(pid, parent_pid, PROJECT);
            session.program_name = Some(program.to_string());
            session.name = program.to_string();
            session
        }

        #[test]
        fn hides_a_session_working_in_a_project_folder() {
            let snapshot = build_snapshot(&sample(
                vec![session(10, 1, "claude")],
                vec![listen(10, 41234)],
            ));

            let row = server(&snapshot, 10);
            assert_eq!(row.role, ServerRole::Hidden);
            assert!(!row.is_stoppable);
            assert_eq!(snapshot.summary.server_count, 0);
            assert_eq!(snapshot.summary.leftover_bytes, 0);
        }

        #[test]
        fn forms_no_duplicate_group_from_two_sessions_in_one_folder() {
            let snapshot = build_snapshot(&sample(
                vec![session(10, 1, "claude"), session(11, 1, "claude")],
                vec![listen(10, 41234), listen(11, 41235)],
            ));

            assert!(snapshot.duplicate_groups.is_empty());
        }

        #[test]
        fn keeps_a_dev_server_started_through_a_shell_as_a_leftover() {
            let snapshot = build_snapshot(&sample(
                vec![
                    session(10, 1, "claude"),
                    process(11, 10, PROJECT),
                    process(12, 11, PROJECT),
                ],
                vec![listen(10, 41234), listen(12, 5173)],
            ));

            assert_eq!(server(&snapshot, 10).role, ServerRole::Hidden);
            assert_eq!(server(&snapshot, 12).role, ServerRole::Leftover);
            assert_eq!(snapshot.summary.server_count, 1);
        }

        #[test]
        fn leaves_a_session_started_by_a_preset_to_the_preset() {
            let mut host = sample(
                vec![process(50, 1, PROJECT), session(51, 50, "claude")],
                vec![listen(51, 41234)],
            );
            host.presets = vec![PresetSample {
                definition: PresetDefinition {
                    name: "agent".into(),
                    command: "claude".into(),
                    cwd: PROJECT.into(),
                    ports: Vec::new(),
                    env: Default::default(),
                },
                is_defined: true,
                run: Some(PresetRun {
                    leader_pid: 50,
                    started_at: 1_050,
                    exit_code: None,
                    is_group_alive: true,
                }),
            }];

            let snapshot = build_snapshot(&host);

            assert_eq!(server(&snapshot, 51).role, ServerRole::Preset);
        }

        #[test]
        fn recognizes_a_session_whose_executable_is_named_after_its_version() {
            let mut versioned = session(10, 1, "claude");
            versioned.name = "2.1.337".to_string();

            let snapshot = build_snapshot(&sample(vec![versioned], vec![listen(10, 41234)]));

            assert_eq!(server(&snapshot, 10).role, ServerRole::Hidden);
        }

        #[test]
        fn hides_codex_and_the_paseo_daemon_too() {
            let snapshot = build_snapshot(&sample(
                vec![session(10, 1, "codex"), session(20, 1, "Paseo Daemon")],
                vec![listen(10, 41234), listen(20, 6767)],
            ));

            assert_eq!(server(&snapshot, 10).role, ServerRole::Hidden);
            assert_eq!(server(&snapshot, 20).role, ServerRole::Hidden);
        }

        #[test]
        fn does_not_mistake_a_program_that_only_contains_an_agent_name() {
            let snapshot = build_snapshot(&sample(
                vec![session(10, 1, "claude-proxy")],
                vec![listen(10, 8080)],
            ));

            assert_eq!(server(&snapshot, 10).role, ServerRole::Leftover);
        }
    }

    mod stopping {
        use super::*;

        #[test]
        fn allows_my_own_leftover() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT)],
                vec![listen(10, 5173)],
            ));

            assert!(server(&snapshot, 10).is_stoppable);
        }

        #[test]
        fn refuses_another_users_process_and_one_whose_owner_is_unreadable() {
            assert_eq!(
                stop_refusal(10, Some(SOMEONE_ELSE), ME, &[AGENT]),
                Some(StopRefusal::OtherUser)
            );
            assert_eq!(
                stop_refusal(10, None, ME, &[AGENT]),
                Some(StopRefusal::OtherUser)
            );
        }

        #[test]
        fn refuses_the_agent_and_its_ancestors() {
            let mut host = sample(
                vec![process(AGENT, 60, "/"), process(60, 1, PROJECT)],
                vec![listen(60, 6060)],
            );
            host.agent_lineage = vec![AGENT, 60, 1];

            let snapshot = build_snapshot(&host);

            assert_eq!(
                stop_refusal(60, Some(ME), ME, &[AGENT, 60, 1]),
                Some(StopRefusal::AgentLineage)
            );
            assert!(!server(&snapshot, 60).is_stoppable);
        }
    }

    mod servers {
        use super::*;

        #[test]
        fn gathers_every_port_of_one_process_into_one_row() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT)],
                vec![listen(10, 5173), listen(10, 24678), listen(10, 5173)],
            ));

            assert_eq!(snapshot.servers.len(), 1);
            assert_eq!(snapshot.servers[0].ports, vec![5173, 24678]);
        }

        #[test]
        fn lists_the_ports_only_the_host_itself_can_reach() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT)],
                vec![listen_on_loopback(10, 9229), listen(10, 5173)],
            ));

            assert_eq!(server(&snapshot, 10).ports, vec![5173, 9229]);
            assert_eq!(server(&snapshot, 10).loopback_only_ports, vec![9229]);
        }

        #[test]
        fn carries_the_project_of_the_process_that_holds_the_row() {
            let project = Project {
                repository: "shop".to_string(),
                path: Some("web".to_string()),
                branch: Some("fix-cart".to_string()),
                is_default_branch: false,
                is_worktree: true,
            };
            let mut in_repository = process(10, 1, PROJECT);
            in_repository.project = Some(project.clone());

            let snapshot = build_snapshot(&sample(
                vec![in_repository, process(11, 1, "/Users/me/notes")],
                vec![listen(10, 5173), listen(11, 8000)],
            ));

            assert_eq!(server(&snapshot, 10).project, Some(project));
            assert_eq!(server(&snapshot, 11).project, None);
        }

        #[test]
        fn counts_a_port_on_loopback_and_another_address_as_reachable_from_outside() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT), process(11, 10, PROJECT)],
                vec![
                    listen_on_loopback(10, 5173),
                    listen(10, 5173),
                    listen(10, 3000),
                    listen_on_loopback(11, 3000),
                ],
            ));

            assert_eq!(server(&snapshot, 10).ports, vec![3000, 5173]);
            assert!(server(&snapshot, 10).loopback_only_ports.is_empty());
        }

        #[test]
        fn counts_memory_of_the_process_and_all_its_descendants() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(10, 1, PROJECT),
                    process(11, 10, PROJECT),
                    process(12, 11, PROJECT),
                    process(20, 1, PROJECT),
                ],
                vec![listen(10, 5173)],
            ));

            assert_eq!(server(&snapshot, 10).memory_bytes, 300 * MIB);
        }

        #[test]
        fn folds_a_listening_child_into_its_listening_parent() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(10, 1, PROJECT),
                    process(11, 10, PROJECT),
                    process(12, 11, PROJECT),
                ],
                vec![listen(10, 3000), listen(11, 9229), listen(12, 9230)],
            ));

            assert_eq!(snapshot.servers.len(), 1);
            assert_eq!(server(&snapshot, 10).ports, vec![3000, 9229, 9230]);
        }

        #[test]
        fn keeps_a_server_started_under_a_listening_app_as_its_own_row() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(5, 1, "/"),
                    process(6, 5, "/"),
                    process(10, 6, PROJECT),
                ],
                vec![listen(5, 6767), listen(10, 5173)],
            ));

            assert_eq!(server(&snapshot, 10).ports, vec![5173]);
            assert_eq!(server(&snapshot, 10).role, ServerRole::Leftover);
            assert_eq!(server(&snapshot, 5).ports, vec![6767]);
        }

        #[test]
        fn keeps_servers_started_from_a_terminal_inside_a_listening_ide_apart() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(5, 1, PROJECT),
                    process(6, 5, PROJECT),
                    process(10, 6, PROJECT),
                    process(11, 6, PROJECT),
                ],
                vec![listen(5, 63342), listen(10, 5173), listen(11, 5174)],
            ));

            assert_eq!(server(&snapshot, 5).ports, vec![63342]);
            assert_eq!(server(&snapshot, 10).ports, vec![5173]);
            assert_eq!(server(&snapshot, 11).ports, vec![5174]);
        }

        #[test]
        fn stops_counting_memory_at_a_descendant_that_is_its_own_server() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(5, 1, "/"),
                    process(6, 5, "/"),
                    process(10, 6, PROJECT),
                    process(11, 10, PROJECT),
                ],
                vec![listen(5, 6767), listen(10, 5173)],
            ));

            assert_eq!(server(&snapshot, 5).memory_bytes, 200 * MIB);
            assert_eq!(server(&snapshot, 10).memory_bytes, 200 * MIB);
        }

        #[test]
        fn marks_servers_outside_the_default_view_as_hidden() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT), process(30, 1, "/")],
                vec![listen(10, 5173), listen(30, 7000)],
            ));

            assert_eq!(server(&snapshot, 10).role, ServerRole::Leftover);
            assert_eq!(server(&snapshot, 30).role, ServerRole::Hidden);
        }

        #[test]
        fn skips_a_socket_whose_process_already_exited() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT)],
                vec![listen(99, 8080)],
            ));

            assert!(snapshot.servers.is_empty());
        }

        #[test]
        fn survives_a_parent_cycle_in_the_process_table() {
            let mut first = process(10, 20, PROJECT);
            first.parent_pid = Some(20);
            let second = process(20, 10, PROJECT);

            let snapshot = build_snapshot(&sample(vec![first, second], vec![listen(10, 5173)]));

            assert_eq!(snapshot.servers.len(), 1);
        }
    }

    mod connections {
        use super::*;

        fn connect(pid: u32, local: &str, peer: &str) -> TcpConnection {
            TcpConnection {
                pid,
                local: local.parse().unwrap(),
                peer: Some(peer.parse().unwrap()),
            }
        }

        fn counts(
            processes: Vec<ProcessSample>,
            sockets: Vec<ListenerSocket>,
            connections: Vec<TcpConnection>,
        ) -> Vec<(u32, u32)> {
            let mut host = sample(processes, sockets);
            host.connections = connections;
            build_snapshot(&host)
                .servers
                .iter()
                .map(|server| (server.pid, server.connection_count))
                .collect()
        }

        #[test]
        fn counts_each_client_of_every_port_and_marks_them_as_just_seen() {
            let mut host = sample(
                vec![process(10, 1, PROJECT), process(20, 1, PROJECT)],
                vec![listen(10, 5173), listen(10, 24678), listen(20, 3000)],
            );
            host.connections = vec![
                connect(10, "127.0.0.1:5173", "127.0.0.1:60001"),
                connect(10, "127.0.0.1:5173", "127.0.0.1:60002"),
                connect(10, "[::1]:24678", "[::1]:60001"),
            ];

            let snapshot = build_snapshot(&host);

            assert_eq!(server(&snapshot, 10).connection_count, 3);
            assert_eq!(server(&snapshot, 10).last_connected_at_ms, Some(42));
            assert_eq!(server(&snapshot, 20).connection_count, 0);
            assert_eq!(server(&snapshot, 20).last_connected_at_ms, None);
            assert_eq!(server(&snapshot, 20).watched_since_ms, 42);
        }

        #[test]
        fn ignores_the_client_end_on_the_same_host() {
            let counted = counts(
                vec![process(10, 1, PROJECT), process(20, 1, PROJECT)],
                vec![listen(10, 5173), listen(20, 3000)],
                vec![
                    connect(10, "127.0.0.1:5173", "127.0.0.1:60001"),
                    connect(20, "127.0.0.1:60001", "127.0.0.1:5173"),
                ],
            );

            assert_eq!(counted, vec![(10, 1), (20, 0)]);
        }

        #[test]
        fn tells_servers_sharing_one_port_apart_by_process() {
            let counted = counts(
                vec![process(10, 1, PROJECT), process(20, 1, PROJECT)],
                vec![listen(10, 5173), listen(20, 5173)],
                vec![connect(20, "127.0.0.1:5173", "127.0.0.1:60001")],
            );

            assert_eq!(counted, vec![(10, 0), (20, 1)]);
        }

        #[test]
        fn counts_what_a_worker_holds_for_the_server_that_started_it_once() {
            let counted = counts(
                vec![
                    process(10, 1, PROJECT),
                    process(11, 10, PROJECT),
                    process(12, 11, PROJECT),
                ],
                vec![listen(10, 5173)],
                vec![
                    connect(12, "127.0.0.1:5173", "127.0.0.1:60001"),
                    connect(11, "127.0.0.1:5173", "127.0.0.1:60001"),
                ],
            );

            assert_eq!(counted, vec![(10, 1)]);
        }

        #[test]
        fn counts_what_a_sibling_worker_holds_for_the_only_server_on_the_port() {
            let processes = || {
                vec![
                    process(9, 1, PROJECT),
                    process(10, 9, PROJECT),
                    process(11, 9, PROJECT),
                    process(20, 1, PROJECT),
                ]
            };
            let held_by_sibling = || vec![connect(10, "127.0.0.1:8000", "127.0.0.1:60001")];

            assert_eq!(
                counts(
                    processes(),
                    vec![listen(11, 8000), listen(20, 3000)],
                    held_by_sibling()
                ),
                vec![(11, 1), (20, 0)]
            );
            assert_eq!(
                counts(
                    processes(),
                    vec![listen(11, 8000), listen(20, 8000)],
                    held_by_sibling()
                ),
                vec![(11, 0), (20, 0)]
            );
        }
    }

    mod duplicate_groups {
        use super::*;

        #[test]
        fn groups_leftovers_from_the_same_folder_newest_first() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(10, 1, PROJECT),
                    process(12, 1, PROJECT),
                    process(11, 1, PROJECT),
                ],
                vec![listen(10, 5173), listen(11, 5174), listen(12, 5175)],
            ));

            assert_eq!(snapshot.duplicate_groups.len(), 1);
            let group = &snapshot.duplicate_groups[0];
            assert_eq!(group.cwd, PROJECT);
            assert_eq!(group.pids, vec![12, 11, 10]);
            assert_eq!(group.redundant_memory_bytes, 200 * MIB);
        }

        fn running(pid: u32, command_line: &str) -> ProcessSample {
            let mut process = process(pid, 1, PROJECT);
            process.command_line = command_line.to_string();
            process
        }

        fn grouped_pids(snapshot: &Snapshot) -> Vec<Vec<u32>> {
            snapshot
                .duplicate_groups
                .iter()
                .map(|group| group.pids.clone())
                .collect()
        }

        #[test]
        fn keeps_different_servers_of_one_folder_apart() {
            let snapshot = build_snapshot(&sample(
                vec![
                    running(10, "node ./node_modules/.bin/vite"),
                    running(11, "node ./node_modules/.bin/tsx server"),
                    running(12, "node ./node_modules/.bin/storybook dev"),
                ],
                vec![listen(10, 5173), listen(11, 3000), listen(12, 6006)],
            ));

            assert!(snapshot.duplicate_groups.is_empty());
            assert_eq!(snapshot.summary.duplicate_bytes, 0);
            assert_eq!(snapshot.summary.leftover_bytes, 300 * MIB);
        }

        #[test]
        fn groups_copies_of_one_command_given_different_ports_and_paths() {
            let snapshot = build_snapshot(&sample(
                vec![
                    running(10, "node ./node_modules/.bin/vite --port 5173"),
                    running(11, "node /abs/vite/bin/vite.js --port=5174"),
                    running(12, "node ./node_modules/.bin/vite"),
                ],
                vec![listen(10, 5173), listen(11, 5174), listen(12, 5175)],
            ));

            assert_eq!(grouped_pids(&snapshot), vec![vec![12, 11, 10]]);
        }

        /// The second and third were given a taken port and moved on to the next free one.
        #[test]
        fn groups_copies_given_one_positional_port_but_pushed_to_others() {
            let snapshot = build_snapshot(&sample(
                vec![
                    running(10, "node serve.js 8000"),
                    running(11, "node serve.js 8000"),
                    running(12, "node serve.js 8001"),
                ],
                vec![listen(10, 8000), listen(11, 8001), listen(12, 8002)],
            ));

            assert_eq!(grouped_pids(&snapshot), vec![vec![12, 11, 10]]);
        }

        #[test]
        fn forms_one_group_per_command_in_one_folder() {
            let snapshot = build_snapshot(&sample(
                vec![
                    running(10, "node ./node_modules/.bin/vite"),
                    running(11, "node ./node_modules/.bin/tsx server"),
                    running(12, "node ./node_modules/.bin/vite"),
                    running(13, "node ./node_modules/.bin/tsx server"),
                ],
                vec![
                    listen(10, 5173),
                    listen(11, 3000),
                    listen(12, 5174),
                    listen(13, 3001),
                ],
            ));

            let groups: BTreeSet<Vec<u32>> = grouped_pids(&snapshot).into_iter().collect();
            assert_eq!(groups, BTreeSet::from([vec![12, 10], vec![13, 11]]));
            assert_eq!(snapshot.summary.duplicate_bytes, 200 * MIB);
        }

        #[test]
        fn never_groups_servers_whose_commands_are_unreadable() {
            let snapshot = build_snapshot(&sample(
                vec![running(10, ""), running(11, "")],
                vec![listen(10, 5173), listen(11, 5174)],
            ));

            assert!(snapshot.duplicate_groups.is_empty());
        }

        #[test]
        fn counts_an_ancestor_and_its_descendant_as_one_server() {
            let snapshot = build_snapshot(&sample(
                vec![process(10, 1, PROJECT), process(11, 10, PROJECT)],
                vec![listen(10, 3000), listen(11, 3001)],
            ));

            assert!(snapshot.duplicate_groups.is_empty());
        }

        #[test]
        fn ignores_a_single_leftover_and_hidden_servers() {
            let mut hidden = process(11, 1, PROJECT);
            hidden.uid = Some(SOMEONE_ELSE);

            let snapshot = build_snapshot(&sample(
                vec![
                    process(10, 1, PROJECT),
                    hidden,
                    process(12, 1, "/Users/me/dev/api"),
                ],
                vec![listen(10, 5173), listen(11, 5174), listen(12, 9001)],
            ));

            assert!(snapshot.duplicate_groups.is_empty());
        }
    }

    mod summary {
        use super::*;

        #[test]
        fn splits_leftover_memory_from_the_redundant_duplicates() {
            let snapshot = build_snapshot(&sample(
                vec![
                    process(10, 1, PROJECT),
                    process(11, 1, PROJECT),
                    process(12, 1, "/Users/me/dev/api"),
                    process(30, 1, "/"),
                ],
                vec![
                    listen(10, 5173),
                    listen(11, 5174),
                    listen(12, 9001),
                    listen(30, 7000),
                ],
            ));

            assert_eq!(
                snapshot.summary,
                MemorySummary {
                    server_count: 3,
                    preset_bytes: 0,
                    leftover_bytes: 200 * MIB,
                    duplicate_bytes: 100 * MIB,
                }
            );
        }
    }
}
