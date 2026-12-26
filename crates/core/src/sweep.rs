//! Picks the Leftovers a Sweep stops.

use std::collections::{BTreeSet, HashMap};

use crate::protocol::{Server, ServerRole, Snapshot, SweepPlan, SweepSelection};

/// Only stoppable Leftovers qualify, so a Preset's server, another user's process and the Agent
/// with its ancestors are never targets, whatever the selection names.
pub fn plan_sweep(snapshot: &Snapshot, selection: &SweepSelection) -> SweepPlan {
    let sweepable: HashMap<u32, &Server> = snapshot
        .servers
        .iter()
        .filter(|server| is_sweepable(server))
        .map(|server| (server.pid, server))
        .collect();
    let chosen: BTreeSet<u32> = match selection {
        // Goal: the copy left running is one the user can stop, so a group never loses all of
        // the user's own copies to a newer one the Agent may not touch.
        SweepSelection::KeepNewest { pids } => snapshot
            .duplicate_groups
            .iter()
            .flat_map(|group| {
                group
                    .pids
                    .iter()
                    .filter(|pid| sweepable.contains_key(pid))
                    .skip(1)
                    .copied()
            })
            .filter(|pid| pids.as_ref().is_none_or(|pids| pids.contains(pid)))
            .collect(),
        // A checked process whose PID now belongs to a process with another start time is dropped.
        SweepSelection::Checked { targets } => targets
            .iter()
            .filter(|target| {
                sweepable
                    .get(&target.pid)
                    .is_some_and(|server| server.started_at == target.started_at)
            })
            .map(|target| target.pid)
            .collect(),
    };
    let targets: Vec<Server> = chosen
        .iter()
        .filter_map(|pid| sweepable.get(pid).map(|server| (*server).clone()))
        .collect();
    SweepPlan {
        sampled_at_ms: snapshot.sampled_at_ms,
        freed_memory_bytes: targets.iter().map(|server| server.memory_bytes).sum(),
        targets,
    }
}

fn is_sweepable(server: &Server) -> bool {
    server.role == ServerRole::Leftover && server.is_stoppable
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::build_snapshot;
    use crate::observation::{HostSample, ListenerSocket, PresetRun, PresetSample, ProcessSample};
    use crate::preset::PresetDefinition;
    use crate::protocol::StopRequest;

    const ME: u32 = 501;
    const AGENT: u32 = 77;
    const WEB: &str = "/Users/me/dev/web";
    const API: &str = "/Users/me/dev/api";
    const MIB: u64 = 1024 * 1024;

    fn process(pid: u32, cwd: &str) -> ProcessSample {
        ProcessSample {
            pid,
            parent_pid: Some(1),
            uid: Some(ME),
            memory_bytes: 100 * MIB,
            cpu_percent: 0.0,
            started_at: 1_000 + u64::from(pid),
            cwd: Some(cwd.to_string()),
            project: None,
            command_line: "node vite".to_string(),
            program_name: Some("node".to_string()),
            name: "node".to_string(),
            process_group: None,
        }
    }

    /// Web runs three copies (10 oldest, 12 newest), the API two (20, 21).
    fn host(processes: Vec<ProcessSample>) -> HostSample {
        let sockets = processes
            .iter()
            .map(|process| ListenerSocket {
                pid: process.pid,
                port: u16::try_from(process.pid).unwrap() + 5000,
                is_loopback: false,
            })
            .collect();
        HostSample {
            sampled_at_ms: 1,
            home: "/Users/me".into(),
            current_uid: ME,
            agent_lineage: vec![AGENT, 1],
            sockets,
            connections: Vec::new(),
            processes,
            presets: Vec::new(),
            preset_config_error: None,
        }
    }

    fn standard_host() -> HostSample {
        host(vec![
            process(10, WEB),
            process(11, WEB),
            process(12, WEB),
            process(20, API),
            process(21, API),
        ])
    }

    /// As the table window sends a checked row: its PID and the start time it showed.
    fn checked(pid: u32) -> StopRequest {
        StopRequest {
            pid,
            started_at: 1_000 + u64::from(pid),
        }
    }

    fn target_pids(plan: &SweepPlan) -> Vec<u32> {
        plan.targets.iter().map(|server| server.pid).collect()
    }

    mod keep_newest {
        use super::*;

        #[test]
        fn stops_all_but_the_newest_of_every_group() {
            let snapshot = build_snapshot(&standard_host());

            let plan = plan_sweep(&snapshot, &SweepSelection::KeepNewest { pids: None });

            assert_eq!(target_pids(&plan), vec![10, 11, 20]);
            assert_eq!(plan.freed_memory_bytes, 300 * MIB);
        }

        #[test]
        fn leaves_the_other_group_of_the_same_folder_alone_when_given_one_groups_pids() {
            let mut servers = vec![
                process(10, WEB),
                process(11, WEB),
                process(20, WEB),
                process(21, WEB),
            ];
            for api in &mut servers[2..] {
                api.command_line = "node tsx server".to_string();
            }

            let plan = plan_sweep(
                &build_snapshot(&host(servers)),
                &SweepSelection::KeepNewest {
                    pids: Some(vec![21, 20]),
                },
            );

            assert_eq!(target_pids(&plan), vec![20]);
        }

        #[test]
        fn keeps_a_copy_started_after_the_user_saw_the_group() {
            let snapshot = build_snapshot(&standard_host());

            let plan = plan_sweep(
                &snapshot,
                &SweepSelection::KeepNewest {
                    pids: Some(vec![11, 10]),
                },
            );

            assert_eq!(target_pids(&plan), vec![10, 11]);
        }

        #[test]
        fn keeps_the_newest_stoppable_copy_when_the_newest_is_the_agent() {
            let mut agent = process(AGENT, WEB);
            agent.started_at = 9_999;

            let plan = plan_sweep(
                &build_snapshot(&host(vec![agent, process(10, WEB), process(11, WEB)])),
                &SweepSelection::KeepNewest { pids: None },
            );

            assert_eq!(target_pids(&plan), vec![10]);
        }

        #[test]
        fn never_targets_the_agent_or_its_ancestors_even_in_a_group() {
            let mut sample = host(vec![process(AGENT, WEB), process(78, WEB)]);
            sample.processes[0].started_at = 1;

            let plan = plan_sweep(
                &build_snapshot(&sample),
                &SweepSelection::KeepNewest { pids: None },
            );

            assert!(plan.targets.is_empty());
        }
    }

    mod checked {
        use super::*;

        #[test]
        fn stops_the_checked_leftovers_once_each() {
            let snapshot = build_snapshot(&standard_host());

            let plan = plan_sweep(
                &snapshot,
                &SweepSelection::Checked {
                    targets: vec![checked(21), checked(10), checked(21), checked(999)],
                },
            );

            assert_eq!(target_pids(&plan), vec![10, 21]);
        }

        #[test]
        fn drops_a_checked_pid_that_now_has_another_start_time() {
            let snapshot = build_snapshot(&standard_host());
            let mut reused = checked(10);
            reused.started_at -= 1;

            let plan = plan_sweep(
                &snapshot,
                &SweepSelection::Checked {
                    targets: vec![reused, checked(11)],
                },
            );

            assert_eq!(target_pids(&plan), vec![11]);
        }

        #[test]
        fn skips_another_users_process_and_a_presets_server() {
            let mut other = process(30, WEB);
            other.uid = Some(0);
            let mut sample = host(vec![process(10, WEB), other, process(40, API)]);
            sample.presets = vec![PresetSample {
                definition: PresetDefinition {
                    name: "api".into(),
                    command: "pnpm dev".into(),
                    cwd: API.into(),
                    ports: Vec::new(),
                    env: Default::default(),
                },
                is_defined: true,
                run: Some(PresetRun {
                    leader_pid: 40,
                    started_at: 1_040,
                    exit_code: None,
                    is_group_alive: true,
                }),
            }];

            let plan = plan_sweep(
                &build_snapshot(&sample),
                &SweepSelection::Checked {
                    targets: vec![checked(10), checked(30), checked(40)],
                },
            );

            assert_eq!(target_pids(&plan), vec![10]);
        }
    }
}
