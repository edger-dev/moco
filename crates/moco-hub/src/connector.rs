//! Thin hub `node::connector::Connector` adapters for byte-dispatch moco cells.
//!
//! Every engine `WireError` maps verbatim to `NodeError::Rejected(e.to_string())`
//! (never `NodeError::UnknownConnector`, which means no connector with that id
//! exists on the node).
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use std::sync::Arc;
use std::time::Duration;

use hub_protocol::{Connector as ConnectorDescriptor, ConnectorKind, NodeError};
use moco_incus::IncusEngine;
use moco_job::{JobId, JobRegistry};
use moco_nix::NixEngine;
use moco_repo::RepoEngine;
use node::connector::Connector;

use crate::publisher::StatusTrigger;

type DispatchFn = dyn Fn(&str, &[u8]) -> Result<Vec<u8>, String> + Send + Sync;

const POST_JOB_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Spawn a lightweight watcher polling `job_id` until it reaches a terminal state
/// in `jobs` (or is no longer found), then trigger a retained status republish for
/// `cell_name`. Exits immediately without leaking a blocking thread if `trigger`
/// closes (e.g. publisher/session shutdown).
fn spawn_post_job_republish(
    jobs: Arc<JobRegistry>,
    job_id: String,
    trigger: StatusTrigger,
    cell_name: String,
) {
    let id = JobId::new(job_id);
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            loop {
                if trigger.is_closed() {
                    return;
                }
                let is_done = {
                    let jobs = Arc::clone(&jobs);
                    let id = id.clone();
                    tokio::task::spawn_blocking(move || match jobs.tail(&id, u64::MAX) {
                        Ok(tail) => tail.status.is_terminal(),
                        Err(_) => true,
                    })
                    .await
                    .unwrap_or(true)
                };
                if is_done {
                    trigger.trigger_cell(cell_name);
                    return;
                }
                tokio::select! {
                    _ = trigger.closed() => return,
                    _ = tokio::time::sleep(POST_JOB_POLL_INTERVAL) => {}
                }
            }
        });
    } else {
        std::thread::spawn(move || {
            loop {
                if trigger.is_closed() {
                    return;
                }
                let is_done = match jobs.tail(&id, u64::MAX) {
                    Ok(tail) => tail.status.is_terminal(),
                    Err(_) => true,
                };
                if is_done {
                    trigger.trigger_cell(cell_name);
                    return;
                }
                std::thread::sleep(POST_JOB_POLL_INTERVAL);
            }
        });
    }
}

/// Spawn a post-update watcher for `moco-nix` that:
/// 1. Polls `job_id` until terminal (exiting cleanly if `trigger` closes),
/// 2. Verifies live hub connectivity via a verified retained publish of
///    `fleet.<node>.<cell>`, and
/// 3. For normal nodes (`!require_external_confirm`), auto-confirms via the
///    in-process token from [`NixEngine::take_auto_confirm_token`] and triggers
///    a final retained republish clearing `pending_rollback`.
///
/// Critical/hub hosts (`require_external_confirm: true`) return `None` from
/// `take_auto_confirm_token` and are never auto-confirmed.
fn spawn_nix_post_update_watcher(
    jobs: Arc<JobRegistry>,
    job_id: String,
    engine: Arc<NixEngine>,
    trigger: StatusTrigger,
    cell_name: String,
) {
    let id = JobId::new(job_id);
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            loop {
                if trigger.is_closed() {
                    return;
                }
                let is_done = {
                    let jobs = Arc::clone(&jobs);
                    let id = id.clone();
                    tokio::task::spawn_blocking(move || match jobs.tail(&id, u64::MAX) {
                        Ok(tail) => tail.status.is_terminal(),
                        Err(_) => true,
                    })
                    .await
                    .unwrap_or(true)
                };
                if is_done {
                    // Prove live hub connectivity via a verified retained publish before
                    // considering Tier 2 auto-confirm.
                    if trigger.publish_cell_verified(cell_name.clone()).await.is_ok()
                        && let Some(token) = engine.take_auto_confirm_token()
                    {
                        let confirm_engine = Arc::clone(&engine);
                        let res =
                            tokio::task::spawn_blocking(move || confirm_engine.confirm(&token))
                                .await;
                        match res {
                            Ok(Ok(_)) => {
                                trigger.trigger_cell(cell_name);
                            }
                            Ok(Err(err)) => {
                                eprintln!(
                                    "moco-hub: Tier 2 auto-confirm failed for `{cell_name}`: {err}"
                                );
                            }
                            Err(err) => {
                                eprintln!(
                                    "moco-hub: Tier 2 auto-confirm worker failed for `{cell_name}`: {err}"
                                );
                            }
                        }
                    }
                    return;
                }
                tokio::select! {
                    _ = trigger.closed() => return,
                    _ = tokio::time::sleep(POST_JOB_POLL_INTERVAL) => {}
                }
            }
        });
    } else {
        spawn_post_job_republish(jobs, id.0, trigger, cell_name);
    }
}

/// Mounts any engine-owned byte-dispatch function as a [`Connector`].
pub struct ByteDispatchConnector {
    id: String,
    kind: ConnectorKind,
    dispatch: Arc<DispatchFn>,
}

impl ByteDispatchConnector {
    /// Mount a byte-dispatch closure under `id` and `kind`.
    pub fn new(
        id: impl Into<String>,
        kind: ConnectorKind,
        dispatch: impl Fn(&str, &[u8]) -> Result<Vec<u8>, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            dispatch: Arc::new(dispatch),
        }
    }
}

impl Connector for ByteDispatchConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: self.kind.clone(),
        }
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        (self.dispatch)(method, payload).map_err(NodeError::Rejected)
    }
}

/// Adapts an [`Arc<dyn Connector>`] so the same instance can be registered in
/// [`node::Connectors`] and shared with [`crate::FleetStatusPublisher`].
pub struct SharedConnector(pub Arc<dyn Connector>);

impl Connector for SharedConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        self.0.descriptor()
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        self.0.call(method, payload)
    }
}

/// Mounts a [`RepoEngine`] as a `node::connector::Connector`.
pub struct RepoConnector {
    id: String,
    engine: Arc<RepoEngine>,
    status_trigger: Option<StatusTrigger>,
    cell_name: String,
}

impl RepoConnector {
    /// Mount `engine` under `id` with `ConnectorKind::Other("repo")`.
    pub fn new(id: impl Into<String>, engine: Arc<RepoEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
            status_trigger: None,
            cell_name: "repo".to_string(),
        }
    }

    /// Trigger retained status republish after `fetch`, `set_auto_sync`, and `sync` completion.
    pub fn with_status_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.status_trigger = Some(trigger);
        self
    }

    /// Trigger an immediate retained status publish after every successful `"fetch"` RPC.
    pub fn with_post_fetch_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.status_trigger = Some(trigger);
        self
    }

    /// Override the fleet status cell name triggered on updates (defaults to `"repo"`).
    pub fn with_cell_name(mut self, cell_name: impl Into<String>) -> Self {
        self.cell_name = cell_name.into();
        self
    }

    /// Underlying [`RepoEngine`].
    pub fn engine(&self) -> &Arc<RepoEngine> {
        &self.engine
    }
}

impl Connector for RepoConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: ConnectorKind::Other("repo".into()),
        }
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        let reply = moco_repo::wire::dispatch(&self.engine, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))?;
        if let Some(trigger) = &self.status_trigger {
            match method {
                "fetch" | "set_auto_sync" => {
                    trigger.trigger_cell(&self.cell_name);
                }
                "sync" => {
                    if let Some(jobs) = self.engine.jobs()
                        && let Ok(parsed) = moco_repo::wire::decode::<moco_repo::SyncReply>(&reply)
                    {
                        spawn_post_job_republish(
                            Arc::clone(jobs),
                            parsed.job_id,
                            trigger.clone(),
                            self.cell_name.clone(),
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(reply)
    }
}

/// Mounts a [`NixEngine`] as a `node::connector::Connector`.
pub struct NixConnector {
    id: String,
    engine: Arc<NixEngine>,
    status_trigger: Option<StatusTrigger>,
    cell_name: String,
}

impl NixConnector {
    /// Mount `engine` under `id` with `ConnectorKind::Other("nix")`.
    pub fn new(id: impl Into<String>, engine: Arc<NixEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
            status_trigger: None,
            cell_name: "nix".to_string(),
        }
    }

    /// Trigger retained status republish on `set_auto_update` and `update` start/completion.
    pub fn with_status_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.status_trigger = Some(trigger);
        self
    }

    /// Override the fleet status cell name triggered on updates (defaults to `"nix"`).
    pub fn with_cell_name(mut self, cell_name: impl Into<String>) -> Self {
        self.cell_name = cell_name.into();
        self
    }

    /// Underlying [`NixEngine`].
    pub fn engine(&self) -> &Arc<NixEngine> {
        &self.engine
    }
}

impl Connector for NixConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: ConnectorKind::Other("nix".into()),
        }
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        let reply = moco_nix::wire::dispatch(&self.engine, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))?;
        if let Some(trigger) = &self.status_trigger {
            match method {
                "set_auto_update" | "confirm" => {
                    trigger.trigger_cell(&self.cell_name);
                }
                "update" => {
                    // Republish immediately so `active_job_id` appears in `fleet.<node>.nix`,
                    // then wait for completion to publish updated state and (for normal Tier 2
                    // nodes) auto-confirm once hub connectivity is proven.
                    trigger.trigger_cell(&self.cell_name);
                    if let Some(jobs) = self.engine.jobs()
                        && let Ok(parsed) = moco_nix::wire::decode::<moco_nix::UpdateReply>(&reply)
                    {
                        spawn_nix_post_update_watcher(
                            Arc::clone(jobs),
                            parsed.job_id,
                            Arc::clone(&self.engine),
                            trigger.clone(),
                            self.cell_name.clone(),
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(reply)
    }
}

/// Mounts an [`IncusEngine`] as a `node::connector::Connector`.
pub struct IncusConnector {
    id: String,
    engine: Arc<IncusEngine>,
    status_trigger: Option<StatusTrigger>,
    cell_name: String,
}

impl IncusConnector {
    /// Mount `engine` under `id` with `ConnectorKind::Other("incus")`.
    pub fn new(id: impl Into<String>, engine: Arc<IncusEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
            status_trigger: None,
            cell_name: "incus".to_string(),
        }
    }

    /// Trigger retained status republish once container mutation jobs reach terminal state.
    pub fn with_status_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.status_trigger = Some(trigger);
        self
    }

    /// Override the fleet status cell name triggered on updates (defaults to `"incus"`).
    pub fn with_cell_name(mut self, cell_name: impl Into<String>) -> Self {
        self.cell_name = cell_name.into();
        self
    }

    /// Underlying [`IncusEngine`].
    pub fn engine(&self) -> &Arc<IncusEngine> {
        &self.engine
    }
}

impl Connector for IncusConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: ConnectorKind::Other("incus".into()),
        }
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        let reply = moco_incus::wire::dispatch(&self.engine, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))?;
        if matches!(method, "snapshot" | "restore" | "update")
            && let Some(trigger) = &self.status_trigger
            && let Some(jobs) = self.engine.jobs()
            && let Ok(parsed) = moco_incus::wire::decode::<moco_incus::JobReply>(&reply)
        {
            spawn_post_job_republish(
                Arc::clone(jobs),
                parsed.job_id,
                trigger.clone(),
                self.cell_name.clone(),
            );
        }
        Ok(reply)
    }
}

/// Mounts a [`JobRegistry`] as a `node::connector::Connector`.
pub struct JobConnector {
    id: String,
    registry: Arc<JobRegistry>,
}

impl JobConnector {
    /// Mount `registry` under `id` with `ConnectorKind::ProcessManager`.
    pub fn new(id: impl Into<String>, registry: Arc<JobRegistry>) -> Self {
        Self {
            id: id.into(),
            registry,
        }
    }

    /// Underlying [`JobRegistry`].
    pub fn registry(&self) -> &Arc<JobRegistry> {
        &self.registry
    }
}

impl Connector for JobConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: ConnectorKind::ProcessManager,
        }
    }

    fn call(&self, method: &str, payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        moco_job::wire::dispatch(&self.registry, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))
    }
}
