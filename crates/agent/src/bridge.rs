use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("cannot connect to the Agent socket {path}: {source}")]
    Connect { path: String, source: io::Error },
    #[error("bridge I/O failed: {0}")]
    Io(#[from] io::Error),
}

/// Copies stdin to the socket and the socket to stdout until the Agent closes the connection.
// Intentionally plain threads: the process exits when the socket closes, even while the
// stdin thread is still blocked on a read.
pub fn run(socket: &Path) -> Result<(), BridgeError> {
    let stream = UnixStream::connect(socket).map_err(|source| BridgeError::Connect {
        path: socket.display().to_string(),
        source,
    })?;
    let mut upstream = stream.try_clone()?;
    thread::spawn(move || {
        if let Err(error) = io::copy(&mut io::stdin().lock(), &mut upstream) {
            eprintln!("leftlit-agent bridge: stdin to socket failed: {error}");
        }
        if let Err(error) = upstream.shutdown(Shutdown::Write) {
            eprintln!("leftlit-agent bridge: closing the socket write side failed: {error}");
        }
    });

    let mut downstream = stream;
    let mut stdout = io::stdout().lock();
    io::copy(&mut downstream, &mut stdout)?;
    stdout.flush()?;
    Ok(())
}
