//! Every Host the app watches: this Mac first, then the remote Hosts saved in `hosts.json`.
//! Each Host polls on its own task; adding or removing a remote Host starts or stops one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::async_runtime::{self, JoinHandle};
use ts_rs::TS;

use crate::host::{
    AgentSetup, Host, HostEntry, HostView, OnChange, RequestFailure, Viewing, poll_forever,
    remote_host_id,
};
use crate::host_config::{self, HostsFile, RemoteHostConfig};
use crate::transport::CommandBridge;

/// Why a remote Host could not be added or removed; `detail` is technical.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../host/")]
pub struct HostChangeFailure {
    pub reason: HostChangeReason,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../host/")]
pub enum HostChangeReason {
    AliasInvalid,
    AliasTaken,
    HostNotFound,
    /// `hosts.json` is unreadable or cannot be written.
    ConfigUnwritable,
}

impl HostChangeFailure {
    fn new(reason: HostChangeReason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}

struct HostSlot {
    host: Arc<Host>,
    task: JoinHandle<()>,
}

pub struct Hosts {
    slots: Mutex<Vec<HostSlot>>,
    viewing: Arc<Viewing>,
    on_change: OnChange,
    config_path: PathBuf,
    /// Set when `hosts.json` could not be read; the file is then never overwritten.
    config_error: Option<String>,
    linux_agents_dir: PathBuf,
}

impl Hosts {
    /// Starts polling this Mac and every saved remote Host.
    pub fn start(
        local: Host,
        config_path: PathBuf,
        linux_agents_dir: PathBuf,
        on_change: OnChange,
    ) -> Self {
        let (saved, config_error) = match host_config::load(&config_path) {
            Ok(saved) => (saved, None),
            Err(error) => {
                eprintln!("leftlit: {error}; remote Hosts stay off until it is fixed");
                (HostsFile::default(), Some(error.to_string()))
            }
        };
        let hosts = Self {
            slots: Mutex::new(Vec::new()),
            viewing: Arc::new(Viewing::default()),
            on_change,
            config_path,
            config_error,
            linux_agents_dir,
        };
        hosts.spawn(local);
        for remote in saved.remote_hosts {
            hosts.spawn(hosts.remote_host(remote));
        }
        hosts
    }

    pub fn entries(&self) -> Vec<HostEntry> {
        self.lock().iter().map(|slot| slot.host.entry()).collect()
    }

    pub fn get(&self, id: &str) -> Result<Arc<Host>, RequestFailure> {
        self.lock()
            .iter()
            .find(|slot| slot.host.id == id)
            .map(|slot| Arc::clone(&slot.host))
            .ok_or_else(|| RequestFailure::app(format!("no Host has the id {id}")))
    }

    /// Saves the Host and starts polling it; the first poll installs its Agent when needed.
    pub fn add_remote(&self, config: RemoteHostConfig) -> Result<(), HostChangeFailure> {
        check_alias(&config.alias)?;
        let id = remote_host_id(&config.alias);
        let mut slots = self.lock();
        if slots.iter().any(|slot| slot.host.id == id) {
            return Err(HostChangeFailure::new(
                HostChangeReason::AliasTaken,
                format!("{} is already a Host", config.alias),
            ));
        }
        let mut remotes = remote_configs(&slots);
        remotes.push(config.clone());
        self.save(remotes)?;
        slots.push(self.spawn_slot(self.remote_host(config)));
        Ok(())
    }

    /// Stops watching the Host; its Agent and servers keep running there.
    pub fn remove_remote(&self, id: &str) -> Result<(), HostChangeFailure> {
        let mut slots = self.lock();
        let Some(index) = slots
            .iter()
            .position(|slot| slot.host.id == id && slot.host.remote.is_some())
        else {
            return Err(HostChangeFailure::new(
                HostChangeReason::HostNotFound,
                format!("no remote Host has the id {id}"),
            ));
        };
        let remotes = remote_configs(&slots)
            .into_iter()
            .filter(|remote| remote_host_id(&remote.alias) != id)
            .collect();
        self.save(remotes)?;
        let removed = slots.remove(index);
        removed.task.abort();
        if let Some(tunnels) = &removed.host.tunnels {
            tunnels.close_all();
        }
        Ok(())
    }

    /// Opens a remote Host's port on this Mac and answers with the local port; `None` when it was
    /// closed meanwhile or an earlier call is still opening it.
    pub async fn open_tunnel(&self, id: &str, port: u16) -> Result<Option<u16>, String> {
        let host = self.get(id).map_err(|failure| failure.detail)?;
        let Some(tunnels) = &host.tunnels else {
            return Err(format!("the Host {id} is this Mac; it needs no tunnel"));
        };
        let on_change = Arc::clone(&self.on_change);
        // Weak, so that an open tunnel does not keep a removed Host, and so itself, alive.
        let changed_host = Arc::downgrade(&host);
        let report_change = move || {
            if let Some(host) = changed_host.upgrade() {
                on_change(&host);
            }
        };
        tunnels
            .open(port, Arc::new(report_change))
            .await
            .map_err(|failure| failure.detail)
    }

    pub fn close_tunnel(&self, id: &str, port: u16) -> Result<(), String> {
        let host = self.get(id).map_err(|failure| failure.detail)?;
        if let Some(tunnels) = &host.tunnels {
            tunnels.close(port);
            (self.on_change)(&host);
        }
        Ok(())
    }

    pub fn set_popover_open(&self, is_open: bool) {
        if self.viewing.set_popover_open(is_open) {
            self.refresh_all();
        }
    }

    pub fn set_window_open(&self, label: &str, is_open: bool) {
        if self.viewing.set_window_open(label, is_open) {
            self.refresh_all();
        }
    }

    pub fn refresh_all(&self) {
        for slot in self.lock().iter() {
            slot.host.refresh_now();
        }
    }

    fn remote_host(&self, config: RemoteHostConfig) -> Host {
        Host::new(
            remote_host_id(&config.alias),
            Some(config.clone()),
            Box::new(CommandBridge::ssh(&config.alias)),
            AgentSetup::Ssh {
                linux_agents_dir: self.linux_agents_dir.clone(),
            },
        )
    }

    fn spawn(&self, host: Host) {
        let slot = self.spawn_slot(host);
        self.lock().push(slot);
    }

    fn spawn_slot(&self, host: Host) -> HostSlot {
        let host = Arc::new(host);
        let task = async_runtime::spawn(poll_forever(
            Arc::clone(&host),
            Arc::clone(&self.viewing),
            Arc::clone(&self.on_change),
        ));
        HostSlot { host, task }
    }

    fn save(&self, remote_hosts: Vec<RemoteHostConfig>) -> Result<(), HostChangeFailure> {
        if let Some(error) = &self.config_error {
            return Err(HostChangeFailure::new(
                HostChangeReason::ConfigUnwritable,
                error.clone(),
            ));
        }
        host_config::save(&self.config_path, &HostsFile { remote_hosts }).map_err(|error| {
            HostChangeFailure::new(HostChangeReason::ConfigUnwritable, error.to_string())
        })
    }

    fn lock(&self) -> MutexGuard<'_, Vec<HostSlot>> {
        // A panic while holding the lock leaves plain data behind, which is still usable.
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn check_alias(alias: &str) -> Result<(), HostChangeFailure> {
    if host_config::is_valid_alias(alias) {
        Ok(())
    } else {
        Err(HostChangeFailure::new(
            HostChangeReason::AliasInvalid,
            format!("{alias:?} is not an ssh alias"),
        ))
    }
}

fn remote_configs(slots: &[HostSlot]) -> Vec<RemoteHostConfig> {
    slots
        .iter()
        .filter_map(|slot| slot.host.remote.clone())
        .collect()
}

/// The servers the menu bar counts: every connected Host's.
pub fn server_count(entries: &[HostEntry]) -> Option<u32> {
    entries
        .iter()
        .filter_map(|entry| match &entry.view {
            HostView::Connected { snapshot, .. } => Some(snapshot.summary.server_count),
            _ => None,
        })
        .reduce(|total, count| total + count)
}

pub fn config_path(config_dir: &Path) -> PathBuf {
    host_config::file_path(config_dir)
}
