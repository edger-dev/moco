//! Connected node session driver for `moco-hub`.
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

use std::time::Duration;

use hub_protocol::service::ConsumerApiClient;

use crate::publisher::{FleetStatusPublisher, StatusTriggerRx};

/// Open a `ConsumerApi` lane on an already-authenticated node `connection` and
/// drive [`FleetStatusPublisher`] (on connect, on demand, and every `interval`)
/// until the connection closes.
pub async fn run_connected_session(
    connection: &vox::ConnectionHandle,
    publisher: &FleetStatusPublisher,
    interval: Duration,
    trigger_rx: &mut StatusTriggerRx,
) -> Result<(), String> {
    let client: ConsumerApiClient = connection
        .open_lane()
        .await
        .map_err(|e| format!("failed to open ConsumerApi lane on node connection: {e:?}"))?;

    publisher
        .run_until_closed(connection, &client, interval, trigger_rx)
        .await;
    Ok(())
}
