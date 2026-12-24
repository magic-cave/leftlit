//! Reads TCP listeners straight from Linux `/proc`, without the listener library.

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use leftlit_core::observation::{ListenerSocket, ListenerSource, ListenerSourceError};

const TCP_TABLES: [&str; 2] = ["net/tcp", "net/tcp6"];
const LISTEN_STATE: &str = "0A";
const SOCKET_LINK_PREFIX: &str = "socket:[";
const HEX_DIGITS_PER_WORD: usize = 8;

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
        let mut address_by_inode = HashMap::new();
        for table in TCP_TABLES {
            let path = self.root.join(table);
            match fs::read_to_string(&path) {
                Ok(text) => address_by_inode.extend(parse_listening_sockets(&text)),
                Err(error)
                    if error.kind() == std::io::ErrorKind::NotFound && table.ends_with('6') => {}
                Err(error) => return Err(format!("cannot read {}: {error}", path.display()).into()),
            }
        }
        self.match_owners(&address_by_inode)
    }
}

impl ProcListeners {
    /// Other users' fd folders are unreadable; their sockets are skipped, as with the library.
    fn match_owners(
        &self,
        address_by_inode: &HashMap<u64, SocketAddr>,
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
                if let Some(&address) = address_by_inode.get(&inode) {
                    sockets.push(ListenerSocket::new(pid, address));
                }
            }
        }
        Ok(sockets)
    }
}

/// Parses `/proc/net/tcp`-format text into `inode → local address` for sockets in the LISTEN
/// state.
fn parse_listening_sockets(text: &str) -> HashMap<u64, SocketAddr> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (address, port) = fields.get(1)?.split_once(':')?;
            if *fields.get(3)? != LISTEN_STATE {
                return None;
            }
            let port = u16::from_str_radix(port, 16).ok()?;
            let inode = fields.get(9)?.parse::<u64>().ok()?;
            Some((inode, SocketAddr::new(parse_address(address)?, port)))
        })
        .collect()
}

/// The kernel prints an address as 32-bit words in the Host's own byte order: one for IPv4,
/// four for IPv6.
fn parse_address(hex: &str) -> Option<IpAddr> {
    let mut bytes = Vec::with_capacity(size_of::<u128>());
    for start in (0..hex.len()).step_by(HEX_DIGITS_PER_WORD) {
        let word = hex.get(start..start + HEX_DIGITS_PER_WORD)?;
        bytes.extend(u32::from_str_radix(word, 16).ok()?.to_ne_bytes());
    }
    if let Ok(v4) = <[u8; 4]>::try_from(bytes.as_slice()) {
        return Some(Ipv4Addr::from(v4).into());
    }
    let v6 = <[u8; 16]>::try_from(bytes.as_slice()).ok()?;
    Some(IpAddr::from(v6))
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
    fn keeps_only_listening_sockets_with_their_addresses() {
        assert_eq!(
            parse_listening_sockets(TCP_TABLE),
            HashMap::from([(41234, "127.0.0.1:5173".parse().unwrap())])
        );
    }

    #[test]
    fn tells_loopback_addresses_from_ones_reachable_from_outside() {
        let cases = [
            ("0100007F", "127.0.0.1", true),
            ("00000000", "0.0.0.0", false),
            ("07004064", "100.64.0.7", false),
            ("00000000000000000000000001000000", "::1", true),
            ("00000000000000000000000000000000", "::", false),
            (
                "0000000000000000FFFF00000A01007F",
                "::ffff:127.0.1.10",
                true,
            ),
        ];

        for (hex, address, is_loopback) in cases {
            let parsed = parse_address(hex).unwrap();
            assert_eq!(parsed, address.parse::<IpAddr>().unwrap());
            let socket = ListenerSocket::new(10, SocketAddr::new(parsed, 5173));
            assert_eq!(socket.is_loopback, is_loopback, "{address}");
        }
    }

    #[test]
    fn skips_an_address_it_cannot_read() {
        assert_eq!(parse_address(""), None);
        assert_eq!(parse_address("0100007"), None);
        assert_eq!(parse_address("0100007F0100007F"), None);
        assert_eq!(parse_address("0100007G"), None);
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
            port,
            is_loopback: true,
        }));
    }
}
