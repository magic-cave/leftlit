use std::io::{self, Read, Write};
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
        if let Err(error) = pump(&mut io::stdin().lock(), &mut upstream) {
            eprintln!("leftlit-agent bridge: stdin to socket failed: {error}");
        }
        if let Err(error) = upstream.shutdown(Shutdown::Write) {
            eprintln!("leftlit-agent bridge: closing the socket write side failed: {error}");
        }
    });

    let mut downstream = stream;
    pump(&mut downstream, &mut io::stdout().lock())?;
    Ok(())
}

const PUMP_BUFFER_BYTES: usize = 8 * 1024;

/// Passes on whatever has arrived at once, until the reader closes.
// Intentionally not io::copy: on Linux it splices between the socket and the pipe in the kernel,
// which holds replies back until stdin closes — and the app keeps stdin open for the session.
fn pump(reader: &mut impl Read, writer: &mut impl Write) -> io::Result<()> {
    let mut buffer = [0; PUMP_BUFFER_BYTES];
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        writer.write_all(&buffer[..read])?;
        writer.flush()?;
    }
}
