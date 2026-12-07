use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use leftlit_core::classify::build_snapshot;
use leftlit_core::observation::HostSample;
use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientMessage, PROTOCOL_VERSION, ProtocolError, ProtocolErrorCode,
    Reply, Request, Snapshot, decode_line, encode_line,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::watch;

use crate::observe::{Sampler, listeners_for_this_host};

const STATE_DIR_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
// Constraint: bounds memory per connection; a request is a few hundred bytes.
const MAX_LINE_BYTES: u64 = 64 * 1024;
const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);

type LatestSnapshot = watch::Receiver<Arc<Snapshot>>;

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("cannot prepare the state folder {path}: {source}")]
    StateDir { path: PathBuf, source: io::Error },
    #[error("another Agent is already answering on {0}")]
    AlreadyRunning(PathBuf),
    #[error("cannot open the Agent socket {path}: {source}")]
    Bind { path: PathBuf, source: io::Error },
    #[error("cannot start the async runtime: {0}")]
    Runtime(io::Error),
}

pub fn run(state_dir: &Path, socket: &Path, home: String) -> Result<(), ServeError> {
    prepare_state_dir(state_dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(ServeError::Runtime)?;
    // The first sample comes before the socket opens, so no client waits on a silent Agent.
    let latest = start_sampling(home);
    runtime.block_on(async {
        let listener = bind_socket(socket).await?;
        serve(listener, latest).await
    })
}

/// Samples once before answering, then every [`SAMPLE_INTERVAL`] on its own thread; `snapshot`
/// returns the latest sample. A failed attempt keeps the last good data and says why.
fn start_sampling(home: String) -> LatestSnapshot {
    let mut sampler = match Sampler::new(listeners_for_this_host(), home.clone()) {
        Ok(sampler) => sampler,
        Err(error) => {
            eprintln!("leftlit-agent: sampling is unavailable: {error}");
            let (_, receiver) =
                watch::channel(Arc::new(failed_snapshot(empty_snapshot(home), &error)));
            return receiver;
        }
    };
    let first = sampler.sample().unwrap_or_else(|error| {
        eprintln!("leftlit-agent: the first sample failed: {error}");
        failed_snapshot(empty_snapshot(home), &*error)
    });
    let (sender, receiver) = watch::channel(Arc::new(first));
    thread::spawn(move || {
        loop {
            thread::sleep(SAMPLE_INTERVAL);
            let next = match sampler.sample() {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    eprintln!(
                        "leftlit-agent: sampling failed; keeping the previous sample: {error}"
                    );
                    failed_snapshot(Snapshot::clone(&sender.borrow()), &*error)
                }
            };
            if sender.send(Arc::new(next)).is_err() {
                return;
            }
        }
    });
    receiver
}

fn failed_snapshot(mut snapshot: Snapshot, error: &dyn std::fmt::Display) -> Snapshot {
    snapshot.sampling_error = Some(error.to_string());
    snapshot
}

fn empty_snapshot(home: String) -> Snapshot {
    build_snapshot(&HostSample {
        sampled_at_ms: 0,
        home,
        current_uid: 0,
        sockets: Vec::new(),
        processes: Vec::new(),
    })
}

fn prepare_state_dir(state_dir: &Path) -> Result<(), ServeError> {
    let to_error = |source| ServeError::StateDir {
        path: state_dir.to_path_buf(),
        source,
    };
    fs::DirBuilder::new()
        .recursive(true)
        .mode(STATE_DIR_MODE)
        .create(state_dir)
        .map_err(to_error)?;
    fs::set_permissions(state_dir, Permissions::from_mode(STATE_DIR_MODE)).map_err(to_error)
}

async fn serve(listener: UnixListener, latest: LatestSnapshot) -> Result<(), ServeError> {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let latest = latest.clone();
                tokio::spawn(async move {
                    if let Err(error) = answer_connection(stream, latest).await {
                        eprintln!("leftlit-agent: connection ended with an error: {error}");
                    }
                });
            }
            Err(error) => eprintln!("leftlit-agent: accepting a connection failed: {error}"),
        }
    }
}

async fn bind_socket(socket: &Path) -> Result<UnixListener, ServeError> {
    if socket.exists() {
        if UnixStream::connect(socket).await.is_ok() {
            return Err(ServeError::AlreadyRunning(socket.to_path_buf()));
        }
        // A socket file nobody answers on is left over from an Agent that did not exit cleanly.
        fs::remove_file(socket).map_err(|source| ServeError::Bind {
            path: socket.to_path_buf(),
            source,
        })?;
    }
    let to_error = |source| ServeError::Bind {
        path: socket.to_path_buf(),
        source,
    };
    let listener = UnixListener::bind(socket).map_err(to_error)?;
    fs::set_permissions(socket, Permissions::from_mode(SOCKET_MODE)).map_err(to_error)?;
    Ok(listener)
}

async fn answer_connection(stream: UnixStream, latest: LatestSnapshot) -> io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(MAX_LINE_BYTES)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            return Ok(());
        }
        let is_oversized = !line.ends_with(b"\n") && read as u64 == MAX_LINE_BYTES;
        let reply = if is_oversized {
            invalid_message(format!("a line is longer than {MAX_LINE_BYTES} bytes"))
        } else {
            answer_line(&line, &latest)
        };
        let encoded = encode_line(&reply).map_err(io::Error::other)?;
        writer.write_all(encoded.as_bytes()).await?;
        if is_oversized {
            skip_rest_of_line(&mut reader).await?;
        }
    }
}

/// Drops the unread tail of an oversized line so the next request starts on a line boundary.
async fn skip_rest_of_line<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> io::Result<()> {
    loop {
        let buffer = reader.fill_buf().await?;
        if buffer.is_empty() {
            return Ok(());
        }
        if let Some(newline) = buffer.iter().position(|&byte| byte == b'\n') {
            reader.consume(newline + 1);
            return Ok(());
        }
        let length = buffer.len();
        reader.consume(length);
    }
}

fn answer_line(line: &[u8], latest: &LatestSnapshot) -> AgentMessage {
    let text = match std::str::from_utf8(line) {
        Ok(text) => text,
        Err(error) => return invalid_message(format!("a line is not UTF-8: {error}")),
    };
    match decode_line::<ClientMessage>(text) {
        Ok(message) => AgentMessage {
            id: message.id,
            reply: answer_request(message.request, latest),
        },
        Err(error) => invalid_message(error.to_string()),
    }
}

fn invalid_message(message: String) -> AgentMessage {
    AgentMessage {
        id: 0,
        reply: Reply::Error(ProtocolError {
            code: ProtocolErrorCode::InvalidMessage,
            message,
        }),
    }
}

fn answer_request(request: Request, latest: &LatestSnapshot) -> Reply {
    match request {
        Request::Snapshot => Reply::Snapshot(Snapshot::clone(&latest.borrow())),
        Request::Hello(_) => Reply::Hello(AgentHello {
            agent_version: env!("CARGO_PKG_VERSION").to_string(),
            protocol_version: PROTOCOL_VERSION,
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
        }),
    }
}
