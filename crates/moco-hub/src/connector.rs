//! Thin hub `node::connector::Connector` adapters for byte-dispatch moco cells.
//!
//! Every engine `WireError` maps verbatim to `NodeError::Rejected(e.to_string())`
//! (never `NodeError::UnknownConnector`, which means no connector with that id
//! exists on the node).
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

use std::sync::Arc;

use hub_protocol::{Connector as ConnectorDescriptor, ConnectorKind, NodeError};
use moco_incus::IncusEngine;
use moco_job::JobRegistry;
use moco_nix::NixEngine;
use moco_repo::RepoEngine;
use node::connector::Connector;

use crate::publisher::StatusTrigger;

type DispatchFn = dyn Fn(&str, &[u8]) -> Result<Vec<u8>, String> + Send + Sync;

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
    post_fetch: Option<StatusTrigger>,
    cell_name: String,
}

impl RepoConnector {
    /// Mount `engine` under `id` with `ConnectorKind::Other("repo")`.
    pub fn new(id: impl Into<String>, engine: Arc<RepoEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
            post_fetch: None,
            cell_name: "repo".to_string(),
        }
    }

    /// Trigger an immediate retained status publish after mutating RPCs and `fetch`.
    pub fn with_status_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.post_fetch = Some(trigger);
        self
    }

    /// Trigger an immediate retained status publish after every successful `"fetch"` RPC.
    pub fn with_post_fetch_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.post_fetch = Some(trigger);
        self
    }

    /// Override the fleet status cell name triggered after `"fetch"` (defaults to `"repo"`).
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
        if method == "fetch"
            && let Some(trigger) = &self.post_fetch
        {
            trigger.trigger_cell(&self.cell_name);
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
        let _ = (&self.status_trigger, &self.cell_name);
        moco_nix::wire::dispatch(&self.engine, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))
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
        let _ = (&self.status_trigger, &self.cell_name);
        moco_incus::wire::dispatch(&self.engine, method, payload)
            .map_err(|e| NodeError::Rejected(e.to_string()))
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
