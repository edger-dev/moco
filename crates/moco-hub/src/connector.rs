//! Connector adapter stubs for `moco-hub` (TDD pre-implementation scaffold).
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b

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
        let _ = &self.dispatch;
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: self.kind.clone(),
        }
    }

    fn call(&self, _method: &str, _payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        Err(NodeError::Rejected("not yet implemented".into()))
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
    pub fn new(id: impl Into<String>, engine: Arc<RepoEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
            post_fetch: None,
            cell_name: "repo".to_string(),
        }
    }

    pub fn with_post_fetch_trigger(mut self, trigger: StatusTrigger) -> Self {
        self.post_fetch = Some(trigger);
        self
    }

    pub fn with_cell_name(mut self, cell_name: impl Into<String>) -> Self {
        self.cell_name = cell_name.into();
        self
    }

    pub fn engine(&self) -> &Arc<RepoEngine> {
        &self.engine
    }
}

impl Connector for RepoConnector {
    fn descriptor(&self) -> ConnectorDescriptor {
        let _ = (&self.post_fetch, &self.cell_name);
        ConnectorDescriptor {
            id: self.id.clone(),
            kind: ConnectorKind::Other("repo".into()),
        }
    }

    fn call(&self, _method: &str, _payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        Err(NodeError::Rejected("not yet implemented".into()))
    }
}

/// Mounts a [`NixEngine`] as a `node::connector::Connector`.
pub struct NixConnector {
    id: String,
    engine: Arc<NixEngine>,
}

impl NixConnector {
    pub fn new(id: impl Into<String>, engine: Arc<NixEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
        }
    }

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

    fn call(&self, _method: &str, _payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        Err(NodeError::Rejected("not yet implemented".into()))
    }
}

/// Mounts an [`IncusEngine`] as a `node::connector::Connector`.
pub struct IncusConnector {
    id: String,
    engine: Arc<IncusEngine>,
}

impl IncusConnector {
    pub fn new(id: impl Into<String>, engine: Arc<IncusEngine>) -> Self {
        Self {
            id: id.into(),
            engine,
        }
    }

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

    fn call(&self, _method: &str, _payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        Err(NodeError::Rejected("not yet implemented".into()))
    }
}

/// Mounts a [`JobRegistry`] as a `node::connector::Connector`.
pub struct JobConnector {
    id: String,
    registry: Arc<JobRegistry>,
}

impl JobConnector {
    pub fn new(id: impl Into<String>, registry: Arc<JobRegistry>) -> Self {
        Self {
            id: id.into(),
            registry,
        }
    }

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

    fn call(&self, _method: &str, _payload: &[u8]) -> Result<Vec<u8>, NodeError> {
        Err(NodeError::Rejected("not yet implemented".into()))
    }
}
