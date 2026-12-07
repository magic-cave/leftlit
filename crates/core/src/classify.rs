//! Turns a raw Host sample into the servers, Duplicate groups and memory summary the app shows.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::observation::{HostSample, ProcessSample};
use crate::protocol::{DuplicateGroup, MemorySummary, Server, ServerRole, Snapshot};

/// macOS apps and system services run with `/` as their working folder; dev servers do not.
const SYSTEM_CWD: &str = "/";

pub fn build_snapshot(sample: &HostSample) -> Snapshot {
    let tree = ProcessTree::new(&sample.processes);
    let servers = collect_servers(sample, &tree);
    let duplicate_groups = find_duplicate_groups(&servers);
    let summary = summarize(&servers, &duplicate_groups);
    Snapshot {
        sampled_at_ms: sample.sampled_at_ms,
        home: sample.home.clone(),
        sampling_error: None,
        servers,
        duplicate_groups,
        summary,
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

pub fn is_in_default_view(process: &ProcessSample, current_uid: u32) -> bool {
    process.uid == Some(current_uid) && process.cwd.as_deref().is_some_and(|cwd| cwd != SYSTEM_CWD)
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

fn collect_servers(sample: &HostSample, tree: &ProcessTree) -> Vec<Server> {
    let listening: BTreeSet<u32> = sample
        .sockets
        .iter()
        .map(|socket| socket.pid)
        .filter(|pid| tree.by_pid.contains_key(pid))
        .collect();
    let mut ports_by_root: BTreeMap<u32, BTreeSet<u16>> = BTreeMap::new();
    for socket in sample
        .sockets
        .iter()
        .filter(|socket| listening.contains(&socket.pid))
    {
        let root = tree.server_root(socket.pid, &listening);
        ports_by_root.entry(root).or_default().insert(socket.port);
    }
    let roots: BTreeSet<u32> = ports_by_root.keys().copied().collect();
    ports_by_root
        .into_iter()
        .filter_map(|(pid, ports)| {
            let process = tree.by_pid.get(&pid)?;
            Some(Server {
                pid,
                ports: ports.into_iter().collect(),
                memory_bytes: tree.subtree_memory(pid, &roots),
                cpu_percent: process.cpu_percent,
                started_at: process.started_at,
                cwd: process.cwd.clone(),
                command_line: process.command_line.clone(),
                name: process.name.clone(),
                role: if is_in_default_view(process, sample.current_uid) {
                    ServerRole::Leftover
                } else {
                    ServerRole::Hidden
                },
                is_stoppable: stop_refusal(
                    pid,
                    process.uid,
                    sample.current_uid,
                    &sample.agent_lineage,
                )
                .is_none(),
            })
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
        .filter(|(_, members)| members.len() >= 2)
        .map(|(cwd, mut members)| {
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
        })
        .collect()
}

fn summarize(servers: &[Server], duplicate_groups: &[DuplicateGroup]) -> MemorySummary {
    let leftovers = servers
        .iter()
        .filter(|server| server.role == ServerRole::Leftover);
    let leftover_total: u64 = leftovers.clone().map(|server| server.memory_bytes).sum();
    let duplicate_bytes: u64 = duplicate_groups
        .iter()
        .map(|group| group.redundant_memory_bytes)
        .sum();
    MemorySummary {
        server_count: u32::try_from(leftovers.count()).unwrap_or(u32::MAX),
        preset_bytes: 0,
        leftover_bytes: leftover_total - duplicate_bytes,
        duplicate_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observation::ListenerSocket;

    const ME: u32 = 501;
    const SOMEONE_ELSE: u32 = 0;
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
            command_line: format!("node vite --pid {pid}"),
            name: "node".to_string(),
        }
    }

    fn listen(pid: u32, port: u16) -> ListenerSocket {
        ListenerSocket { pid, port }
    }

    fn sample(processes: Vec<ProcessSample>, sockets: Vec<ListenerSocket>) -> HostSample {
        HostSample {
            sampled_at_ms: 42,
            home: "/Users/me".to_string(),
            current_uid: ME,
            agent_lineage: vec![AGENT, 1],
            sockets,
            processes,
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
            assert!(is_in_default_view(&process(10, 1, PROJECT), ME));
        }

        #[test]
        fn hides_apps_and_services_whose_working_folder_is_root() {
            assert!(!is_in_default_view(&process(10, 1, "/"), ME));
        }

        #[test]
        fn hides_another_users_process() {
            let mut other = process(10, 1, PROJECT);
            other.uid = Some(SOMEONE_ELSE);

            assert!(!is_in_default_view(&other, ME));
        }

        #[test]
        fn hides_a_process_whose_folder_or_owner_is_unreadable() {
            let mut no_cwd = process(10, 1, PROJECT);
            no_cwd.cwd = None;
            let mut no_owner = process(11, 1, PROJECT);
            no_owner.uid = None;

            assert!(!is_in_default_view(&no_cwd, ME));
            assert!(!is_in_default_view(&no_owner, ME));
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
