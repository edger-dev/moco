//! Wiring stub for `moco-node` (TDD pre-implementation scaffold).
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use moco_hub::{FleetStatusPublisher, StatusTriggerRx};
use node::{Connectors, NodeConfig};

use crate::config::DaemonConfig;

/// Assembled connectors, node config, and status publisher ready to dial the hub.
pub struct WiredNode {
    pub node_config: NodeConfig,
    pub connectors: Arc<Connectors>,
    pub publisher: Arc<FleetStatusPublisher>,
    pub trigger_rx: StatusTriggerRx,
    pub status_interval: Duration,
}

/// Why the node's connectors or hub config could not be wired.
#[derive(Debug)]
pub enum WiringError {
    HubConfig(node::ConfigError),
    SigningKey(String),
    JobRegistry(String),
}

impl fmt::Display for WiringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WiringError::HubConfig(e) => write!(f, "hub config error: {e}"),
            WiringError::SigningKey(e) => write!(f, "signing key error: {e}"),
            WiringError::JobRegistry(e) => write!(f, "job registry error: {e}"),
        }
    }
}

impl std::error::Error for WiringError {}

/// Assemble configured fleet cells onto [`node::Connectors`] and [`FleetStatusPublisher`].
pub fn build_node(_cfg: &DaemonConfig) -> Result<WiredNode, WiringError> {
    Err(WiringError::HubConfig(node::ConfigError::MissingHub))
}
