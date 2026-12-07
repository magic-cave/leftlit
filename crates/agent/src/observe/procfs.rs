//! Reads TCP listeners straight from Linux `/proc`, without the listener library.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use leftlit_core::observation::{ListenerSocket, ListenerSource, ListenerSourceError};

const TCP_TABLES: [&str; 2] = ["net/tcp", "net/tcp6"];
const LISTEN_STATE: &str = "0A";
const SOCKET_LINK_PREFIX: &str = "socket:[";

pub struct ProcListeners {
    root: PathBuf,
}

impl Default for ProcListeners {
    fn default() -> Self {
        Self {
            root: PathBuf::from("/proc"),
        }
    }
}

impl ListenerSource for ProcListeners {
    fn list_listeners(&self) -> Result<Vec<ListenerSocket>, ListenerSourceError> {
        let mut port_by_inode = HashMap::new();
        for table in TCP_TABLES {
            let path = self.root.join(table);
            match fs::read_to_string(&path) {
                Ok(text) => port_by_inode.extend(parse_listening_sockets(&text)),
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound && table.ends_with('6') => {}
                Err(error) => return Err(format!("cannot read {}: {error}", path.display()).into()),
            }
        }
        self.match_owners(&port_by_inode)
    }
}

impl ProcListeners {
    /// Other users' fd folders are unreadable; their sockets are skipped, as with the library.
    fn match_owners(
        &self,
        port_by_inode: &HashMap<u64, u16>,
    ) -> Result<Vec<ListenerSocket>, ListenerSourceError> {
        let entries = fs::read_dir(&self.root)
            .map_err(|error| format!("cannot list {}: {error}", self.root.display()))?;
        let mut sockets = Vec::new();
        for pid in entries.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<u32>().ok())
        {
            let Ok(fds) = fs::read_dir(self.root.join(pid.to_string()).join("fd")) else {
                continue;
            };
            for fd in fds.filter_map(Result::ok) {
                let Some(inode) = fs::read_link(fd.path())
                    .ok()
                    .and_then(|target| socket_inode(&target.to_string_lossy()))
                else {
                    continue;
                };
                if let Some(&port) = port_by_inode.get(&inode) {
                    sockets.push(ListenerSocket { pid, port });
                }
            }
        }
        Ok(sockets)
    }
}

/// Parses `/proc/net/tcp`-format text into `inode → port` for sockets in the LISTEN state.
fn parse_listening_sockets(text: &str) -> HashMap<u64, u16> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let local_address = fields.get(1)?;
            if *fields.get(3)? != LISTEN_STATE {
                return None;
            }
            let port = u16::from_str_radix(local_address.rsplit(':').next()?, 16).ok()?;
            let inode = fields.get(9)?.parse::<u64>().ok()?;
            Some((inode, port))
        })
        .collect()
}

fn socket_inode(link_target: &str) -> Option<u64> {
    link_target
        .strip_prefix(SOCKET_LINK_PREFIX)?
        .strip_suffix(']')?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCP_TABLE: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 41234 1 0000000000000000 100 0 0 10 0
   1: 0100007F:1F90 0100007F:D2F0 01 00000000:00000000 00:00000000 00000000  1000        0 41299 1 0000000000000000 20 4 30 10 -1
";

    #[test]
    fn keeps_only_listening_sockets_with_their_ports() {
        assert_eq!(
            parse_listening_sockets(TCP_TABLE),
            HashMap::from([(41234, 5173)])
        );
    }

    #[test]
    fn reads_the_inode_from_a_socket_link() {
        assert_eq!(socket_inode("socket:[41234]"), Some(41234));
        assert_eq!(socket_inode("/dev/null"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_a_port_this_process_listens_on() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let sockets = ProcListeners::default().list_listeners().unwrap();

        assert!(sockets.contains(&ListenerSocket {
            pid: std::process::id(),
            port
        }));
    }
}
