use std::collections::{BTreeSet, HashSet};
use std::net::SocketAddr;
use std::sync::Once;

use leftlit_core::observation::{
    ListenerSocket, ListenerSource, ListenerSourceError, TcpConnection, TcpSockets,
};
use listeners::{Protocol, SocketState};

use super::{ProcListeners, lsof};

pub struct LibraryListeners;

impl ListenerSource for LibraryListeners {
    fn list_sockets(&self) -> Result<TcpSockets, ListenerSourceError> {
        let mut listeners = Vec::new();
        let mut connected = Vec::new();
        for socket in listeners::get_all().map_err(|error| error.to_string())? {
            match (socket.protocol, socket.state) {
                (Protocol::TCP, SocketState::Listen) => {
                    listeners.push(ListenerSocket::new(socket.process.pid, socket.socket));
                }
                (Protocol::TCP, SocketState::Established) => {
                    connected.push((socket.process.pid, socket.socket));
                }
                _ => {}
            }
        }
        let listening_ports: HashSet<u16> = listeners.iter().map(|socket| socket.port).collect();
        connected.retain(|(_, local)| listening_ports.contains(&local.port()));
        Ok(TcpSockets {
            listeners,
            connections: list_connections(connected),
        })
    }
}

/// Constraint: the library names no peer and returns a set, so every connection of a process on
/// one local address arrives as a single entry. The entries only tell which few processes to
/// ask the Host about; one it does not answer for still counts as one connection.
fn list_connections(connected: Vec<(u32, SocketAddr)>) -> Vec<TcpConnection> {
    if connected.is_empty() {
        return Vec::new();
    }
    let pids: BTreeSet<u32> = connected.iter().map(|(pid, _)| *pid).collect();
    let mut connections = connections_of(&pids);
    let answered: HashSet<(u32, u16)> = connections
        .iter()
        .map(|connection| (connection.pid, connection.local.port()))
        .collect();
    connections.extend(
        connected
            .into_iter()
            .filter(|(pid, local)| !answered.contains(&(*pid, local.port())))
            .map(|(pid, local)| TcpConnection {
                pid,
                local,
                peer: None,
            }),
    );
    connections
}

fn connections_of(pids: &BTreeSet<u32>) -> Vec<TcpConnection> {
    // Goal: a Host that never answers does not fill the Agent's log every two seconds.
    static WARNED: Once = Once::new();
    let answer = if cfg!(target_os = "macos") {
        lsof::connections_of(pids).map_err(ListenerSourceError::from)
    } else {
        ProcListeners::default().connections_of(pids)
    };
    answer.unwrap_or_else(|error| {
        WARNED.call_once(|| {
            eprintln!("leftlit-agent: cannot count the connections to servers: {error}");
        });
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn finds_the_ports_this_process_listens_on_and_which_are_loopback_only() {
        let loopback = TcpListener::bind("127.0.0.1:0").unwrap();
        let loopback_v6 = TcpListener::bind("[::1]:0").unwrap();
        let everywhere = TcpListener::bind("0.0.0.0:0").unwrap();

        let sockets = LibraryListeners.list_sockets().unwrap();

        let cases = [(loopback, true), (loopback_v6, true), (everywhere, false)];
        for (listener, is_loopback) in cases {
            let expected = ListenerSocket {
                pid: std::process::id(),
                port: listener.local_addr().unwrap().port(),
                is_loopback,
            };
            assert!(
                sockets.listeners.contains(&expected),
                "{expected:?} is not listed"
            );
        }
    }

    #[test]
    fn lists_each_connection_a_listener_accepted_until_it_closes() {
        for address in ["127.0.0.1:0", "[::1]:0"] {
            let listener = TcpListener::bind(address).unwrap();
            let local = listener.local_addr().unwrap();
            let clients: Vec<TcpStream> =
                (0..2).map(|_| TcpStream::connect(local).unwrap()).collect();
            let accepted: Vec<TcpStream> = (0..2).map(|_| listener.accept().unwrap().0).collect();
            let client_ends: HashSet<Option<SocketAddr>> = clients
                .iter()
                .map(|client| Some(client.local_addr().unwrap()))
                .collect();

            assert_eq!(peers_on(local), client_ends);

            drop(accepted);
            drop(clients);

            assert_eq!(peers_on(local), HashSet::new());
        }
    }

    /// Whom this process is connected to on `local`, the address its listener is bound to.
    fn peers_on(local: SocketAddr) -> HashSet<Option<SocketAddr>> {
        LibraryListeners
            .list_sockets()
            .unwrap()
            .connections
            .into_iter()
            .filter(|connection| connection.pid == std::process::id() && connection.local == local)
            .map(|connection| connection.peer)
            .collect()
    }
}
