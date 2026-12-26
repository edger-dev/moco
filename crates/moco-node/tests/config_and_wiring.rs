//! TDD tests for `moco-node` Styx config loading, env overrides, and cell wiring.
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76

use std::collections::BTreeMap;
use std::time::Duration;

use hub_protocol::ConnectorKind;
use moco_nix::Platform;
use moco_node::{ConfigError, DEFAULT_STATUS_INTERVAL_SECS, DaemonConfig, build_node};
use tempfile::TempDir;

fn env_map(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    move |k: &str| map.get(k).cloned()
}

#[test]
fn loads_styx_config_file_and_applies_env_overrides() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("moco-node.styx");
    std::fs::write(
        &cfg_path,
        r#"
node_id "from-file"
link "stable"
hub_addr "tcp://127.0.0.1:15400"
status_interval_secs 45
repos (
  { name "moco", path "/srv/moco", branch "main", auto_sync true }
  { name "hub", path "/srv/hub" }
)
nix {
  enabled true
  platform "nixos"
  current_system "/run/current-system"
  system_profiles_dir "/nix/var/nix/profiles"
  home_manager_profile "/home/yj/.local/state/nix/profiles/home-manager"
  auto_update true
}
incus {
  enabled true
  incus_bin "/usr/bin/incus"
  self_node_ids {
    yolo "node-yolo"
    sora "node-sora"
  }
}
job {
  enabled true
  connector_id "jobs-0"
}
"#,
    )
    .expect("write styx config");

    // File-only load.
    let cfg = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        cfg_path.to_str().expect("utf8"),
    )]))
    .expect("load styx config");
    assert_eq!(cfg.node_id, "from-file");
    assert_eq!(cfg.link, "stable");
    assert_eq!(cfg.hub_addr, "tcp://127.0.0.1:15400");
    assert_eq!(cfg.status_interval, Duration::from_secs(45));
    assert_eq!(cfg.repos.len(), 2);
    assert_eq!(cfg.repos[0].name, "moco");
    assert!(cfg.repos[0].auto_sync);
    assert_eq!(cfg.repos[1].branch, "main");
    assert!(!cfg.repos[1].auto_sync);

    let nix = cfg.nix.as_ref().expect("nix configured");
    assert_eq!(nix.platform, Platform::NixOS);
    assert!(nix.auto_update);

    let incus = cfg.incus.as_ref().expect("incus configured");
    assert_eq!(
        incus.self_node_ids.get("yolo").map(String::as_str),
        Some("node-yolo")
    );
    assert_eq!(
        incus.self_node_ids.get("sora").map(String::as_str),
        Some("node-sora")
    );

    // Env overrides take precedence over config file fields.
    let overridden = DaemonConfig::load_with_env(env_map(&[
        ("MOCO_NODE_CONFIG", cfg_path.to_str().expect("utf8")),
        ("NODE_ID", "override-node"),
        ("NODE_LINK", "backup"),
        ("HUB_ADDR", "wss://hub.example.com/ws"),
        ("HUB_AUTH_TOKEN", "secret-token"),
        ("HUB_PRIVATE_KEY_FILE", "/etc/moco/node.key"),
        ("MOCO_STATUS_INTERVAL_SECS", "15"),
    ]))
    .expect("load with env overrides");
    assert_eq!(overridden.node_id, "override-node");
    assert_eq!(overridden.link, "backup");
    assert_eq!(overridden.hub_addr, "wss://hub.example.com/ws");
    assert_eq!(overridden.auth_token.as_deref(), Some("secret-token"));
    assert_eq!(
        overridden
            .private_key_file
            .as_deref()
            .and_then(|p| p.to_str()),
        Some("/etc/moco/node.key")
    );
    assert_eq!(overridden.status_interval, Duration::from_secs(15));
}

#[test]
fn env_only_config_uses_defaults_and_rejects_invalid_inputs() {
    let minimal = DaemonConfig::load_with_env(env_map(&[
        ("NODE_ID", "minimal-node"),
        ("HUB_ADDR", "127.0.0.1:15400"),
    ]))
    .expect("env-only config");
    assert_eq!(minimal.node_id, "minimal-node");
    assert_eq!(minimal.link, "stable");
    assert_eq!(
        minimal.status_interval,
        Duration::from_secs(DEFAULT_STATUS_INTERVAL_SECS)
    );
    assert!(minimal.nix.is_some());
    assert!(minimal.incus.is_none());
    assert!(minimal.job.is_none());

    // Missing HUB_ADDR fails with ConfigError::MissingHub.
    let missing_hub =
        DaemonConfig::load_with_env(env_map(&[("NODE_ID", "n1")])).expect_err("missing hub");
    assert!(matches!(missing_hub, ConfigError::MissingHub));

    // Invalid interval fails cleanly.
    let bad_interval = DaemonConfig::load_with_env(env_map(&[
        ("HUB_ADDR", "127.0.0.1:15400"),
        ("MOCO_STATUS_INTERVAL_SECS", "0"),
    ]))
    .expect_err("zero interval must fail");
    assert!(matches!(bad_interval, ConfigError::InvalidEnv { .. }));

    // Unsupported hub URL scheme fails fast.
    let bad_scheme =
        DaemonConfig::load_with_env(env_map(&[("HUB_ADDR", "http://127.0.0.1:15400")]))
            .expect_err("http scheme must fail");
    assert!(matches!(bad_scheme, ConfigError::InvalidValue { .. }));

    // Malformed Styx config file fails with FileParse (never silently ignored).
    let dir = TempDir::new().expect("tempdir");
    let broken = dir.path().join("broken.styx");
    std::fs::write(&broken, "node_id {{{ not valid styx").expect("write broken");
    let parse_err = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        broken.to_str().expect("utf8"),
    )]))
    .expect_err("broken styx must fail");
    assert!(matches!(parse_err, ConfigError::FileParse { .. }));

    // Missing Styx config file fails with FileRead.
    let missing_file = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        dir.path().join("missing.styx").to_str().expect("utf8"),
    )]))
    .expect_err("missing config file must fail");
    assert!(matches!(missing_file, ConfigError::FileRead { .. }));
}

#[test]
fn build_node_mounts_configured_connectors_and_publisher_cells() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("node.styx");
    let job_dir = dir.path().join("jobs");
    std::fs::write(
        &cfg_path,
        format!(
            r#"
node_id "wired-node"
hub_addr "tcp://127.0.0.1:15400"
nix {{ enabled true }}
incus {{ enabled true }}
job {{ enabled true, connector_id "jobs-0", state_dir "{}" }}
"#,
            job_dir.display()
        ),
    )
    .expect("write config");

    let cfg = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        cfg_path.to_str().expect("utf8"),
    )]))
    .expect("load config");

    let wired = build_node(&cfg).expect("build node");
    assert_eq!(wired.node_config.node.0, "wired-node");
    let kinds: Vec<ConnectorKind> = wired
        .node_config
        .connectors
        .iter()
        .map(|d| d.kind.clone())
        .collect();
    assert!(kinds.contains(&ConnectorKind::Other("repo".into())));
    assert!(kinds.contains(&ConnectorKind::Other("nix".into())));
    assert!(kinds.contains(&ConnectorKind::Other("incus".into())));
    assert!(kinds.contains(&ConnectorKind::ProcessManager));

    let pub_cells = wired.publisher.cell_names();
    assert_eq!(pub_cells, vec!["repo", "nix", "incus"]);
}

#[test]
fn loads_proxy_env_defaults_job_state_dir_and_shares_job_registry_across_cells() {
    let dir = TempDir::new().expect("tempdir");
    let xdg_state = dir.path().join("xdg-state");
    let cfg_path = dir.path().join("node.styx");
    std::fs::write(
        &cfg_path,
        r#"
node_id "proxy-node"
hub_addr "tcp://127.0.0.1:15400"
proxy_env {
  HTTP_PROXY "http://127.0.0.1:8888"
  HTTPS_PROXY "http://127.0.0.1:8888"
}
nix {
  enabled true
  platform "nixos"
}
job {}
"#,
    )
    .expect("write config");

    let cfg = DaemonConfig::load_with_env(env_map(&[
        ("MOCO_NODE_CONFIG", cfg_path.to_str().expect("utf8")),
        ("XDG_STATE_HOME", xdg_state.to_str().expect("utf8")),
    ]))
    .expect("load config with proxy_env and default job state_dir");

    assert_eq!(
        cfg.proxy_env.get("HTTP_PROXY").map(String::as_str),
        Some("http://127.0.0.1:8888")
    );
    assert_eq!(
        cfg.nix
            .as_ref()
            .expect("nix configured")
            .proxy_env
            .get("HTTPS_PROXY")
            .map(String::as_str),
        Some("http://127.0.0.1:8888")
    );

    let job_cfg = cfg.job.as_ref().expect("job block defaults enabled=true");
    assert_eq!(
        job_cfg.state_dir.as_deref(),
        Some(
            xdg_state
                .join("moco-node")
                .join("jobs")
                .to_string_lossy()
                .as_ref()
        )
    );

    let wired = build_node(&cfg).expect("build wired node");
    let descriptors: Vec<String> = wired
        .node_config
        .connectors
        .iter()
        .map(|d| d.id.clone())
        .collect();
    assert!(descriptors.contains(&"jobs-0".to_string()));
    assert!(descriptors.contains(&"repo-0".to_string()));
    assert!(descriptors.contains(&"nix-0".to_string()));
    assert!(xdg_state.join("moco-node").join("jobs").exists());
}

#[test]
fn loads_nix_tier2_rollback_config_and_rejects_zero_timeout() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("tier2.styx");
    std::fs::write(
        &cfg_path,
        r#"
node_id "hub-node"
hub_addr "tcp://127.0.0.1:15400"
nix {
  enabled true
  platform "nixos"
  require_external_confirm true
  rollback_timeout_secs 180
}
"#,
    )
    .expect("write tier2 config");

    let cfg = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        cfg_path.to_str().expect("utf8"),
    )]))
    .expect("load tier2 config");

    let nix = cfg.nix.as_ref().expect("nix configured");
    assert!(nix.require_external_confirm);
    assert_eq!(nix.default_rollback_timeout_secs, Some(180));

    let bad_path = dir.path().join("tier2-zero.styx");
    std::fs::write(
        &bad_path,
        r#"
node_id "hub-node"
hub_addr "tcp://127.0.0.1:15400"
nix {
  enabled true
  rollback_timeout_secs 0
}
"#,
    )
    .expect("write zero-timeout config");

    let err = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        bad_path.to_str().expect("utf8"),
    )]))
    .expect_err("rollback_timeout_secs=0 must be rejected");
    assert!(matches!(err, ConfigError::InvalidValue { .. }));
}

#[test]
fn loads_nix_use_sudo_and_resolves_flake_repo_alias() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_path = dir.path().join("sudo-and-alias.styx");
    std::fs::write(
        &cfg_path,
        r#"
node_id "p2"
hub_addr "tcp://127.0.0.1:15400"
repos (
  { name "flakes", path "/home/yjpark/.flakes", branch "main" }
)
nix {
  enabled true
  platform "nixos"
  flake_repo "flakes"
  use_sudo true
}
"#,
    )
    .expect("write config");

    let cfg = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        cfg_path.to_str().expect("utf8"),
    )]))
    .expect("load config");

    let nix = cfg.nix.as_ref().expect("nix configured");
    assert_eq!(nix.use_sudo, Some(true));
    assert_eq!(
        nix.flake_repo.as_deref(),
        Some(std::path::Path::new("/home/yjpark/.flakes"))
    );

    let direct_path = dir.path().join("direct-path.styx");
    std::fs::write(
        &direct_path,
        r#"
node_id "hub"
hub_addr "tcp://127.0.0.1:15400"
nix {
  enabled true
  platform "nixos"
  flake_repo "/var/lib/moco-node/flakes"
  use_sudo false
}
"#,
    )
    .expect("write direct-path config");

    let direct = DaemonConfig::load_with_env(env_map(&[(
        "MOCO_NODE_CONFIG",
        direct_path.to_str().expect("utf8"),
    )]))
    .expect("load direct-path config");

    let direct_nix = direct.nix.as_ref().expect("nix configured");
    assert_eq!(direct_nix.use_sudo, Some(false));
    assert_eq!(
        direct_nix.flake_repo.as_deref(),
        Some(std::path::Path::new("/var/lib/moco-node/flakes"))
    );
}
