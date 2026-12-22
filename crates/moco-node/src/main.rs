//! `moco-node` — standalone fleet node daemon composition root.
//!
//! Reads Styx config (`MOCO_NODE_CONFIG`) and/or env overrides (`NODE_ID`,
//! `NODE_LINK`, `HUB_ADDR`, `HUB_AUTH_TOKEN`, `HUB_PRIVATE_KEY_FILE`,
//! `MOCO_STATUS_INTERVAL_SECS`), mounts configured fleet cells via `moco-hub`,
//! dials the hub over TCP or WebSocket with reconnect backoff, and runs the
//! retained status publisher loop.
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

use std::sync::Arc;
use std::time::Duration;

use node::Backoff;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    node::install_crypto_provider();
    let cfg = moco_node::DaemonConfig::load_with_env(|k| std::env::var(k).ok())?;
    let mut wired = moco_node::build_node(&cfg)?;

    let use_ws = matches!(
        wired.node_config.hub.0.split_once("://"),
        Some(("ws" | "wss", _))
    );

    println!(
        "moco-node {:?} link {:?} dialing {} ({} connector(s), publishing {:?} every {}s)",
        wired.node_config.node.0,
        wired.node_config.link.0,
        wired.node_config.hub.0,
        wired.node_config.connectors.len(),
        wired.publisher.cell_names(),
        wired.status_interval.as_secs(),
    );

    let backoff = Backoff {
        initial: Duration::from_millis(200),
        max: Duration::from_secs(5),
    };
    let mut failures: u32 = 0;

    loop {
        let delay = backoff.delay(failures);
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }

        let connected = if use_ws {
            match node::websocket::dial(&wired.node_config.hub).await {
                Ok(Some(link)) => {
                    node::serve_and_register_with(
                        link,
                        &wired.node_config,
                        Arc::clone(&wired.connectors),
                    )
                    .await
                }
                Ok(None) => {
                    failures = failures.saturating_add(1);
                    continue;
                }
                Err(err) => return Err(err.into()),
            }
        } else {
            match node::tcp::dial(&wired.node_config.hub).await {
                Ok(Some(link)) => {
                    node::serve_and_register_with(
                        link,
                        &wired.node_config,
                        Arc::clone(&wired.connectors),
                    )
                    .await
                }
                Ok(None) => {
                    failures = failures.saturating_add(1);
                    continue;
                }
                Err(err) => return Err(err.into()),
            }
        };

        match connected {
            Ok(connection) => {
                failures = 0;
                if let Err(err) = moco_hub::run_connected_session(
                    &connection,
                    &wired.node_config,
                    &wired.publisher,
                    wired.status_interval,
                    &mut wired.trigger_rx,
                )
                .await
                {
                    eprintln!("moco-node session error: {err}");
                    let _ = connection.shutdown();
                    connection.closed().await;
                }
                eprintln!("moco-node hub connection closed; re-dialing");
            }
            Err(err) => {
                failures = failures.saturating_add(1);
                eprintln!("moco-node register failed ({err}); retrying");
            }
        }
    }
}
