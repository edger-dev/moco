//! Connected node session driver for `moco-hub`.
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

use std::time::Duration;

use hub_protocol::HubError;
use hub_protocol::service::ConsumerApiClient;
use node::NodeConfig;

use crate::publisher::{FleetStatusPublisher, StatusTriggerRx};

/// Open a `ConsumerApi` lane on the node's `connection` and drive
/// [`FleetStatusPublisher`] (on connect, on demand, and every `interval`) until
/// the connection closes.
///
/// The hub's `ConnectionAuth` is shared per connection (`hub/src/serve.rs`), so
/// the node lane's authentication already covers the `ConsumerApi` lane. We
/// still (re)authenticate this lane explicitly when the config carries a token
/// or signing key, keeping the session self-sufficient if lanes ever stop
/// sharing auth.
pub async fn run_connected_session(
    connection: &vox::ConnectionHandle,
    config: &NodeConfig,
    publisher: &FleetStatusPublisher,
    interval: Duration,
    trigger_rx: &mut StatusTriggerRx,
) -> Result<(), String> {
    let client: ConsumerApiClient = connection
        .open_lane()
        .await
        .map_err(|e| format!("failed to open ConsumerApi lane on node connection: {e:?}"))?;
    authenticate_consumer_lane(&client, &config.auth_token, config.signing_key.as_deref()).await?;

    publisher
        .run_until_closed(connection, &client, interval, trigger_rx)
        .await;
    Ok(())
}

async fn authenticate_consumer_lane(
    client: &ConsumerApiClient,
    auth_token: &Option<String>,
    signing_key: Option<&hub_protocol::SigningKey>,
) -> Result<(), String> {
    if let Some(key) = signing_key {
        let challenge = client
            .authentication_challenge()
            .await
            .map_err(hub_error("authentication_challenge"))?;
        let proof = key
            .sign(&challenge)
            .map_err(|e| format!("signing the hub challenge failed: {e}"))?;
        client
            .authenticate_key(proof)
            .await
            .map_err(hub_error("authenticate_key"))?;
    } else if let Some(token) = auth_token {
        client
            .authenticate(token.clone())
            .await
            .map_err(hub_error("authenticate"))?;
    }
    Ok(())
}

fn hub_error(step: &str) -> impl FnOnce(vox::VoxError<HubError>) -> String + '_ {
    move |err| match err {
        vox::VoxError::User(hub_err) => {
            format!("ConsumerApi lane authentication failed: {hub_err:?}")
        }
        other => format!("ConsumerApi lane {step} transport error: {other:?}"),
    }
}
