//! Retained fleet status publisher for `moco-hub`.
//!
//! Calls each mounted cell's `"status"` byte-dispatch method and publishes the
//! opaque Styx bytes to `fleet.<node_id>.<cell>` with `retain: true` on connect,
//! on demand (e.g. post-fetch), and on a periodic interval.
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use hub_protocol::service::ConsumerApiClient;
use hub_protocol::{HubError, HubEvent, NodeError};
use node::connector::Connector;
use tokio::sync::{mpsc, oneshot};

/// Canonical fleet status topic for one `(node_id, cell)` pair.
pub fn fleet_topic(node_id: &str, cell: &str) -> String {
    format!("fleet.{node_id}.{cell}")
}

/// Log every failed publish outcome without stopping the publisher loop; the
/// next tick or trigger retries.
fn log_outcomes(node_id: &str, outcomes: &[PublishOutcome]) {
    for outcome in outcomes {
        if let Err(err) = &outcome.result {
            eprintln!(
                "moco-hub: publish failed for {node_id} cell `{}` topic `{}`: {err}",
                outcome.cell, outcome.topic
            );
        }
    }
}

struct TriggerRequest {
    cell: Option<String>,
    ack: Option<oneshot::Sender<Result<u32, String>>>,
}

/// Cloneable trigger handle used to request an immediate status publish (e.g. post-fetch).
#[derive(Clone, Debug)]
pub struct StatusTrigger {
    tx: mpsc::UnboundedSender<TriggerRequest>,
}

impl StatusTrigger {
    /// Request an immediate publish of all registered fleet cells.
    pub fn trigger_all(&self) {
        let _ = self.tx.send(TriggerRequest {
            cell: None,
            ack: None,
        });
    }

    /// Request an immediate publish of one named cell (e.g. `"repo"`).
    pub fn trigger_cell(&self, cell: impl Into<String>) {
        let _ = self.tx.send(TriggerRequest {
            cell: Some(cell.into()),
            ack: None,
        });
    }

    /// Request an immediate retained publish of `cell` and wait for the hub's
    /// publish acknowledgement — proving live end-to-end hub connectivity.
    pub async fn publish_cell_verified(&self, cell: impl Into<String>) -> Result<u32, String> {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.tx
            .send(TriggerRequest {
                cell: Some(cell.into()),
                ack: Some(ack_tx),
            })
            .map_err(|_| "status publisher channel is closed".to_string())?;
        ack_rx
            .await
            .map_err(|_| "status publisher exited before acknowledging publish".to_string())?
    }

    /// Returns `true` when the paired [`StatusTriggerRx`] has been dropped.
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Completes when the paired [`StatusTriggerRx`] is dropped.
    pub async fn closed(&self) {
        self.tx.closed().await;
    }
}

/// Receiving half of a [`StatusTrigger`] channel.
pub struct StatusTriggerRx {
    rx: mpsc::UnboundedReceiver<TriggerRequest>,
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
    /// Create a publisher for `node_id`.
    pub fn new(node_id: impl Into<String>) -> Self {
        Self {
            node_id: node_id.into(),
            cells: Vec::new(),
        }
    }

    /// Builder helper adding one cell connector under `cell`.
    pub fn with_cell(mut self, cell: impl Into<String>, connector: Arc<dyn Connector>) -> Self {
        self.register(cell, connector);
        self
    }

    /// Register a cell connector whose `"status"` method will be published to
    /// `fleet.<node_id>.<cell>`.
    pub fn register(
        &mut self,
        cell: impl Into<String>,
        connector: Arc<dyn Connector>,
    ) -> &mut Self {
        self.cells.push((cell.into(), connector));
        self
    }

    /// Node identity used in topic names and `HubEvent.publisher`.
    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    /// Registered cell names in registration order.
    pub fn cell_names(&self) -> Vec<&str> {
        self.cells.iter().map(|(name, _)| name.as_str()).collect()
    }

    /// Topic name for `cell` on this node.
    pub fn topic_for(&self, cell: &str) -> String {
        fleet_topic(&self.node_id, cell)
    }

    /// Collect `"status"` bytes from `cell` and publish them retained to the hub.
    pub async fn publish_cell(
        &self,
        client: &ConsumerApiClient,
        cell: &str,
    ) -> Result<u32, PublishError> {
        let connector = self
            .cells
            .iter()
            .find(|(name, _)| name == cell)
            .map(|(_, c)| Arc::clone(c))
            .ok_or_else(|| PublishError::UnknownCell(cell.to_string()))?;

        let payload = tokio::task::spawn_blocking(move || connector.call("status", b"{}"))
            .await
            .map_err(|e| PublishError::TaskJoin(e.to_string()))?
            .map_err(PublishError::Cell)?;

        let event =
            HubEvent::retained(self.topic_for(cell), payload).with_publisher(self.node_id.clone());

        client.publish(event).await.map_err(|err| match err {
            vox::VoxError::User(hub_err) => PublishError::Hub(*hub_err),
            other => PublishError::Transport(format!("{other:?}")),
        })
    }

    /// Collect and publish retained `"status"` snapshots for all registered cells.
    ///
    /// Failures on one cell are returned in its [`PublishOutcome`] without
    /// preventing sibling cells from publishing.
    pub async fn publish_all(&self, client: &ConsumerApiClient) -> Vec<PublishOutcome> {
        let mut outcomes = Vec::with_capacity(self.cells.len());
        for (cell, _) in &self.cells {
            let topic = self.topic_for(cell);
            let result = self.publish_cell(client, cell).await;
            outcomes.push(PublishOutcome {
                cell: cell.clone(),
                topic,
                result,
            });
        }
        outcomes
    }

    /// Publish immediately on connect, then respond to on-demand triggers and
    /// periodic `interval` ticks until `connection` closes.
    pub async fn run_until_closed(
        &self,
        connection: &vox::ConnectionHandle,
        client: &ConsumerApiClient,
        interval: Duration,
        trigger_rx: &mut StatusTriggerRx,
    ) {
        let node_id = self.node_id.clone();
        let initial = self.publish_all(client).await;
        log_outcomes(&node_id, &initial);

        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Consume the immediate first tick; we just published on connect.
        ticker.tick().await;

        let mut triggers_open = true;
        loop {
            tokio::select! {
                _ = connection.closed() => return,
                _ = ticker.tick() => {
                    let outcomes = self.publish_all(client).await;
                    log_outcomes(&self.node_id, &outcomes);
                }
                req = recv_trigger(&mut trigger_rx.rx), if triggers_open => {
                    match req {
                        Some(TriggerRequest { cell: Some(cell), ack }) => {
                            let res = self.publish_cell(client, &cell).await;
                            if let Err(ref err) = res {
                                eprintln!(
                                    "moco-hub: publish failed for {} cell `{cell}` topic `{}`: {err}",
                                    self.node_id,
                                    self.topic_for(&cell)
                                );
                            }
                            if let Some(ack) = ack {
                                let _ = ack.send(res.map_err(|e| e.to_string()));
                            }
                        }
                        Some(TriggerRequest { cell: None, ack }) => {
                            let outcomes = self.publish_all(client).await;
                            log_outcomes(&self.node_id, &outcomes);
                            if let Some(ack) = ack {
                                let _ = ack.send(Ok(outcomes.len() as u32));
                            }
                        }
                        None => {
                            triggers_open = false;
                        }
                    }
                }
            }
        }
    }
}

async fn recv_trigger(rx: &mut mpsc::UnboundedReceiver<TriggerRequest>) -> Option<TriggerRequest> {
    rx.recv().await
}
