//! Retained fleet status publisher stub (TDD pre-implementation scaffold).
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use hub_protocol::service::ConsumerApiClient;
use hub_protocol::{HubError, NodeError};
use node::connector::Connector;
use tokio::sync::mpsc;

/// Canonical fleet status topic for one `(node_id, cell)` pair.
pub fn fleet_topic(node_id: &str, cell: &str) -> String {
    format!("fleet.{node_id}.{cell}")
}

/// Cloneable trigger handle used to request an immediate status publish (e.g. post-fetch).
#[derive(Clone, Debug)]
pub struct StatusTrigger {
    tx: mpsc::UnboundedSender<Option<String>>,
}

impl StatusTrigger {
    /// Request an immediate publish of all registered fleet cells.
    pub fn trigger_all(&self) {
        let _ = self.tx.send(None);
    }

    /// Request an immediate publish of one named cell (e.g. `"repo"`).
    pub fn trigger_cell(&self, cell: impl Into<String>) {
        let _ = self.tx.send(Some(cell.into()));
    }
}

/// Receiving half of a [`StatusTrigger`] channel.
pub struct StatusTriggerRx {
    rx: mpsc::UnboundedReceiver<Option<String>>,
}

/// Create a paired trigger handle and receiver for on-demand publishes.
pub fn status_trigger_channel() -> (StatusTrigger, StatusTriggerRx) {
    let (tx, rx) = mpsc::unbounded_channel();
    (StatusTrigger { tx }, StatusTriggerRx { rx })
}

/// Why one cell's status snapshot could not be published.
#[derive(Debug)]
pub enum PublishError {
    UnknownCell(String),
    Cell(NodeError),
    TaskJoin(String),
    Hub(HubError),
    Transport(String),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PublishError::UnknownCell(cell) => {
                write!(f, "no fleet status cell registered as `{cell}`")
            }
            PublishError::Cell(e) => write!(f, "cell status failed: {e:?}"),
            PublishError::TaskJoin(e) => write!(f, "status worker join failed: {e}"),
            PublishError::Hub(e) => write!(f, "hub rejected publish: {e:?}"),
            PublishError::Transport(e) => write!(f, "publish transport error: {e}"),
        }
    }
}

impl std::error::Error for PublishError {}

/// Result of attempting to publish one cell's retained status snapshot.
#[derive(Debug)]
pub struct PublishOutcome {
    pub cell: String,
    pub topic: String,
    pub result: Result<u32, PublishError>,
}

/// Publishes opaque `"status"` snapshots from mounted cells to `fleet.<node>.<cell>`
/// with `retain: true`.
pub struct FleetStatusPublisher {
    node_id: String,
    cells: Vec<(String, Arc<dyn Connector>)>,
}

impl FleetStatusPublisher {
    pub fn new(node_id: impl Into<String>) -> Self {
        Self {
            node_id: node_id.into(),
            cells: Vec::new(),
        }
    }

    pub fn with_cell(mut self, cell: impl Into<String>, connector: Arc<dyn Connector>) -> Self {
        self.register(cell, connector);
        self
    }

    pub fn register(
        &mut self,
        cell: impl Into<String>,
        connector: Arc<dyn Connector>,
    ) -> &mut Self {
        self.cells.push((cell.into(), connector));
        self
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn cell_names(&self) -> Vec<&str> {
        self.cells.iter().map(|(name, _)| name.as_str()).collect()
    }

    pub fn topic_for(&self, cell: &str) -> String {
        fleet_topic(&self.node_id, cell)
    }

    pub async fn publish_cell(
        &self,
        _client: &ConsumerApiClient,
        cell: &str,
    ) -> Result<u32, PublishError> {
        Err(PublishError::UnknownCell(cell.to_string()))
    }

    pub async fn publish_all(&self, _client: &ConsumerApiClient) -> Vec<PublishOutcome> {
        Vec::new()
    }

    pub async fn run_until_closed(
        &self,
        connection: &vox::ConnectionHandle,
        _client: &ConsumerApiClient,
        _interval: Duration,
        trigger_rx: &mut StatusTriggerRx,
    ) {
        let _ = &trigger_rx.rx;
        connection.closed().await;
    }
}
