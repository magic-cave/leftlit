use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use leftlit_core::classify::build_snapshot;
use leftlit_core::observation::HostSample;
use leftlit_core::protocol::{
    AgentHello, AgentMessage, ClientMessage, LogLines, LogTailRequest, PROTOCOL_VERSION,
    PresetName, ProtocolError, ProtocolErrorCode, Reply, Request, RunCommandsRequest, Snapshot,
    decode_line, encode_line,
};
use leftlit_core::sweep::plan_sweep;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc as async_mpsc, oneshot, watch};

use crate::logs::{self, LogFollower};

use crate::observe::{Sampler, listeners_for_this_host};
use crate::presets::PresetSupervisor;
use crate::stop;

const STATE_DIR_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
// Constraint: bounds memory per connection; a request is a few hundred bytes.
const MAX_LINE_BYTES: u64 = 64 * 1024;
const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
// Goal: one sample takes well under a second; this only stops a stuck sampler from holding a reply.
const RESAMPLE_TIMEOUT: Duration = Duration::from_secs(3);
// Goal: a burst of output waits in the follower thread instead of growing without bound.
const LOG_BATCH_BACKLOG: usize = 64;

/// What every connection works with.
#[derive(Clone)]
struct Services {
    sampling: Sampling,
    presets: Arc<PresetSupervisor>,
}

/// The latest sample, and a way to ask for a fresh one.
#[derive(Clone)]
struct Sampling {
    latest: watch::Receiver<Arc<Snapshot>>,
    /// Each sender is answered once a sample taken after it arrived is published.
    resample: mpsc::Sender<oneshot::Sender<()>>,
}

impl Sampling {
    /// Waits for a sample taken after this call, so a stopped server is gone from the next
    /// `snapshot` instead of lingering until the regular interval.
    async fn resample_now(&self) {
        let (done, finished) = oneshot::channel();
        if self.resample.send(done).is_err() {
            // Sampling never started; every snapshot already says why.
            return;
        }
        match tokio::time::timeout(RESAMPLE_TIMEOUT, finished).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => eprintln!("leftlit-agent: the sampler stopped before resampling"),
            Err(_) => eprintln!(
                "leftlit-agent: no fresh sample within {RESAMPLE_TIMEOUT:?}; answering with the previous one"
            ),
        }
    }
}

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

pub fn run(
    state_dir: &Path,
    config_dir: &Path,
    socket: &Path,
    home: String,
) -> Result<(), ServeError> {
    prepare_state_dir(state_dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(ServeError::Runtime)?;
    // The first sample comes before the socket opens, so no client waits on a silent Agent.
    let presets = Arc::new(PresetSupervisor::new(config_dir, state_dir, home.clone()));
    let services = Services {
        sampling: start_sampling(home, Arc::clone(&presets)),
        presets,
    };
    runtime.block_on(async {
        let listener = bind_socket(socket).await?;
        serve(listener, services).await
    })
}

/// Samples once before answering, then every [`SAMPLE_INTERVAL`] on its own thread; `snapshot`
/// returns the latest sample. A failed attempt keeps the last good data and says why.
fn start_sampling(home: String, presets: Arc<PresetSupervisor>) -> Sampling {
    let (resample, resample_requests) = mpsc::channel::<oneshot::Sender<()>>();
    let mut sampler = match Sampler::new(listeners_for_this_host(), presets, home.clone()) {
        Ok(sampler) => sampler,
        Err(error) => {
            eprintln!("leftlit-agent: sampling is unavailable: {error}");
            let (_, latest) =
                watch::channel(Arc::new(failed_snapshot(empty_snapshot(home), &error)));
            return Sampling { latest, resample };
        }
    };
    let first = sampler.sample().unwrap_or_else(|error| {
        eprintln!("leftlit-agent: the first sample failed: {error}");
        failed_snapshot(empty_snapshot(home), &*error)
    });
    let (sender, latest) = watch::channel(Arc::new(first));
    thread::spawn(move || {
        loop {
            let waiters = match resample_requests.recv_timeout(SAMPLE_INTERVAL) {
                Ok(first) => {
                    let mut waiters = vec![first];
                    waiters.extend(resample_requests.try_iter());
                    waiters
                }
                Err(mpsc::RecvTimeoutError::Timeout) => Vec::new(),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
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
            for waiter in waiters {
                // A waiter whose connection already closed needs no answer.
                let _ = waiter.send(());
            }
        }
    });
    Sampling { latest, resample }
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
        agent_lineage: Vec::new(),
        sockets: Vec::new(),
        connections: Vec::new(),
        processes: Vec::new(),
        presets: Vec::new(),
        preset_config_error: None,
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

async fn serve(listener: UnixListener, services: Services) -> Result<(), ServeError> {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let services = services.clone();
                tokio::spawn(async move {
                    if let Err(error) = answer_connection(stream, services).await {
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

async fn answer_connection(stream: UnixStream, services: Services) -> io::Result<()> {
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
            match read_message(&line) {
                Ok(ClientMessage {
                    id,
                    request: Request::LogTail(request),
                }) => match start_log_follow(&request, &services.presets).await {
                    Ok((first, batches)) => {
                        return stream_log(id, first, batches, reader, writer).await;
                    }
                    Err(error) => AgentMessage {
                        id,
                        reply: Reply::Error(error),
                    },
                },
                Ok(message) => AgentMessage {
                    id: message.id,
                    reply: answer_request(message.request, &services).await,
                },
                Err(reason) => invalid_message(reason),
            }
        };
        write_message(&mut writer, &reply).await?;
        if is_oversized {
            skip_rest_of_line(&mut reader).await?;
        }
    }
}

async fn write_message(writer: &mut OwnedWriteHalf, message: &AgentMessage) -> io::Result<()> {
    let encoded = encode_line(message).map_err(io::Error::other)?;
    writer.write_all(encoded.as_bytes()).await
}

/// Reads the last lines, then follows the log on a thread of its own, which stops once the
/// connection drops the receiving end.
async fn start_log_follow(
    request: &LogTailRequest,
    presets: &PresetSupervisor,
) -> Result<
    (
        LogLines,
        async_mpsc::Receiver<Result<LogLines, ProtocolError>>,
    ),
    ProtocolError,
> {
    let path = presets.log_path(&request.name)?;
    let lines = request.lines;
    // Constraint: checked before the log is read, so an ended run has written all of it by then.
    let is_running = presets.is_running(&request.name);
    let (follower, first) =
        tokio::task::spawn_blocking(move || LogFollower::open(path, lines, is_running))
            .await
            .map_err(|error| ProtocolError {
                code: ProtocolErrorCode::AgentFailure,
                message: format!("the log task failed: {error}"),
            })?
            .map_err(unreadable_log)?;
    let (sender, receiver) = async_mpsc::channel(LOG_BATCH_BACKLOG);
    thread::spawn(move || follow_log_file(follower, &sender));
    Ok((first, receiver))
}

fn follow_log_file(
    mut follower: LogFollower,
    sender: &async_mpsc::Sender<Result<LogLines, ProtocolError>>,
) {
    loop {
        thread::sleep(logs::POLL_INTERVAL);
        if sender.is_closed() {
            return;
        }
        let batches = match follower.read_new() {
            Ok(batches) => batches,
            Err(error) => {
                // The connection may already be gone; then nobody needs the reason.
                let _ = sender.blocking_send(Err(unreadable_log(error)));
                return;
            }
        };
        for batch in batches {
            if sender.blocking_send(Ok(batch)).is_err() {
                return;
            }
        }
    }
}

fn unreadable_log(error: io::Error) -> ProtocolError {
    ProtocolError {
        code: ProtocolErrorCode::LogUnreadable,
        message: format!("cannot read the Preset log: {error}"),
    }
}

/// Sends each batch under the request's id until the client closes the connection. Anything
/// the client sends meanwhile is ignored.
async fn stream_log(
    id: u32,
    first: LogLines,
    mut batches: async_mpsc::Receiver<Result<LogLines, ProtocolError>>,
    mut reader: BufReader<OwnedReadHalf>,
    mut writer: OwnedWriteHalf,
) -> io::Result<()> {
    let to_message = |reply| AgentMessage { id, reply };
    write_message(&mut writer, &to_message(Reply::LogLines(first))).await?;
    let mut ignored = [0_u8; 256];
    loop {
        tokio::select! {
            batch = batches.recv() => match batch {
                Some(Ok(lines)) => write_message(&mut writer, &to_message(Reply::LogLines(lines))).await?,
                Some(Err(error)) => return write_message(&mut writer, &to_message(Reply::Error(error))).await,
                None => return Ok(()),
            },
            read = reader.read(&mut ignored) => if read? == 0 {
                return Ok(());
            },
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

/// The error is why the line is not a request.
fn read_message(line: &[u8]) -> Result<ClientMessage, String> {
    let text =
        std::str::from_utf8(line).map_err(|error| format!("a line is not UTF-8: {error}"))?;
    decode_line::<ClientMessage>(text).map_err(|error| error.to_string())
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

async fn answer_request(request: Request, services: &Services) -> Reply {
    let presets = Arc::clone(&services.presets);
    match request {
        Request::Snapshot => Reply::Snapshot(Snapshot::clone(&services.sampling.latest.borrow())),
        Request::Stop(request) => to_reply(
            change_host(services, move |latest| {
                stop::stop_leftover(&request, latest)
            })
            .await,
            Reply::Stopped,
        ),
        Request::PresetStart(request) => to_reply(
            change_host(services, move |latest| presets.start(&request, latest)).await,
            Reply::PresetStarted,
        ),
        Request::PresetStop(PresetName { name }) => to_reply(
            change_host(services, move |_| presets.stop(&name)).await,
            Reply::PresetStopped,
        ),
        Request::PresetRestart(request) => to_reply(
            change_host(services, move |latest| presets.restart(&request, latest)).await,
            Reply::PresetStarted,
        ),
        Request::PresetPut(request) => {
            let saved = PresetName {
                name: request.definition.name.clone(),
            };
            to_reply(
                change_host(services, move |_| presets.put(&request))
                    .await
                    .map(|()| saved),
                Reply::PresetSaved,
            )
        }
        Request::PresetDelete(PresetName { name }) => {
            let deleted = PresetName { name: name.clone() };
            to_reply(
                change_host(services, move |_| presets.delete(&name))
                    .await
                    .map(|()| deleted),
                Reply::PresetDeleted,
            )
        }
        Request::RunCommands(RunCommandsRequest { folder }) => to_reply(
            tokio::task::spawn_blocking(move || presets.run_commands(&folder))
                .await
                .map_err(|error| ProtocolError {
                    code: ProtocolErrorCode::AgentFailure,
                    message: format!("reading the run commands failed: {error}"),
                }),
            Reply::RunCommands,
        ),
        // Constraint: answer_connection turns log_tail into a stream before it gets here.
        Request::LogTail(_) => Reply::Error(ProtocolError {
            code: ProtocolErrorCode::AgentFailure,
            message: "log_tail is answered as a stream".into(),
        }),
        Request::SweepPlan(selection) => {
            Reply::SweepPlanned(plan_sweep(&services.sampling.latest.borrow(), &selection))
        }
        Request::Sweep(request) => to_reply(
            change_host(services, move |latest| Ok(stop::sweep(&request, latest))).await,
            Reply::Swept,
        ),
        Request::Hello(_) => Reply::Hello(AgentHello {
            agent_version: env!("CARGO_PKG_VERSION").to_string(),
            protocol_version: PROTOCOL_VERSION,
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
        }),
    }
}

/// Runs a blocking change off the async workers with the latest sample, then waits for a fresh
/// sample so the next `snapshot` already shows its effect.
async fn change_host<T: Send + 'static>(
    services: &Services,
    change: impl FnOnce(&Snapshot) -> Result<T, ProtocolError> + Send + 'static,
) -> Result<T, ProtocolError> {
    let latest = Arc::clone(&services.sampling.latest.borrow());
    let result = tokio::task::spawn_blocking(move || change(&latest))
        .await
        .unwrap_or_else(|error| {
            Err(ProtocolError {
                code: ProtocolErrorCode::AgentFailure,
                message: format!("the request task failed: {error}"),
            })
        });
    if result.is_ok() {
        services.sampling.resample_now().await;
    }
    result
}

fn to_reply<T>(result: Result<T, ProtocolError>, wrap: fn(T) -> Reply) -> Reply {
    result.map_or_else(Reply::Error, wrap)
}
