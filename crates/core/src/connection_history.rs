//! Remembers, from one sample to the next, when each server was last seen with a connection.

use std::collections::HashMap;
use std::mem;

use crate::protocol::Server;

/// Kept in memory only, so it starts over with the Agent.
#[derive(Debug, Default)]
pub struct ConnectionHistory {
    by_process: HashMap<ProcessKey, Watch>,
}

/// The start time tells a process from a later one that reused its PID.
#[derive(Debug, PartialEq, Eq, Hash)]
struct ProcessKey {
    pid: u32,
    started_at: u64,
}

#[derive(Debug)]
struct Watch {
    since_ms: u64,
    last_connected_at_ms: Option<u64>,
}

impl ConnectionHistory {
    /// Adds what earlier samples saw to the servers of the latest one, and remembers the result.
    /// Servers that are gone are forgotten.
    pub fn carry_over(&mut self, servers: &mut [Server]) {
        let mut earlier = mem::take(&mut self.by_process);
        for server in servers {
            let key = ProcessKey {
                pid: server.pid,
                started_at: server.started_at,
            };
            if let Some(watch) = earlier.remove(&key) {
                server.watched_since_ms = watch.since_ms;
                server.last_connected_at_ms =
                    server.last_connected_at_ms.or(watch.last_connected_at_ms);
            }
            self.by_process.insert(
                key,
                Watch {
                    since_ms: server.watched_since_ms,
                    last_connected_at_ms: server.last_connected_at_ms,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ServerRole;

    const STARTED_AT: u64 = 1_700_000_000;

    /// As one sample on its own describes a server.
    fn sampled(at_ms: u64, started_at: u64, connection_count: u32) -> Server {
        Server {
            pid: 10,
            ports: vec![5173],
            loopback_only_ports: Vec::new(),
            memory_bytes: 0,
            cpu_percent: 0.0,
            started_at,
            cwd: None,
            project: None,
            command_line: "node vite".to_string(),
            name: "node".to_string(),
            role: ServerRole::Leftover,
            preset: None,
            is_stoppable: true,
            connection_count,
            last_connected_at_ms: (connection_count > 0).then_some(at_ms),
            watched_since_ms: at_ms,
        }
    }

    /// `(watched_since_ms, last_connected_at_ms)` after the sample joined the history.
    fn record(history: &mut ConnectionHistory, server: Server) -> (u64, Option<u64>) {
        let mut servers = [server];
        history.carry_over(&mut servers);
        (servers[0].watched_since_ms, servers[0].last_connected_at_ms)
    }

    #[test]
    fn keeps_when_the_last_connection_was_seen_after_it_closed() {
        let mut history = ConnectionHistory::default();

        assert_eq!(
            record(&mut history, sampled(1_000, STARTED_AT, 0)),
            (1_000, None)
        );
        assert_eq!(
            record(&mut history, sampled(3_000, STARTED_AT, 2)),
            (1_000, Some(3_000))
        );
        assert_eq!(
            record(&mut history, sampled(5_000, STARTED_AT, 1)),
            (1_000, Some(5_000))
        );
        assert_eq!(
            record(&mut history, sampled(7_000, STARTED_AT, 0)),
            (1_000, Some(5_000))
        );
    }

    #[test]
    fn starts_over_for_a_process_that_reused_the_pid() {
        let mut history = ConnectionHistory::default();
        record(&mut history, sampled(1_000, STARTED_AT, 1));

        assert_eq!(
            record(&mut history, sampled(3_000, STARTED_AT + 60, 0)),
            (3_000, None)
        );
    }

    #[test]
    fn forgets_a_server_that_is_gone() {
        let mut history = ConnectionHistory::default();
        record(&mut history, sampled(1_000, STARTED_AT, 1));

        history.carry_over(&mut []);

        assert!(history.by_process.is_empty());
    }
}
