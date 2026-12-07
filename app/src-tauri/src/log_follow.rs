//! Streams a Preset's log to the window that asked for it, one stream per window.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Mutex, MutexGuard};

use tauri::async_runtime::JoinHandle;
use tauri::ipc::Channel;

use crate::host::{LogEvent, LogStream};

/// Proves a follow was the window's latest when it began; a newer follow, a stop or a page
/// reload makes it stale, so a slow `follow_log` cannot replace the stream that came after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FollowTicket(u64);

#[derive(Default)]
pub struct LogFollows {
    /// Keyed by window label.
    windows: Mutex<BTreeMap<String, WindowFollow>>,
}

#[derive(Default)]
struct WindowFollow {
    generation: u64,
    task: Option<JoinHandle<()>>,
}

impl LogFollows {
    /// Ends the window's current stream and hands out the ticket for the next one.
    pub fn begin(&self, window_label: &str) -> FollowTicket {
        let mut windows = self.lock();
        let follow = windows.entry(window_label.to_string()).or_default();
        follow.end_task();
        FollowTicket(follow.generation)
    }

    /// Forwards every batch to `channel` until the stream ends. False, and nothing runs, when a
    /// newer follow or a stop came in since `ticket` was handed out.
    pub fn start(
        &self,
        window_label: &str,
        ticket: FollowTicket,
        mut stream: LogStream,
        channel: Channel<LogEvent>,
    ) -> bool {
        self.spawn_if_current(window_label, ticket, async move {
            loop {
                let event = match stream.next().await {
                    Ok(lines) => LogEvent::Lines(lines),
                    Err(error) => LogEvent::Ended {
                        detail: error.to_string(),
                    },
                };
                let is_ended = matches!(event, LogEvent::Ended { .. });
                // A window that is gone cannot take the event; the stream has no one to serve.
                if channel.send(event).is_err() || is_ended {
                    return;
                }
            }
        })
    }

    /// Dropping the task closes its connection, which ends the Agent's side of the stream.
    pub fn stop(&self, window_label: &str) {
        if let Some(follow) = self.lock().get_mut(window_label) {
            follow.end_task();
        }
    }

    fn spawn_if_current(
        &self,
        window_label: &str,
        ticket: FollowTicket,
        task: impl Future<Output = ()> + Send + 'static,
    ) -> bool {
        let mut windows = self.lock();
        let Some(follow) = windows
            .get_mut(window_label)
            .filter(|follow| follow.generation == ticket.0)
        else {
            return false;
        };
        follow.task = Some(tauri::async_runtime::spawn(task));
        true
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, WindowFollow>> {
        // A panic while holding the lock leaves plain data behind, which is still usable.
        self.windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl WindowFollow {
    fn end_task(&mut self) {
        self.generation += 1;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    fn flag_task(flag: &Arc<AtomicBool>) -> impl Future<Output = ()> + Send + 'static {
        let flag = Arc::clone(flag);
        async move { flag.store(true, Ordering::SeqCst) }
    }

    #[test]
    fn a_follow_that_finishes_after_a_newer_one_does_not_replace_it() {
        let follows = LogFollows::default();
        let older = follows.begin("log");
        let newer = follows.begin("log");

        let is_newer_started = follows.spawn_if_current("log", newer, std::future::pending());
        let is_older_started =
            follows.spawn_if_current("log", older, flag_task(&Arc::new(AtomicBool::new(false))));

        assert!(is_newer_started);
        assert!(!is_older_started);
        assert!(follows.lock()["log"].task.is_some());
    }

    #[test]
    fn a_stop_during_the_start_keeps_the_follow_from_running() {
        let follows = LogFollows::default();
        let ticket = follows.begin("log");

        follows.stop("log");
        let is_started =
            follows.spawn_if_current("log", ticket, flag_task(&Arc::new(AtomicBool::new(false))));

        assert!(!is_started);
    }
}
