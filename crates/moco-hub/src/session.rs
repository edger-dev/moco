//! Connected node session helper stub (TDD pre-implementation scaffold).
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b

use std::time::Duration;

use crate::publisher::{FleetStatusPublisher, StatusTriggerRx};

/// Drive a connected node session's retained status publisher until the hub
/// connection closes.
pub async fn run_connected_session(
    connection: &vox::ConnectionHandle,
    _publisher: &FleetStatusPublisher,
    _interval: Duration,
    _trigger_rx: &mut StatusTriggerRx,
) -> Result<(), String> {
    connection.closed().await;
    Ok(())
}
