use leftlit_core::observation::{ListenerSocket, ListenerSource, ListenerSourceError};
use listeners::{Protocol, SocketState};

pub struct LibraryListeners;

impl ListenerSource for LibraryListeners {
    fn list_listeners(&self) -> Result<Vec<ListenerSocket>, ListenerSourceError> {
        let sockets = listeners::get_all().map_err(|error| error.to_string())?;
        Ok(sockets
            .into_iter()
            .filter(|socket| {
                socket.protocol == Protocol::TCP && socket.state == SocketState::Listen
            })
            .map(|socket| ListenerSocket::new(socket.process.pid, socket.socket))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn finds_the_ports_this_process_listens_on_and_which_are_loopback_only() {
        let loopback = TcpListener::bind("127.0.0.1:0").unwrap();
        let loopback_v6 = TcpListener::bind("[::1]:0").unwrap();
        let everywhere = TcpListener::bind("0.0.0.0:0").unwrap();

        let sockets = LibraryListeners.list_listeners().unwrap();

        let cases = [(loopback, true), (loopback_v6, true), (everywhere, false)];
        for (listener, is_loopback) in cases {
            let expected = ListenerSocket {
                pid: std::process::id(),
                port: listener.local_addr().unwrap().port(),
                is_loopback,
            };
            assert!(sockets.contains(&expected), "{expected:?} is not listed");
        }
    }
}
