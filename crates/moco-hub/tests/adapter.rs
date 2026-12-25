//! Unit and in-process TCP hub integration tests for `moco-hub`.
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use std::collections::BTreeMap;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use hub::{HubListener, ServedHub};
use hub_protocol::service::ConsumerApiClient;
use hub_protocol::{
    ConnectorKind, HubEvent, LinkLabel, LinkSelector, NodeError, NodeId, RouteError, RoutedCall,
};
use moco_hub::{
    ByteDispatchConnector, FleetStatusPublisher, IncusConnector, JobConnector, NixConnector,
    RepoConnector, SharedConnector, fleet_topic, status_trigger_channel,
};
use moco_incus::{ContainerKind, ContainerState, IncusConfig, IncusEngine};
use moco_job::{JobRegistry, JobStatus};
use moco_nix::{NixConfig, NixEngine, NixStatus, Platform};
use moco_repo::{RepoConfig, RepoEngine};
use node::connector::Connector as _;
use node::{Connectors, HubEndpoint, NodeConfig};
use tempfile::TempDir;

const INCUS_FIXTURE: &str = r#"[
  {
    "name": "yolo",
    "status": "Running",
    "config": { "image.os": "NixOS" },
    "state": {
      "status": "Running",
      "network": {
        "eth0": {
          "type": "broadcast",
          "addresses": [
            { "family": "inet", "address": "10.0.10.20", "netmask": "24", "scope": "global" }
          ]
        }
      }
    },
    "snapshots": [
      { "name": "snap0", "created_at": "2026-12-20T00:00:00Z" }
    ]
  }
]"#;

#[allow(clippy::expect_used, reason = "test harness helper")]
fn run_git(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test User")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test User")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn setup_test_engines() -> (
    TempDir,
    PathBuf,
    Arc<RepoEngine>,
    Arc<NixEngine>,
    Arc<IncusEngine>,
) {
    let dir = TempDir::new().expect("tempdir");

    // 1. Bare remote + local git repo on main.
    let bare = dir.path().join("remote.git");
    let local = dir.path().join("moco");
    std::fs::create_dir(&bare).expect("mkdir bare");
    run_git(&bare, &["init", "--bare", "--initial-branch=main"]);
    run_git(
        dir.path(),
        &[
            "clone",
            bare.to_str().expect("utf8"),
            local.to_str().expect("utf8"),
        ],
    );
    run_git(&local, &["checkout", "-B", "main"]);
    std::fs::write(local.join("README.md"), "moco\n").expect("write readme");
    run_git(&local, &["add", "README.md"]);
    run_git(&local, &["commit", "-m", "init repo"]);
    run_git(&local, &["push", "-u", "origin", "main"]);

    let repo_engine = Arc::new(RepoEngine::new(vec![RepoConfig {
        name: "moco".into(),
        path: local.to_string_lossy().into_owned(),
        branch: "main".into(),
        auto_sync: true,
    }]));

    // 2. NixOS profile symlink tree.
    let sys_profiles = dir.path().join("nix-profiles");
    std::fs::create_dir(&sys_profiles).expect("mkdir nix-profiles");
    let store_path =
        "/nix/store/wygfia4srpscy67q3ih1dn5n1b4gbqwl-nixos-system-yolo-lxc-27.05.20261209.a349d4b";
    let current_system = dir.path().join("current-system");
    symlink(store_path, &current_system).expect("symlink current-system");
    symlink(store_path, sys_profiles.join("system-36-link")).expect("symlink 36");

    let nix_engine = Arc::new(NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        system_profiles_dir: Some(sys_profiles),
        home_manager_profile: None,
        auto_update: true,
        ..Default::default()
    }));

    // 3. Fake incus binary script.
    let fixture = dir.path().join("incus.json");
    std::fs::write(&fixture, INCUS_FIXTURE).expect("write fixture");
    let fake_incus = dir.path().join("fake-incus");
    std::fs::write(
        &fake_incus,
        format!("#!/bin/sh\ncat '{}'\n", fixture.display()),
    )
    .expect("write fake-incus");
    std::fs::set_permissions(&fake_incus, std::fs::Permissions::from_mode(0o755))
        .expect("chmod fake-incus");

    let mut self_node_ids = BTreeMap::new();
    self_node_ids.insert("yolo".to_string(), "node-yolo".to_string());
    let incus_engine = Arc::new(IncusEngine::new(IncusConfig {
        self_node_ids,
        incus_bin: Some(fake_incus),
        ..Default::default()
    }));

    (dir, bare, repo_engine, nix_engine, incus_engine)
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn owned(got: vox::SelfRef<HubEvent>) -> HubEvent {
    let mut out = None;
    let _ = got.map(|e| out = Some(e));
    out.expect("event")
}

#[allow(clippy::expect_used, reason = "test harness helper")]
async fn recv_event(rx: &mut vox::Rx<HubEvent>) -> HubEvent {
    owned(
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("event arrived in time")
            .expect("vox rx ok")
            .expect("stream still open"),
    )
}

#[allow(clippy::expect_used, reason = "test harness helper")]
async fn consumer_tcp(addr: &str) -> ConsumerApiClient {
    let socket = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect tcp");
    vox::initiator_on(vox::transport::tcp::StreamLink::tcp(socket))
        .establish_connection()
        .await
        .expect("consumer establish")
        .open_lane()
        .await
        .expect("open ConsumerApi lane")
}

#[test]
fn connectors_expose_descriptors_dispatch_and_map_errors_to_rejected() {
    let (_dir, _bare, repo_engine, nix_engine, incus_engine) = setup_test_engines();

    let repo = RepoConnector::new("repo-0", repo_engine);
    let nix = NixConnector::new("nix-0", nix_engine);
    let incus = IncusConnector::new("incus-0", incus_engine);

    assert_eq!(repo.descriptor().id, "repo-0");
    assert_eq!(repo.descriptor().kind, ConnectorKind::Other("repo".into()));
    assert_eq!(nix.descriptor().id, "nix-0");
    assert_eq!(nix.descriptor().kind, ConnectorKind::Other("nix".into()));
    assert_eq!(incus.descriptor().id, "incus-0");
    assert_eq!(
        incus.descriptor().kind,
        ConnectorKind::Other("incus".into())
    );

    let repo_bytes = repo.call("status", b"{}").expect("repo status");
    let repo_reply: moco_repo::wire::StatusReply =
        moco_repo::wire::decode(&repo_bytes).expect("decode repo reply");
    assert_eq!(repo_reply.repos.len(), 1);
    assert_eq!(repo_reply.repos[0].name, "moco");

    let nix_bytes = nix.call("status", b"{}").expect("nix status");
    let nix_reply: NixStatus = moco_nix::wire::decode(&nix_bytes).expect("decode nix reply");
    assert_eq!(nix_reply.platform, Platform::NixOS);
    assert_eq!(nix_reply.system.expect("system gen").generation, 36);

    let incus_bytes = incus.call("status", b"{}").expect("incus status");
    let incus_reply: moco_incus::wire::StatusReply =
        moco_incus::wire::decode(&incus_bytes).expect("decode incus reply");
    assert_eq!(incus_reply.containers.len(), 1);
    assert_eq!(incus_reply.containers[0].name, "yolo");
    assert_eq!(incus_reply.containers[0].kind, ContainerKind::NixOS);

    // Unknown methods map to NodeError::Rejected verbatim.
    for (name, err) in [
        ("repo", repo.call("push", b"{}").expect_err("repo reject")),
        ("nix", nix.call("rebuild", b"{}").expect_err("nix reject")),
        (
            "incus",
            incus.call("delete", b"{}").expect_err("incus reject"),
        ),
    ] {
        assert!(
            matches!(err, NodeError::Rejected(ref msg) if !msg.is_empty()),
            "{name} unknown method must return NodeError::Rejected, got {err:?}"
        );
    }

    // Generic ByteDispatchConnector mounts arbitrary dispatch closures.
    let custom = ByteDispatchConnector::new(
        "custom-0",
        ConnectorKind::Other("custom".into()),
        |method, _payload| match method {
            "ping" => Ok(b"pong".to_vec()),
            other => Err(format!("unknown method `{other}`")),
        },
    );
    assert_eq!(custom.call("ping", b"{}").expect("ping"), b"pong");
    assert!(matches!(
        custom.call("nope", b"{}").expect_err("nope"),
        NodeError::Rejected(ref msg) if msg.contains("nope")
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn routed_rpc_and_retained_status_replay_over_real_tcp_hub() {
    let (dir, bare, repo_engine, nix_engine, incus_engine) = setup_test_engines();

    // Spin up a real Slice 0 Hub + TCP listener.
    let hub = ServedHub::new();
    let listener = HubListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp hub");
    let addr = listener.local_addr().to_string();
    let hub_task = tokio::spawn(listener.serve(hub));

    // Wire connectors + FleetStatusPublisher sharing the same Arc<dyn Connector> instances.
    let (trigger, mut trigger_rx) = status_trigger_channel();
    let repo: Arc<dyn node::connector::Connector> =
        Arc::new(RepoConnector::new("repo-0", repo_engine).with_post_fetch_trigger(trigger));
    let nix: Arc<dyn node::connector::Connector> = Arc::new(NixConnector::new("nix-0", nix_engine));
    let incus: Arc<dyn node::connector::Connector> =
        Arc::new(IncusConnector::new("incus-0", incus_engine));

    let mut connectors = Connectors::new();
    connectors.register(Box::new(SharedConnector(Arc::clone(&repo))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&incus))));
    let descriptors = connectors.descriptors();
    let connectors = Arc::new(connectors);

    let node_id = "fleet-node-1";
    let publisher = Arc::new(
        FleetStatusPublisher::new(node_id)
            .with_cell("repo", Arc::clone(&repo))
            .with_cell("nix", Arc::clone(&nix))
            .with_cell("incus", Arc::clone(&incus)),
    );

    let endpoint = HubEndpoint(format!("tcp://{addr}"));
    let node_cfg = NodeConfig::new(
        NodeId(node_id.to_string()),
        LinkLabel::stable(),
        Some(endpoint.clone()),
        descriptors,
        "0.1.0-dev".to_string(),
    )
    .expect("node config");

    let link = node::tcp::dial(&endpoint)
        .await
        .expect("dial ok")
        .expect("tcp connected");
    let connection = node::serve_and_register_with(link, &node_cfg, Arc::clone(&connectors))
        .await
        .expect("serve and register");

    // Start the FleetStatusPublisher loop on the connected node's ConsumerApi lane.
    let pub_conn = connection.clone();
    let pub_ref = Arc::clone(&publisher);
    let pub_task = tokio::spawn(async move {
        moco_hub::run_connected_session(
            &pub_conn,
            &node_cfg,
            &pub_ref,
            Duration::from_secs(60),
            &mut trigger_rx,
        )
        .await
    });

    // Consumer #1: verify routed RPC calls over the real TCP hub.
    let consumer = consumer_tcp(&addr).await;
    let target = LinkSelector::node(NodeId(node_id.to_string()));

    let repo_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "repo-0".into(),
                method: "status".into(),
                payload: b"{}".to_vec(),
            },
        )
        .await
        .expect("route repo status");
    let decoded_repo: moco_repo::wire::StatusReply =
        moco_repo::wire::decode(&repo_rpc.payload).expect("decode routed repo status");
    assert_eq!(decoded_repo.repos.len(), 1);
    assert_eq!(decoded_repo.repos[0].behind, 0);

    // Unknown method over routed RPC returns VoxError::User(RouteError::Node(NodeError::Rejected(_))).
    let unknown_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "nix-0".into(),
                method: "switch".into(),
                payload: b"{}".to_vec(),
            },
        )
        .await
        .expect_err("unknown method must be rejected");
    assert!(
        matches!(
            unknown_rpc,
            vox::VoxError::User(ref err) if matches!(err.as_ref(), RouteError::Node(NodeError::Rejected(_)))
        ),
        "expected RouteError::Node(NodeError::Rejected(_)), got {unknown_rpc:?}"
    );

    // Push a new upstream commit, then invoke `fetch` via routed RPC — this should
    // both return `behind == 1` AND trigger an on-demand retained publish for `repo`.
    let peer = dir.path().join("peer");
    run_git(
        dir.path(),
        &[
            "clone",
            bare.to_str().expect("utf8"),
            peer.to_str().expect("utf8"),
        ],
    );
    std::fs::write(peer.join("new.txt"), "upstream\n").expect("write new");
    run_git(&peer, &["add", "new.txt"]);
    run_git(&peer, &["commit", "-m", "upstream change"]);
    run_git(&peer, &["push", "origin", "main"]);

    let fetch_payload = moco_repo::wire::encode(&moco_repo::wire::FetchRequest {
        name: Some("moco".into()),
    })
    .expect("encode fetch req");
    let fetch_rpc = consumer
        .route(
            target,
            RoutedCall {
                connector: "repo-0".into(),
                method: "fetch".into(),
                payload: fetch_payload,
            },
        )
        .await
        .expect("route fetch");
    let decoded_fetch: moco_repo::wire::FetchReply =
        moco_repo::wire::decode(&fetch_rpc.payload).expect("decode fetch reply");
    assert_eq!(decoded_fetch.repos[0].behind, 1);

    // Give the post-fetch on-demand publish a brief moment to land on the hub.
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Disconnect the publisher/node completely before the late subscriber connects!
    let _ = connection.shutdown();
    let _ = tokio::time::timeout(Duration::from_secs(3), pub_task)
        .await
        .expect("publisher task exited cleanly");

    // Late Consumer #2 subscribes to `"fleet."` and must receive all 3 retained snapshots.
    let late_consumer = consumer_tcp(&addr).await;
    let (tx, mut rx) = vox::channel::<HubEvent>();
    let sub_client = late_consumer.clone();
    tokio::spawn(async move {
        let _ = sub_client.subscribe_events("fleet.".to_string(), tx).await;
    });

    let hello = recv_event(&mut rx).await;
    assert_eq!(hello.topic, hub_protocol::SUBSCRIBED_TOPIC);
    assert!(!hello.retained);

    let mut by_topic: BTreeMap<String, HubEvent> = BTreeMap::new();
    for _ in 0..3 {
        let ev = recv_event(&mut rx).await;
        assert!(ev.retained, "replayed snapshot must have retained == true");
        assert!(ev.ts_unix_ms >= 1, "hub must stamp ts_unix_ms >= 1");
        assert_eq!(ev.publisher.as_deref(), Some(node_id));
        by_topic.insert(ev.topic.clone(), ev);
    }

    let repo_ev = by_topic
        .get(&fleet_topic(node_id, "repo"))
        .expect("retained repo snapshot");
    let repo_snap: moco_repo::wire::StatusReply =
        moco_repo::wire::decode(&repo_ev.payload).expect("decode retained repo");
    assert_eq!(repo_snap.repos.len(), 1);
    assert_eq!(
        repo_snap.repos[0].behind, 1,
        "post-fetch trigger must have updated the retained repo snapshot"
    );

    let nix_ev = by_topic
        .get(&fleet_topic(node_id, "nix"))
        .expect("retained nix snapshot");
    let nix_snap: NixStatus = moco_nix::wire::decode(&nix_ev.payload).expect("decode retained nix");
    assert_eq!(nix_snap.platform, Platform::NixOS);
    assert_eq!(nix_snap.system.expect("system gen").generation, 36);

    let incus_ev = by_topic
        .get(&fleet_topic(node_id, "incus"))
        .expect("retained incus snapshot");
    let incus_snap: moco_incus::wire::StatusReply =
        moco_incus::wire::decode(&incus_ev.payload).expect("decode retained incus");
    assert_eq!(incus_snap.containers.len(), 1);
    assert_eq!(incus_snap.containers[0].state, ContainerState::Running);
    assert_eq!(
        incus_snap.containers[0].self_node_id.as_deref(),
        Some("node-yolo")
    );

    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn authenticated_hub_accepts_retained_snapshots_from_the_publisher_session() {
    let (_dir, _bare, repo_engine, nix_engine, incus_engine) = setup_test_engines();
    let token = "fleet-secret";

    // Auth-enforcing hub: every ConsumerApi call (including publish) needs the token.
    let hub = ServedHub::new().with_auth_token(token);
    let listener = HubListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp hub");
    let addr = listener.local_addr().to_string();
    let hub_task = tokio::spawn(listener.serve(hub));

    let (trigger, mut trigger_rx) = status_trigger_channel();
    let repo: Arc<dyn node::connector::Connector> =
        Arc::new(RepoConnector::new("repo-0", repo_engine).with_post_fetch_trigger(trigger));
    let nix: Arc<dyn node::connector::Connector> = Arc::new(NixConnector::new("nix-0", nix_engine));
    let incus: Arc<dyn node::connector::Connector> =
        Arc::new(IncusConnector::new("incus-0", incus_engine));

    let mut connectors = Connectors::new();
    connectors.register(Box::new(SharedConnector(Arc::clone(&repo))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&incus))));
    let descriptors = connectors.descriptors();
    let connectors = Arc::new(connectors);

    let node_id = "auth-node";
    let publisher = Arc::new(
        FleetStatusPublisher::new(node_id)
            .with_cell("repo", Arc::clone(&repo))
            .with_cell("nix", Arc::clone(&nix))
            .with_cell("incus", Arc::clone(&incus)),
    );

    let endpoint = HubEndpoint(format!("tcp://{addr}"));
    let node_cfg = NodeConfig::new(
        NodeId(node_id.to_string()),
        LinkLabel::stable(),
        Some(endpoint.clone()),
        descriptors,
        "0.1.0-dev".to_string(),
    )
    .expect("node config")
    .with_auth_token(token);

    let link = node::tcp::dial(&endpoint)
        .await
        .expect("dial ok")
        .expect("tcp connected");
    let connection = node::serve_and_register_with(link, &node_cfg, Arc::clone(&connectors))
        .await
        .expect("serve and register under token auth");

    // Early authenticated subscriber: waits for the publisher's initial retained
    // snapshots before `late` ever connects, so `late` deterministically replays
    // them instead of racing it for live events.
    let early = consumer_tcp(&addr).await;
    early.authenticate(token.into()).await.expect("auth ok");
    let (early_tx, mut early_rx) = vox::channel::<hub_protocol::HubEvent>();
    let early_sub = early.clone();
    tokio::spawn(async move {
        let _ = early_sub
            .subscribe_events("fleet.".to_string(), early_tx)
            .await;
    });
    let early_hello = recv_event(&mut early_rx).await;
    assert_eq!(early_hello.topic, hub_protocol::SUBSCRIBED_TOPIC);

    let pub_conn = connection.clone();
    let pub_ref = Arc::clone(&publisher);
    let pub_cfg = node_cfg.clone();
    let pub_task = tokio::spawn(async move {
        moco_hub::run_connected_session(
            &pub_conn,
            &pub_cfg,
            &pub_ref,
            Duration::from_secs(60),
            &mut trigger_rx,
        )
        .await
    });

    // Publisher's initial 3 retained snapshots must land before `late` connects.
    let mut published = Vec::new();
    for _ in 0..3 {
        let ev = recv_event(&mut early_rx).await;
        assert_eq!(ev.publisher.as_deref(), Some(node_id));
        published.push(ev.topic);
    }
    published.sort();
    assert_eq!(
        published,
        vec![
            fleet_topic(node_id, "incus"),
            fleet_topic(node_id, "nix"),
            fleet_topic(node_id, "repo"),
        ]
    );

    // Late authenticated subscriber must see all three retained snapshots,
    // which proves the publisher's ConsumerApi lane got past token auth.
    let late = consumer_tcp(&addr).await;
    late.authenticate(token.into()).await.expect("auth ok");
    let (tx, mut rx) = vox::channel::<hub_protocol::HubEvent>();
    let sub = late.clone();
    tokio::spawn(async move {
        let _ = sub.subscribe_events("fleet.".to_string(), tx).await;
    });
    let hello = recv_event(&mut rx).await;
    assert_eq!(hello.topic, hub_protocol::SUBSCRIBED_TOPIC);

    let mut topics = Vec::new();
    for _ in 0..3 {
        let ev = recv_event(&mut rx).await;
        assert!(ev.retained, "replayed snapshot must be retained");
        assert_eq!(ev.publisher.as_deref(), Some(node_id));
        topics.push(ev.topic);
    }
    topics.sort();
    assert_eq!(
        topics,
        vec![
            fleet_topic(node_id, "incus"),
            fleet_topic(node_id, "nix"),
            fleet_topic(node_id, "repo"),
        ]
    );

    let _ = connection.shutdown();
    let _ = tokio::time::timeout(Duration::from_secs(3), pub_task)
        .await
        .expect("publisher exits on shutdown");
    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_via_repo_rpc_streams_via_jobs_connector_and_republishes_retained_snapshot() {
    let (dir, bare, repo_engine, nix_engine, incus_engine) = setup_test_engines();
    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let repo_engine = Arc::new((*repo_engine).clone().with_jobs(Arc::clone(&jobs)));
    let nix_engine = Arc::new((*nix_engine).clone().with_jobs(Arc::clone(&jobs)));
    let incus_engine = Arc::new((*incus_engine).clone().with_jobs(Arc::clone(&jobs)));

    // Push a new upstream commit on bare remote.
    let peer = dir.path().join("peer-sync");
    run_git(
        dir.path(),
        &[
            "clone",
            bare.to_str().expect("utf8"),
            peer.to_str().expect("utf8"),
        ],
    );
    std::fs::write(peer.join("synced.txt"), "slice3\n").expect("write synced");
    run_git(&peer, &["add", "synced.txt"]);
    run_git(&peer, &["commit", "-m", "slice 3 upstream commit"]);
    let expected_sha = run_git(&peer, &["rev-parse", "HEAD"]);
    run_git(&peer, &["push", "origin", "main"]);

    // Spin up real in-process ServedHub.
    let hub = ServedHub::new();
    let listener = HubListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp hub");
    let addr = listener.local_addr().to_string();
    let hub_task = tokio::spawn(listener.serve(hub));

    let (trigger, mut trigger_rx) = status_trigger_channel();
    let repo: Arc<dyn node::connector::Connector> =
        Arc::new(RepoConnector::new("repo-0", repo_engine).with_status_trigger(trigger.clone()));
    let nix: Arc<dyn node::connector::Connector> =
        Arc::new(NixConnector::new("nix-0", nix_engine).with_status_trigger(trigger.clone()));
    let incus: Arc<dyn node::connector::Connector> =
        Arc::new(IncusConnector::new("incus-0", incus_engine).with_status_trigger(trigger));

    let mut connectors = Connectors::new();
    connectors.register(Box::new(SharedConnector(Arc::clone(&repo))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
    connectors.register(Box::new(SharedConnector(Arc::clone(&incus))));
    connectors.register(Box::new(JobConnector::new("jobs-0", Arc::clone(&jobs))));
    let descriptors = connectors.descriptors();
    let connectors = Arc::new(connectors);

    let node_id = "fleet-slice3-node";
    let publisher = Arc::new(
        FleetStatusPublisher::new(node_id)
            .with_cell("repo", Arc::clone(&repo))
            .with_cell("nix", Arc::clone(&nix))
            .with_cell("incus", Arc::clone(&incus)),
    );

    let endpoint = HubEndpoint(format!("tcp://{addr}"));
    let node_cfg = NodeConfig::new(
        NodeId(node_id.to_string()),
        LinkLabel::stable(),
        Some(endpoint.clone()),
        descriptors,
        "0.1.0-dev".to_string(),
    )
    .expect("node config");

    let link = node::tcp::dial(&endpoint)
        .await
        .expect("dial ok")
        .expect("tcp connected");
    let connection = node::serve_and_register_with(link, &node_cfg, Arc::clone(&connectors))
        .await
        .expect("serve and register");

    let pub_conn = connection.clone();
    let pub_ref = Arc::clone(&publisher);
    let pub_cfg = node_cfg.clone();
    let pub_task = tokio::spawn(async move {
        moco_hub::run_connected_session(
            &pub_conn,
            &pub_cfg,
            &pub_ref,
            Duration::from_secs(60),
            &mut trigger_rx,
        )
        .await
    });

    // Live subscriber watching `"fleet."` for retained updates.
    let sub_client = consumer_tcp(&addr).await;
    let (ev_tx, mut ev_rx) = vox::channel::<HubEvent>();
    let sub_clone = sub_client.clone();
    tokio::spawn(async move {
        let _ = sub_clone
            .subscribe_events("fleet.".to_string(), ev_tx)
            .await;
    });
    let hello = recv_event(&mut ev_rx).await;
    assert_eq!(hello.topic, hub_protocol::SUBSCRIBED_TOPIC);

    let consumer = consumer_tcp(&addr).await;
    let target = LinkSelector::node(NodeId(node_id.to_string()));

    // Fetch first so origin/main points at expected_sha.
    let fetch_req = moco_repo::wire::encode(&moco_repo::wire::FetchRequest {
        name: Some("moco".into()),
    })
    .expect("encode fetch");
    consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "repo-0".into(),
                method: "fetch".into(),
                payload: fetch_req,
            },
        )
        .await
        .expect("fetch rpc");

    // Trigger `sync` via `repo-0`.
    let sync_req = moco_repo::wire::encode(&moco_repo::wire::SyncRequest {
        name: "moco".into(),
        target_sha: None,
    })
    .expect("encode sync");
    let sync_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "repo-0".into(),
                method: "sync".into(),
                payload: sync_req,
            },
        )
        .await
        .expect("sync rpc");
    let sync_reply: moco_repo::wire::SyncReply =
        moco_repo::wire::decode(&sync_rpc.payload).expect("decode sync reply");

    // Wait for the job via `jobs-0` `"wait"` RPC and tail its output via `"tail"`.
    let wait_req = moco_job::wire::encode(&moco_job::wire::WaitRequest {
        id: sync_reply.job_id.clone(),
    })
    .expect("encode wait");
    let wait_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "jobs-0".into(),
                method: "wait".into(),
                payload: wait_req,
            },
        )
        .await
        .expect("wait rpc");
    let wait_reply: moco_job::wire::WaitReply =
        moco_job::wire::decode(&wait_rpc.payload).expect("decode wait reply");
    assert_eq!(wait_reply.status, JobStatus::Done { code: 0 });

    let tail_req = moco_job::wire::encode(&moco_job::wire::TailRequest {
        id: sync_reply.job_id.clone(),
        offset: 0,
    })
    .expect("encode tail");
    let tail_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "jobs-0".into(),
                method: "tail".into(),
                payload: tail_req,
            },
        )
        .await
        .expect("tail rpc");
    let tail_reply: moco_job::wire::TailReply =
        moco_job::wire::decode(&tail_rpc.payload).expect("decode tail reply");
    let log_text = String::from_utf8_lossy(&tail_reply.bytes);
    assert!(
        log_text.contains("Fast-forward") || log_text.contains("Updating"),
        "expected git fast-forward output from jobs-0 tail, got: {log_text:?}"
    );

    // Toggle `set_auto_sync` and `set_auto_update` via RPC and expect immediate retained republishes.
    let toggle_repo = moco_repo::wire::encode(&moco_repo::wire::SetAutoSyncRequest {
        name: "moco".into(),
        enabled: false,
    })
    .expect("encode toggle repo");
    consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "repo-0".into(),
                method: "set_auto_sync".into(),
                payload: toggle_repo,
            },
        )
        .await
        .expect("set_auto_sync rpc");

    let toggle_nix =
        moco_nix::wire::encode(&moco_nix::wire::SetAutoUpdateRequest { enabled: false })
            .expect("encode toggle nix");
    consumer
        .route(
            target,
            RoutedCall {
                connector: "nix-0".into(),
                method: "set_auto_update".into(),
                payload: toggle_nix,
            },
        )
        .await
        .expect("set_auto_update rpc");

    // Live subscriber must see a `fleet.<node>.repo` event with `head_sha == expected_sha`
    // and `behind == 0`, AND a `fleet.<node>.nix` event with `auto_update == false`.
    let repo_topic = fleet_topic(node_id, "repo");
    let nix_topic = fleet_topic(node_id, "nix");
    let mut saw_synced_repo = false;
    let mut saw_toggled_nix = false;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(saw_synced_repo && saw_toggled_nix) && tokio::time::Instant::now() < deadline {
        let ev = recv_event(&mut ev_rx).await;
        if ev.topic == repo_topic {
            let snap: moco_repo::wire::StatusReply =
                moco_repo::wire::decode(&ev.payload).expect("decode repo snap");
            if snap.repos[0].head_sha == expected_sha && snap.repos[0].behind == 0 {
                saw_synced_repo = true;
            }
        } else if ev.topic == nix_topic {
            let snap: NixStatus = moco_nix::wire::decode(&ev.payload).expect("decode nix snap");
            if !snap.auto_update {
                saw_toggled_nix = true;
            }
        }
    }
    assert!(
        saw_synced_repo,
        "live subscriber must observe post-sync retained repo snapshot with head_sha={expected_sha}"
    );
    assert!(
        saw_toggled_nix,
        "live subscriber must observe post-toggle retained nix snapshot with auto_update=false"
    );

    // Late subscriber after disconnect also sees the synced retained repo snapshot.
    let _ = connection.shutdown();
    let _ = tokio::time::timeout(Duration::from_secs(3), pub_task)
        .await
        .expect("publisher exited");

    let late = consumer_tcp(&addr).await;
    let (late_tx, mut late_rx) = vox::channel::<HubEvent>();
    let late_clone = late.clone();
    tokio::spawn(async move {
        let _ = late_clone
            .subscribe_events("fleet.".to_string(), late_tx)
            .await;
    });
    let _ = recv_event(&mut late_rx).await;
    let mut late_repo_sha = None;
    for _ in 0..3 {
        let ev = recv_event(&mut late_rx).await;
        if ev.topic == repo_topic {
            let snap: moco_repo::wire::StatusReply =
                moco_repo::wire::decode(&ev.payload).expect("decode late repo");
            late_repo_sha = Some(snap.repos[0].head_sha.clone());
        }
    }
    assert_eq!(late_repo_sha.as_deref(), Some(expected_sha.as_str()));

    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn post_job_watcher_exits_promptly_when_publisher_trigger_closes() {
    let dir = TempDir::new().expect("tempdir");
    let slow = dir.path().join("slow.sh");
    std::fs::write(&slow, "#!/bin/sh\nsleep 30\n").expect("write slow script");
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).expect("chmod slow");

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let nix_engine = Arc::new(
        NixEngine::new(NixConfig {
            platform: Platform::NixOS,
            commands: Some(moco_nix::NixCommands {
                system_build: vec![slow.to_string_lossy().into_owned()],
                system_switch: vec![slow.to_string_lossy().into_owned()],
                ..Default::default()
            }),
            ..Default::default()
        })
        .with_jobs(Arc::clone(&jobs)),
    );

    let (trigger, trigger_rx) = status_trigger_channel();
    assert!(!trigger.is_closed());
    let connector = NixConnector::new("nix-0", nix_engine).with_status_trigger(trigger.clone());

    let req = moco_nix::wire::encode(&moco_nix::UpdateRequest {
        target_sha: None,
        scope: moco_nix::UpdateScope::System,
        dry_build_only: true,
        rollback_timeout_secs: None,
    })
    .expect("encode update");
    let raw = connector.call("update", &req).expect("start slow update");
    let reply: moco_nix::UpdateReply = moco_nix::wire::decode(&raw).expect("decode reply");

    // Drop the publisher receiver: the watcher must notice `trigger.closed()` and exit
    // without waiting 30s for the job to finish, releasing its Arc<JobRegistry> clone.
    drop(trigger_rx);
    assert!(trigger.is_closed());
    drop(connector);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while Arc::strong_count(&jobs) > 1 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        Arc::strong_count(&jobs),
        1,
        "watcher must exit promptly on trigger close and release its Arc<JobRegistry>"
    );

    let _ = jobs.kill(
        &moco_job::JobId::new(reply.job_id),
        &moco_job::Caller::Console,
    );
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn write_exec_script(path: &Path, body: &str) -> String {
    std::fs::write(path, body).expect("write script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod script");
    path.to_string_lossy().into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn tier2_external_confirm_flow_over_real_tcp_hub() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let sys_profiles = dir.path().join("profiles");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir profiles");

    let prev_store =
        "/nix/store/55555555555555555555555555555555-nixos-system-hub-27.05.20261201.eeeeeee";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");
    symlink(prev_store, sys_profiles.join("system-40-link")).expect("symlink 40");

    let build_sh = write_exec_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let arm_sh = write_exec_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho \"arm $1\" >> '{}'\n", log.display()),
    );
    let test_sh = write_exec_script(
        &dir.path().join("test.sh"),
        &format!("#!/bin/sh\necho test >> '{}'\n", log.display()),
    );
    let cancel_sh = write_exec_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho \"cancel $1\" >> '{}'\n", log.display()),
    );
    let boot_sh = write_exec_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let hub = ServedHub::new();
    let listener = HubListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp hub");
    let addr = listener.local_addr().to_string();
    let hub_task = tokio::spawn(listener.serve(hub));

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let nix_engine = Arc::new(
        NixEngine::new(NixConfig {
            platform: Platform::NixOS,
            current_system: Some(current_system),
            system_profiles_dir: Some(sys_profiles),
            require_external_confirm: true,
            default_rollback_timeout_secs: Some(60),
            commands: Some(moco_nix::NixCommands {
                system_build: vec![build_sh],
                test_cmd: vec![test_sh],
                boot_cmd: vec![boot_sh],
                arm_rollback_cmd: vec![arm_sh, "{timer_unit}".into()],
                cancel_rollback_cmd: vec![cancel_sh, "{timer_unit}".into()],
                ..Default::default()
            }),
            ..Default::default()
        })
        .with_jobs(Arc::clone(&jobs)),
    );

    let (trigger, mut trigger_rx) = status_trigger_channel();
    let nix: Arc<dyn node::connector::Connector> =
        Arc::new(NixConnector::new("nix-0", nix_engine).with_status_trigger(trigger));

    let mut connectors = Connectors::new();
    connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
    let descriptors = connectors.descriptors();
    let connectors = Arc::new(connectors);

    let node_id = "hub-critical-1";
    let publisher = Arc::new(FleetStatusPublisher::new(node_id).with_cell("nix", Arc::clone(&nix)));

    let endpoint = HubEndpoint(format!("tcp://{addr}"));
    let node_cfg = NodeConfig::new(
        NodeId(node_id.to_string()),
        LinkLabel::stable(),
        Some(endpoint.clone()),
        descriptors,
        "0.1.0-dev".to_string(),
    )
    .expect("node config");

    let link = node::tcp::dial(&endpoint)
        .await
        .expect("dial ok")
        .expect("tcp connected");
    let connection = node::serve_and_register_with(link, &node_cfg, Arc::clone(&connectors))
        .await
        .expect("serve and register");

    let pub_conn = connection.clone();
    let pub_ref = Arc::clone(&publisher);
    let pub_task = tokio::spawn(async move {
        moco_hub::run_connected_session(
            &pub_conn,
            &node_cfg,
            &pub_ref,
            Duration::from_secs(60),
            &mut trigger_rx,
        )
        .await
    });

    let consumer = consumer_tcp(&addr).await;
    let (ev_tx, mut ev_rx) = vox::channel::<HubEvent>();
    let sub_client = consumer.clone();
    tokio::spawn(async move {
        let _ = sub_client
            .subscribe_events("fleet.".to_string(), ev_tx)
            .await;
    });

    let nix_topic = fleet_topic(node_id, "nix");
    // Wait for initial retained publish.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for initial retained nix status"
        );
        let ev = recv_event(&mut ev_rx).await;
        if ev.topic == nix_topic {
            break;
        }
    }

    let target = LinkSelector::node(NodeId(node_id.to_string()));
    let update_payload = moco_nix::wire::encode(&moco_nix::UpdateRequest {
        target_sha: None,
        scope: moco_nix::UpdateScope::System,
        dry_build_only: false,
        rollback_timeout_secs: None,
    })
    .expect("encode update");
    let update_rpc = consumer
        .route(
            target.clone(),
            RoutedCall {
                connector: "nix-0".into(),
                method: "update".into(),
                payload: update_payload,
            },
        )
        .await
        .expect("route nix update");
    let update_reply: moco_nix::UpdateReply =
        moco_nix::wire::decode(&update_rpc.payload).expect("decode update reply");
    let token = update_reply
        .confirm_token
        .expect("external confirm host must return confirm_token in UpdateReply");

    // Observe retained `fleet.<node>.nix` showing pending_rollback WITHOUT leaking token.
    let mut saw_pending = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !saw_pending && tokio::time::Instant::now() < deadline {
        let ev = recv_event(&mut ev_rx).await;
        if ev.topic == nix_topic {
            let raw = String::from_utf8_lossy(&ev.payload);
            assert!(
                !raw.contains(&token),
                "retained fleet.<node>.nix MUST NEVER leak confirm_token: {raw}"
            );
            let snap: NixStatus = moco_nix::wire::decode(&ev.payload).expect("decode nix snap");
            if let Some(ref pending) = snap.pending_rollback {
                assert!(pending.require_external_confirm);
                assert_eq!(pending.previous_system, prev_store);
                saw_pending = true;
            }
        }
    }
    assert!(
        saw_pending,
        "retained snapshot must advertise pending_rollback"
    );

    // Give moco-hub a window to prove it does NOT auto-confirm critical hosts.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mid_log = std::fs::read_to_string(&log).expect("read log before external confirm");
    assert!(
        !mid_log.contains("boot"),
        "critical host must NOT auto-confirm before external confirm: {mid_log}"
    );

    // External caller invokes `nix-0` "confirm" with the token.
    let confirm_payload =
        moco_nix::wire::encode(&moco_nix::ConfirmRequest { token }).expect("encode confirm");
    let confirm_rpc = consumer
        .route(
            target,
            RoutedCall {
                connector: "nix-0".into(),
                method: "confirm".into(),
                payload: confirm_payload,
            },
        )
        .await
        .expect("route nix confirm");
    let confirm_reply: moco_nix::ConfirmReply =
        moco_nix::wire::decode(&confirm_rpc.payload).expect("decode confirm reply");
    assert!(confirm_reply.pending_rollback.is_none());

    // Live subscriber receives updated retained snapshot with pending_rollback: None.
    let mut saw_cleared = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !saw_cleared && tokio::time::Instant::now() < deadline {
        let ev = recv_event(&mut ev_rx).await;
        if ev.topic == nix_topic {
            let snap: NixStatus = moco_nix::wire::decode(&ev.payload).expect("decode nix snap");
            if snap.pending_rollback.is_none() && snap.active_job_id.is_none() {
                saw_cleared = true;
            }
        }
    }
    assert!(
        saw_cleared,
        "retained snapshot must clear pending_rollback after external confirm"
    );

    let final_log = std::fs::read_to_string(&log).expect("read final log");
    assert!(final_log.contains("cancel "), "got: {final_log}");
    assert!(final_log.contains("boot"), "got: {final_log}");

    let _ = connection.shutdown();
    let _ = tokio::time::timeout(Duration::from_secs(3), pub_task).await;
    hub_task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn tier2_auto_confirm_flow_over_real_tcp_hub_for_normal_node() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let sys_profiles = dir.path().join("profiles");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir profiles");

    let prev_store =
        "/nix/store/66666666666666666666666666666666-nixos-system-norm-27.05.20261201.fffffff";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");
    symlink(prev_store, sys_profiles.join("system-41-link")).expect("symlink 41");

    let build_sh = write_exec_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let arm_sh = write_exec_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho \"arm $1\" >> '{}'\n", log.display()),
    );
    let test_sh = write_exec_script(
        &dir.path().join("test.sh"),
        &format!("#!/bin/sh\necho test >> '{}'\n", log.display()),
    );
    let cancel_sh = write_exec_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho \"cancel $1\" >> '{}'\n", log.display()),
    );
    let boot_sh = write_exec_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let hub = ServedHub::new();
    let listener = HubListener::bind("127.0.0.1:0")
        .await
        .expect("bind tcp hub");
    let addr = listener.local_addr().to_string();
    let hub_task = tokio::spawn(listener.serve(hub));

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let nix_engine = Arc::new(
        NixEngine::new(NixConfig {
            platform: Platform::NixOS,
            current_system: Some(current_system),
            system_profiles_dir: Some(sys_profiles),
            require_external_confirm: false,
            default_rollback_timeout_secs: Some(60),
            commands: Some(moco_nix::NixCommands {
                system_build: vec![build_sh],
                test_cmd: vec![test_sh],
                boot_cmd: vec![boot_sh],
                arm_rollback_cmd: vec![arm_sh, "{timer_unit}".into()],
                cancel_rollback_cmd: vec![cancel_sh, "{timer_unit}".into()],
                ..Default::default()
            }),
            ..Default::default()
        })
        .with_jobs(Arc::clone(&jobs)),
    );

    let (trigger, mut trigger_rx) = status_trigger_channel();
    let nix: Arc<dyn node::connector::Connector> =
        Arc::new(NixConnector::new("nix-0", Arc::clone(&nix_engine)).with_status_trigger(trigger));

    let mut connectors = Connectors::new();
    connectors.register(Box::new(SharedConnector(Arc::clone(&nix))));
    let descriptors = connectors.descriptors();
    let connectors = Arc::new(connectors);

    let node_id = "normal-node-1";
    let publisher = Arc::new(FleetStatusPublisher::new(node_id).with_cell("nix", Arc::clone(&nix)));

    let endpoint = HubEndpoint(format!("tcp://{addr}"));
    let node_cfg = NodeConfig::new(
        NodeId(node_id.to_string()),
        LinkLabel::stable(),
        Some(endpoint.clone()),
        descriptors,
        "0.1.0-dev".to_string(),
    )
    .expect("node config");

    let link = node::tcp::dial(&endpoint)
        .await
        .expect("dial ok")
        .expect("tcp connected");
    let connection = node::serve_and_register_with(link, &node_cfg, Arc::clone(&connectors))
        .await
        .expect("serve and register");

    let pub_conn = connection.clone();
    let pub_ref = Arc::clone(&publisher);
    let pub_task = tokio::spawn(async move {
        moco_hub::run_connected_session(
            &pub_conn,
            &node_cfg,
            &pub_ref,
            Duration::from_secs(60),
            &mut trigger_rx,
        )
        .await
    });

    let consumer = consumer_tcp(&addr).await;
    let (ev_tx, mut ev_rx) = vox::channel::<HubEvent>();
    let sub_client = consumer.clone();
    tokio::spawn(async move {
        let _ = sub_client
            .subscribe_events("fleet.".to_string(), ev_tx)
            .await;
    });

    let nix_topic = fleet_topic(node_id, "nix");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for initial retained nix status"
        );
        let ev = recv_event(&mut ev_rx).await;
        if ev.topic == nix_topic {
            break;
        }
    }

    let target = LinkSelector::node(NodeId(node_id.to_string()));
    let update_payload = moco_nix::wire::encode(&moco_nix::UpdateRequest {
        target_sha: None,
        scope: moco_nix::UpdateScope::System,
        dry_build_only: false,
        rollback_timeout_secs: None,
    })
    .expect("encode update");
    consumer
        .route(
            target,
            RoutedCall {
                connector: "nix-0".into(),
                method: "update".into(),
                payload: update_payload,
            },
        )
        .await
        .expect("route nix update");

    // Normal node proves hub connectivity via retained publish and auto-confirms
    // (cancelling rollback timer, running boot, and clearing pending_rollback).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(content) = std::fs::read_to_string(&log)
            && content.contains("boot")
            && nix_engine.status().pending_rollback.is_none()
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "normal node must auto-confirm after proving hub connectivity; log={:?}",
            std::fs::read_to_string(&log)
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    let final_log = std::fs::read_to_string(&log).expect("read final log");
    let lines: Vec<&str> = final_log.lines().collect();
    assert_eq!(lines.len(), 5, "expected 5 Tier 2 steps, got: {lines:?}");
    assert_eq!(lines[0], "build");
    assert!(lines[1].starts_with("arm "));
    assert_eq!(lines[2], "test");
    assert!(lines[3].starts_with("cancel "));
    assert_eq!(lines[4], "boot");

    let _ = connection.shutdown();
    let _ = tokio::time::timeout(Duration::from_secs(3), pub_task).await;
    hub_task.abort();
}
