//! Wiring configured fleet cells onto `node::Connectors` and `FleetStatusPublisher`.
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hub_protocol::{LinkLabel, NodeId, SigningKey};
use moco_hub::{
    FleetStatusPublisher, IncusConnector, JobConnector, NixConnector, RepoConnector,
    SharedConnector, StatusTriggerRx, status_trigger_channel,
};
use moco_incus::IncusEngine;
use moco_job::JobRegistry;
use moco_nix::NixEngine;
use moco_repo::RepoEngine;
use node::connector::Connector;
use node::{Connectors, HubEndpoint, NodeConfig};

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

/// Assemble configured fleet cells onto [`node::Connectors`] and [`FleetStatusPublisher`],
/// sharing one [`Arc<JobRegistry>`] across `jobs-0`, `repo-0`, `nix-0`, and `incus-0` when
/// configured.
pub fn build_node(cfg: &DaemonConfig) -> Result<WiredNode, WiringError> {
    let (trigger, trigger_rx) = status_trigger_channel();
    let mut connectors = Connectors::new();
    let mut publisher = FleetStatusPublisher::new(cfg.node_id.clone());

    let shared_jobs = if let Some(job_cfg) = &cfg.job {
        let mut registry = JobRegistry::ungoverned()
            .map_err(|e| WiringError::JobRegistry(e.to_string()))?
            .with_node(cfg.node_id.clone());
        if let Some(ref state_dir) = job_cfg.state_dir {
            let dir = PathBuf::from(state_dir);
            std::fs::create_dir_all(&dir)
                .map_err(|e| WiringError::JobRegistry(format!("{}: {e}", dir.display())))?;
            registry = registry
                .with_dir(dir)
                .map_err(|e| WiringError::JobRegistry(e.to_string()))?;
        }
        let shared = Arc::new(registry);
        connectors.register(Box::new(JobConnector::new(
            job_cfg.connector_id.clone(),
            Arc::clone(&shared),
        )));
        Some(shared)
    } else {
        None
    };

    let mut repo_engine = RepoEngine::new(cfg.repos.clone()).with_proxy_env(cfg.proxy_env.clone());
    if let Some(ref jobs) = shared_jobs {
        repo_engine = repo_engine.with_jobs(Arc::clone(jobs));
    }
    let repo: Arc<dyn Connector> = Arc::new(
        RepoConnector::new("repo-0", Arc::new(repo_engine)).with_status_trigger(trigger.clone()),
    );
    connectors.register(Box::new(SharedConnector(Arc::clone(&repo))));
    publisher.register("repo", repo);

    if let Some(nix_cfg) = &cfg.nix {
        let mut nix_engine = NixEngine::new(nix_cfg.clone());
        if let Some(ref jobs) = shared_jobs {
            nix_engine = nix_engine.with_jobs(Arc::clone(jobs));
        }
        let nix: Arc<dyn Connector> = Arc::new(
            NixConnector::new("nix-0", Arc::new(nix_engine)).with_status_trigger(trigger.clone()),
        );
        connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
        publisher.register("nix", nix);
    }

    if let Some(incus_cfg) = &cfg.incus {
        let mut incus_engine = IncusEngine::new(incus_cfg.clone());
        if let Some(ref jobs) = shared_jobs {
            incus_engine = incus_engine.with_jobs(Arc::clone(jobs));
        }
        let incus: Arc<dyn Connector> = Arc::new(
            IncusConnector::new("incus-0", Arc::new(incus_engine)).with_status_trigger(trigger),
        );
        connectors.register(Box::new(SharedConnector(Arc::clone(&incus))));
        publisher.register("incus", incus);
    }

    let descriptors = connectors.descriptors();
    let mut node_config = NodeConfig::new(
        NodeId(cfg.node_id.clone()),
        LinkLabel(cfg.link.clone()),
        Some(HubEndpoint(cfg.hub_addr.clone())),
        descriptors,
        env!("CARGO_PKG_VERSION").to_string(),
    )
    .map_err(WiringError::HubConfig)?;

    if let Some(ref token) = cfg.auth_token {
        node_config = node_config.with_auth_token(token.clone());
    }
    if let Some(ref key_path) = cfg.private_key_file {
        let key = SigningKey::from_private_file(cfg.node_id.clone(), key_path)
            .map_err(WiringError::SigningKey)?;
        node_config = node_config.with_signing_key(key);
    }

    Ok(WiredNode {
        node_config,
        connectors: Arc::new(connectors),
        publisher: Arc::new(publisher),
        trigger_rx,
        status_interval: cfg.status_interval,
    })
}
