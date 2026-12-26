//! Reads the connections of chosen processes with the `lsof` that ships with macOS, whose
//! `libproc` cannot be called without unsafe code.

use std::collections::BTreeSet;
use std::io;
use std::process::{Command, Stdio};

use leftlit_core::observation::TcpConnection;

const LSOF: &str = "/usr/sbin/lsof";
const PID_FIELD: &str = "p";
const NAME_FIELD: &str = "n";

/// `lsof` also exits with 1 when one of the processes is gone, so what it printed counts
/// whatever its exit status is.
pub fn connections_of(pids: &BTreeSet<u32>) -> io::Result<Vec<TcpConnection>> {
    let pid_list = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let output = Command::new(LSOF)
        .args(["-a", "-nP", "-iTCP", "-sTCP:ESTABLISHED", "-Fpn", "-p"])
        .arg(pid_list)
        .stdin(Stdio::null())
        .output()?;
    Ok(parse_connections(&String::from_utf8_lossy(&output.stdout)))
}

/// Parses `lsof -Fpn` output: a `p` line starts each process, and an `n` line names each of its
/// connections as `local->peer`.
fn parse_connections(text: &str) -> Vec<TcpConnection> {
    let mut owner = None;
    let mut connections = Vec::new();
    for line in text.lines() {
        if let Some(pid) = line.strip_prefix(PID_FIELD) {
            owner = pid.parse().ok();
        } else if let Some(name) = line.strip_prefix(NAME_FIELD) {
            connections.extend(owner.and_then(|pid| parse_connection(pid, name)));
        }
    }
    connections
}

fn parse_connection(pid: u32, name: &str) -> Option<TcpConnection> {
    let (local, peer) = name.split_once("->")?;
    Some(TcpConnection {
        pid,
        local: local.parse().ok()?,
        peer: Some(peer.parse().ok()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(pid: u32, local: &str, peer: &str) -> TcpConnection {
        TcpConnection {
            pid,
            local: local.parse().unwrap(),
            peer: Some(peer.parse().unwrap()),
        }
    }

    #[test]
    fn reads_every_connection_under_the_process_that_holds_it() {
        let output = "p563
f21
n127.0.0.1:5173->127.0.0.1:61001
f22
n127.0.0.1:5173->127.0.0.1:61002
p570
f9
n[::1]:3000->[::1]:61003
";

        assert_eq!(
            parse_connections(output),
            vec![
                connection(563, "127.0.0.1:5173", "127.0.0.1:61001"),
                connection(563, "127.0.0.1:5173", "127.0.0.1:61002"),
                connection(570, "[::1]:3000", "[::1]:61003"),
            ]
        );
    }

    #[test]
    fn skips_names_that_are_not_a_connection() {
        assert!(parse_connections("p563\nf21\nn*:5173\nf22\nn/dev/null\n").is_empty());
        assert!(parse_connections("n127.0.0.1:5173->127.0.0.1:61001\n").is_empty());
        assert!(parse_connections("").is_empty());
    }
}
