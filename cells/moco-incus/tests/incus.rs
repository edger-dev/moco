//! TDD tests for `moco-incus` (pure JSON parsing + CLI engine + wire surface).
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use moco_core::{Cell, Func};
use moco_incus::wire::{
    self, JobReply, RestoreRequest, SnapshotRequest, StatusReply, StatusRequest, UpdateRequest,
    WireError,
};
use moco_incus::{
    ContainerKind, ContainerState, IncusCell, IncusConfig, IncusEngine, IncusError, RestoreFunc,
    SnapshotFunc, StatusIncus, UpdateFunc, parse_incus_list_json,
};
use moco_job::{JobId, JobRegistry, JobStatus};
use tempfile::TempDir;

const SAMPLE_INCUS_JSON: &str = r#"[
  {
    "name": "yolo",
    "status": "Running",
    "type": "container",
    "config": {
      "image.os": "NixOS",
      "image.description": "NixOS 27.05 LXC",
      "user.moco.nixos_gen.generation": "36",
      "user.moco.nixos_gen.label": "nixos-system-yolo-lxc-27.05.20261209.a349d4b",
      "user.moco.nixos_gen.store_path": "/nix/store/wygfia4srpscy67q3ih1dn5n1b4gbqwl-nixos-system-yolo-lxc-27.05.20261209.a349d4b",
      "user.moco.nixos_gen.activated_at": "1797688020",
      "user.moco.nixos_gen.rev": "a349d4b"
    },
    "state": {
      "status": "Running",
      "network": {
        "eth0": {
          "type": "broadcast",
          "addresses": [
            { "family": "inet", "address": "10.0.10.20", "netmask": "24", "scope": "global" },
            { "family": "inet6", "address": "fd42::20", "netmask": "64", "scope": "global" },
            { "family": "inet6", "address": "fe80::1", "netmask": "64", "scope": "link" }
          ]
        },
        "lo": {
          "type": "loopback",
          "addresses": [
            { "family": "inet", "address": "127.0.0.1", "netmask": "8", "scope": "local" }
          ]
        }
      }
    },
    "snapshots": [
      { "name": "pre-upgrade", "created_at": "2026-12-19T13:40:00Z" },
      { "name": "baseline", "created_at": "2026-12-01T00:00:00Z" }
    ]
  },
  {
    "name": "caddy-edge",
    "status": "Stopped",
    "type": "container",
    "config": {
      "oci.entrypoint": "/usr/bin/caddy",
      "oci.cwd": "/srv"
    },
    "state": null,
    "snapshots": []
  },
  {
    "name": "legacy-box",
    "status": "Frozen",
    "type": "container",
    "config": {
      "image.os": "Ubuntu"
    },
    "state": {
      "status": "Frozen",
      "network": {}
    }
  }
]"#;

#[test]
fn cell_and_func_specs_match_contract() {
    assert_eq!(IncusCell::SPEC.name, "incus");
    assert_eq!(StatusIncus::SPEC.name, "status");
    assert_eq!(SnapshotFunc::SPEC.name, "snapshot");
    assert_eq!(RestoreFunc::SPEC.name, "restore");
    assert_eq!(UpdateFunc::SPEC.name, "update");
    assert_eq!(wire::METHODS, &["status", "snapshot", "restore", "update"]);
}

#[test]
fn parse_incus_list_json_extracts_states_ips_kinds_correlation_and_snapshots() {
    let mut node_ids = BTreeMap::new();
    node_ids.insert("yolo".to_string(), "node-yolo-01".to_string());

    let containers =
        parse_incus_list_json(SAMPLE_INCUS_JSON, &node_ids).expect("parse sample fixture");
    assert_eq!(containers.len(), 3);

    let yolo = &containers[0];
    assert_eq!(yolo.name, "yolo");
    assert_eq!(yolo.state, ContainerState::Running);
    assert_eq!(yolo.kind, ContainerKind::NixOS);
    assert_eq!(yolo.ips, vec!["10.0.10.20", "fd42::20"]);
    assert_eq!(yolo.self_node_id.as_deref(), Some("node-yolo-01"));
    assert_eq!(yolo.snapshots.len(), 2);
    assert_eq!(yolo.snapshots[0].name, "pre-upgrade");
    assert_eq!(
        yolo.snapshots[0].created_at.as_deref(),
        Some("2026-12-19T13:40:00Z")
    );
    let gen_info = yolo.nixos_gen.as_ref().expect("nixos_gen parsed");
    assert_eq!(gen_info.generation, 36);
    assert_eq!(gen_info.rev.as_deref(), Some("a349d4b"));
    assert_eq!(gen_info.activated_at, Some(1797688020));

    let oci = &containers[1];
    assert_eq!(oci.name, "caddy-edge");
    assert_eq!(oci.state, ContainerState::Stopped);
    assert_eq!(oci.kind, ContainerKind::OCI);
    assert!(oci.ips.is_empty());
    assert!(oci.self_node_id.is_none());
    assert!(oci.nixos_gen.is_none());
    assert!(oci.snapshots.is_empty());

    let other = &containers[2];
    assert_eq!(other.name, "legacy-box");
    assert_eq!(other.state, ContainerState::Frozen);
    assert_eq!(other.kind, ContainerKind::Other);
    assert!(other.ips.is_empty());
    assert!(other.snapshots.is_empty());
}

#[test]
fn parse_incus_list_json_rejects_malformed_or_non_array_input() {
    let empty = BTreeMap::new();
    let bad = parse_incus_list_json("{not json", &empty).expect_err("invalid json must fail");
    assert!(matches!(bad, IncusError::Parse { .. }));

    let obj = parse_incus_list_json("{}", &empty).expect_err("non-array json must fail");
    assert!(matches!(obj, IncusError::Parse { .. }));
}

#[test]
fn engine_returns_binary_not_found_when_incus_is_absent() {
    let engine = IncusEngine::new(IncusConfig {
        self_node_ids: BTreeMap::new(),
        incus_bin: Some(PathBuf::from("/definitely/missing/incus-binary")),
        ..Default::default()
    });

    let err = engine.status().expect_err("missing binary must error");
    assert!(matches!(err, IncusError::BinaryNotFound { .. }));

    let wire_err = wire::dispatch(&engine, "status", b"{}")
        .expect_err("wire dispatch must propagate missing binary error");
    assert!(matches!(
        wire_err,
        WireError::Incus(IncusError::BinaryNotFound { .. })
    ));
}

#[test]
fn engine_returns_command_failed_on_nonzero_exit() {
    let dir = TempDir::new().expect("tempdir");
    let script = dir.path().join("failing-incus");
    std::fs::write(&script, "#!/bin/sh\necho 'permission denied' >&2\nexit 1\n")
        .expect("write script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("chmod script");

    let engine = IncusEngine::new(IncusConfig {
        self_node_ids: BTreeMap::new(),
        incus_bin: Some(script),
        ..Default::default()
    });

    let err = engine.status().expect_err("failing incus must error");
    assert!(matches!(
        err,
        IncusError::CommandFailed {
            status: Some(1),
            ..
        }
    ));
}

#[test]
fn engine_and_wire_dispatch_round_trip_with_fake_incus_binary() {
    let dir = TempDir::new().expect("tempdir");
    let fixture = dir.path().join("containers.json");
    std::fs::write(&fixture, SAMPLE_INCUS_JSON).expect("write fixture");

    let script = dir.path().join("fake-incus");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"list\" ] && [ \"$2\" = \"--format\" ] && [ \"$3\" = \"json\" ]; then\n  cat '{}'\nelse\n  echo 'unexpected args' >&2\n  exit 2\nfi\n",
            fixture.display()
        ),
    )
    .expect("write script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("chmod script");

    let mut node_ids = BTreeMap::new();
    node_ids.insert("yolo".to_string(), "node-yolo-01".to_string());

    let engine = IncusEngine::new(IncusConfig {
        self_node_ids: node_ids,
        incus_bin: Some(script),
        ..Default::default()
    });

    let req = wire::encode(&StatusRequest {}).expect("encode status request");
    let raw = wire::dispatch(&engine, "status", &req).expect("dispatch status");
    let reply: StatusReply = wire::decode(&raw).expect("decode status reply");
    assert_eq!(reply.containers.len(), 3);
    assert_eq!(reply.containers[0].name, "yolo");
    assert_eq!(
        reply.containers[0].self_node_id.as_deref(),
        Some("node-yolo-01")
    );
    assert_eq!(reply.containers[1].kind, ContainerKind::OCI);
    assert_eq!(reply.containers[2].state, ContainerState::Frozen);

    let unknown_err =
        wire::dispatch(&engine, "delete", b"{}").expect_err("unknown method must be refused");
    assert!(matches!(unknown_err, WireError::UnknownMethod(ref m) if m == "delete"));

    let bad_req = wire::dispatch(&engine, "status", b"broken{{{")
        .expect_err("malformed request must be refused");
    assert!(matches!(bad_req, WireError::Request { .. }));
}

#[test]
fn infer_kind_prefers_nixos_and_explicit_kind_over_oci_keys() {
    let fixture = r#"[
      {
        "name": "nixos-with-oci-key",
        "status": "Running",
        "config": {
          "image.os": "NixOS",
          "oci.cwd": "/app"
        },
        "state": { "status": "Running", "network": {} },
        "snapshots": []
      },
      {
        "name": "explicit-nixos",
        "status": "Running",
        "config": {
          "user.moco.kind": "nixos",
          "oci.entrypoint": "/bin/sh"
        },
        "state": { "status": "Running", "network": {} },
        "snapshots": []
      }
    ]"#;

    let containers =
        parse_incus_list_json(fixture, &BTreeMap::new()).expect("parse nixos+oci fixture");
    assert_eq!(containers.len(), 2);
    assert_eq!(containers[0].kind, ContainerKind::NixOS);
    assert_eq!(containers[1].kind, ContainerKind::NixOS);
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn write_executable(path: &Path, body: &str) -> PathBuf {
    std::fs::write(path, body).expect("write executable");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("chmod executable");
    path.to_path_buf()
}

#[test]
fn snapshot_and_restore_execute_via_moco_job_and_wire_dispatch() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("incus.log");
    let fake_incus = write_executable(
        &dir.path().join("fake-incus"),
        &format!("#!/bin/sh\necho \"$*\" >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = IncusEngine::new(IncusConfig {
        incus_bin: Some(fake_incus),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    // Snapshot via wire dispatch.
    let snap_req = wire::encode(&SnapshotRequest {
        name: "yolo".into(),
        label: "before-change_1.0".into(),
    })
    .expect("encode snapshot req");
    let snap_raw = wire::dispatch(&engine, "snapshot", &snap_req).expect("dispatch snapshot");
    let snap_reply: JobReply = wire::decode(&snap_raw).expect("decode snapshot reply");
    let snap_out = jobs
        .wait(&JobId::new(&snap_reply.job_id))
        .expect("wait snapshot");
    assert_eq!(snap_out.status, JobStatus::Done { code: 0 });

    // Restore via wire dispatch.
    let restore_req = wire::encode(&RestoreRequest {
        name: "yolo".into(),
        snapshot: "before-change_1.0".into(),
    })
    .expect("encode restore req");
    let restore_raw = wire::dispatch(&engine, "restore", &restore_req).expect("dispatch restore");
    let restore_reply: JobReply = wire::decode(&restore_raw).expect("decode restore reply");
    let restore_out = jobs
        .wait(&JobId::new(&restore_reply.job_id))
        .expect("wait restore");
    assert_eq!(restore_out.status, JobStatus::Done { code: 0 });

    let lines: Vec<String> = std::fs::read_to_string(&log)
        .expect("read incus log")
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        lines,
        vec![
            "snapshot create yolo before-change_1.0",
            "snapshot restore yolo before-change_1.0",
        ]
    );
}

#[test]
fn update_happy_path_snapshots_rebuilds_and_health_checks_without_restore() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let fake_incus = write_executable(
        &dir.path().join("fake-incus"),
        &format!("#!/bin/sh\necho \"incus $*\" >> '{}'\n", log.display()),
    );
    let rebuild = write_executable(
        &dir.path().join("rebuild.sh"),
        &format!(
            "#!/bin/sh\necho \"rebuild $1 $MOCO_INCUS_TARGET_SHA\" >> '{}'\n",
            log.display()
        ),
    );
    let health = write_executable(
        &dir.path().join("health.sh"),
        &format!("#!/bin/sh\necho \"health $1\" >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = IncusEngine::new(IncusConfig {
        incus_bin: Some(fake_incus),
        rebuild_cmd: Some(vec![
            rebuild.to_string_lossy().into_owned(),
            "{name}".into(),
        ]),
        health_check_cmd: Some(vec![health.to_string_lossy().into_owned(), "{name}".into()]),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let req = wire::encode(&UpdateRequest {
        name: "yolo".into(),
        target_sha: Some("deadbeef".into()),
    })
    .expect("encode update req");
    let raw = wire::dispatch(&engine, "update", &req).expect("dispatch update");
    let reply: JobReply = wire::decode(&raw).expect("decode update reply");

    let outcome = jobs.wait(&JobId::new(&reply.job_id)).expect("wait update");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });

    let lines: Vec<String> = std::fs::read_to_string(&log)
        .expect("read events log")
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(
        lines.len(),
        3,
        "expected snapshot -> rebuild -> health: {lines:?}"
    );
    assert!(
        lines[0].starts_with("incus snapshot create yolo pre-update-"),
        "expected pre-update snapshot create, got: {}",
        lines[0]
    );
    assert_eq!(lines[1], "rebuild yolo deadbeef");
    assert_eq!(lines[2], "health yolo");
}

#[test]
fn update_auto_restores_pre_update_snapshot_on_rebuild_and_health_check_failure() {
    for fail_stage in ["rebuild", "health"] {
        let dir = TempDir::new().expect("tempdir");
        let log = dir.path().join("events.log");
        let fake_incus = write_executable(
            &dir.path().join("fake-incus"),
            &format!("#!/bin/sh\necho \"incus $*\" >> '{}'\n", log.display()),
        );
        let rebuild = write_executable(
            &dir.path().join("rebuild.sh"),
            &format!(
                "#!/bin/sh\necho \"rebuild $1\" >> '{}'\n{}\n",
                log.display(),
                if fail_stage == "rebuild" {
                    "exit 17"
                } else {
                    "exit 0"
                }
            ),
        );
        let health = write_executable(
            &dir.path().join("health.sh"),
            &format!(
                "#!/bin/sh\necho \"health $1\" >> '{}'\n{}\n",
                log.display(),
                if fail_stage == "health" {
                    "exit 19"
                } else {
                    "exit 0"
                }
            ),
        );

        let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
        let engine = IncusEngine::new(IncusConfig {
            incus_bin: Some(fake_incus),
            rebuild_cmd: Some(vec![
                rebuild.to_string_lossy().into_owned(),
                "{name}".into(),
            ]),
            health_check_cmd: Some(vec![health.to_string_lossy().into_owned(), "{name}".into()]),
            ..Default::default()
        })
        .with_jobs(Arc::clone(&jobs));

        let reply = engine.update("yolo", None).expect("start failing update");
        let outcome = jobs.wait(&JobId::new(&reply.job_id)).expect("wait update");
        let expected_code = if fail_stage == "rebuild" { 17 } else { 19 };
        assert_eq!(
            outcome.status,
            JobStatus::Done {
                code: expected_code
            }
        );

        let lines: Vec<String> = std::fs::read_to_string(&log)
            .expect("read events log")
            .lines()
            .map(String::from)
            .collect();
        let created_snap = lines[0]
            .strip_prefix("incus snapshot create yolo ")
            .expect("first command must create pre-update snapshot");
        assert!(
            created_snap.starts_with("pre-update-"),
            "snapshot must start with pre-update-: {created_snap}"
        );
        let last = lines.last().expect("at least one line");
        assert_eq!(
            last,
            &format!("incus snapshot restore yolo {created_snap}"),
            "failed {fail_stage} must auto-restore the exact pre-update snapshot; log={lines:?}"
        );
    }
}

#[test]
fn mutations_reject_unsafe_names_and_enforce_per_container_single_flight() {
    let dir = TempDir::new().expect("tempdir");
    let slow_incus = write_executable(&dir.path().join("slow-incus"), "#!/bin/sh\nsleep 0.5\n");

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = IncusEngine::new(IncusConfig {
        incus_bin: Some(slow_incus),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    for bad in [
        "",
        "yolo;rm -rf /",
        "../escape",
        "-flag",
        "has space",
        "a/b",
    ] {
        assert!(
            matches!(
                engine.snapshot(bad, "ok"),
                Err(IncusError::InvalidName { .. })
            ),
            "unsafe container name `{bad}` must be rejected"
        );
        assert!(
            matches!(
                engine.snapshot("yolo", bad),
                Err(IncusError::InvalidName { .. })
            ),
            "unsafe snapshot label `{bad}` must be rejected"
        );
        assert!(
            matches!(
                engine.restore("yolo", bad),
                Err(IncusError::InvalidName { .. })
            ),
            "unsafe restore snapshot `{bad}` must be rejected"
        );
        assert!(
            matches!(
                engine.update("yolo", Some(bad)),
                Err(IncusError::InvalidName { .. })
            ),
            "unsafe target_sha `{bad}` must be rejected"
        );
    }

    let first = engine.snapshot("yolo", "snap1").expect("first snapshot");
    let conflict = engine
        .snapshot("yolo", "snap2")
        .expect_err("concurrent mutation on same container must fail");
    assert!(
        matches!(conflict, IncusError::OperationInProgress { ref active_job_id, .. } if active_job_id == &first.job_id),
        "expected OperationInProgress, got {conflict:?}"
    );

    // A different container is allowed concurrently.
    let sibling = engine
        .snapshot("sora", "snap1")
        .expect("different container must not be blocked");
    let _ = jobs.wait(&JobId::new(&first.job_id));
    let _ = jobs.wait(&JobId::new(&sibling.job_id));
}
