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
            .map(|socket| ListenerSocket {
                pid: socket.process.pid,
                port: socket.socket.port(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn finds_a_port_this_process_listens_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let sockets = LibraryListeners.list_listeners().unwrap();

        assert!(sockets.contains(&ListenerSocket {
            pid: std::process::id(),
            port
        }));
    }
}
