//! TDD tests for `moco-nix` (pure-Rust symlink inspection + wire surface).
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use moco_core::{Cell, Func};
use moco_job::{JobId, JobRegistry, JobStatus};
use moco_nix::wire::{
    self, ConfirmReply, ConfirmRequest, SetAutoUpdateReply, SetAutoUpdateRequest, StatusReply,
    StatusRequest, UpdateReply, UpdateRequest, UpdateScope, WireError,
};
use moco_nix::{
    ConfirmFunc, NixCell, NixCommands, NixConfig, NixEngine, NixError, Platform, SetAutoUpdateFunc,
    StatusNix, UpdateFunc,
};
use tempfile::TempDir;

#[test]
fn cell_and_func_specs_match_contract() {
    assert_eq!(NixCell::SPEC.name, "nix");
    assert_eq!(StatusNix::SPEC.name, "status");
    assert_eq!(UpdateFunc::SPEC.name, "update");
    assert_eq!(ConfirmFunc::SPEC.name, "confirm");
    assert_eq!(SetAutoUpdateFunc::SPEC.name, "set_auto_update");
    assert_eq!(
        wire::METHODS,
        &["status", "update", "confirm", "set_auto_update"]
    );
}

#[test]
fn nixos_reads_system_and_home_manager_generations_from_symlinks() {
    let dir = TempDir::new().expect("tempdir");
    let run_dir = dir.path().join("run");
    let sys_profiles = dir.path().join("profiles");
    let hm_profiles = dir.path().join("hm-profiles");
    std::fs::create_dir_all(&run_dir).expect("mkdir run");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir sys_profiles");
    std::fs::create_dir_all(&hm_profiles).expect("mkdir hm_profiles");

    let sys_store_35 =
        "/nix/store/pjc06zfyf0zh6llg56qi8haph1bd9mk5-nixos-system-yolo-lxc-27.05.20261201.1111111";
    let sys_store_36 =
        "/nix/store/wygfia4srpscy67q3ih1dn5n1b4gbqwl-nixos-system-yolo-lxc-27.05.20261209.a349d4b";
    let hm_store_114 = "/nix/store/qcznv0dgzn7cg4cry2v04k2c0sbpbpgr-home-manager-generation";

    let current_system = run_dir.join("current-system");
    symlink(sys_store_36, &current_system).expect("symlink current-system");
    symlink(sys_store_35, sys_profiles.join("system-35-link")).expect("symlink 35");
    symlink(sys_store_36, sys_profiles.join("system-36-link")).expect("symlink 36");
    symlink("system-36-link", sys_profiles.join("system")).expect("symlink system");

    symlink(hm_store_114, hm_profiles.join("home-manager-114-link")).expect("symlink hm 114");
    let hm_profile = hm_profiles.join("home-manager");
    symlink("home-manager-114-link", &hm_profile).expect("symlink hm");

    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        system_profiles_dir: Some(sys_profiles),
        home_manager_profile: Some(hm_profile),
        auto_update: true,
        ..Default::default()
    });

    let status = engine.status();
    assert_eq!(status.platform, Platform::NixOS);
    assert!(status.auto_update);
    assert_eq!(status.active_job_id, None);

    let sys = status.system.expect("system gen must resolve");
    assert_eq!(sys.generation, 36);
    assert_eq!(sys.store_path, sys_store_36);
    assert_eq!(sys.label, "nixos-system-yolo-lxc-27.05.20261209.a349d4b");
    assert_eq!(sys.rev.as_deref(), Some("a349d4b"));
    assert!(sys.activated_at.is_some());

    let hm = status.home_manager.expect("hm gen must resolve");
    assert_eq!(hm.generation, 114);
    assert_eq!(hm.store_path, hm_store_114);
    assert_eq!(hm.label, "home-manager-generation");
    assert!(hm.activated_at.is_some());
}

#[test]
fn darwin_reads_system_without_home_manager() {
    let dir = TempDir::new().expect("tempdir");
    let sys_profiles = dir.path().join("profiles");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir profiles");

    let darwin_store =
        "/nix/store/0123456789abcdef0123456789abcdef-darwin-system-25.05.20260401.deadbee";
    let current_system = dir.path().join("current-system");
    symlink(darwin_store, &current_system).expect("symlink current-system");
    symlink(darwin_store, sys_profiles.join("system-7-link")).expect("symlink 7");

    let engine = NixEngine::new(NixConfig {
        platform: Platform::Darwin,
        current_system: Some(current_system),
        system_profiles_dir: Some(sys_profiles),
        home_manager_profile: None,
        auto_update: false,
        ..Default::default()
    });

    let status = engine.status();
    assert_eq!(status.platform, Platform::Darwin);
    assert!(!status.auto_update);
    assert!(status.home_manager.is_none());

    let sys = status.system.expect("darwin system gen must resolve");
    assert_eq!(sys.generation, 7);
    assert_eq!(sys.store_path, darwin_store);
    assert_eq!(sys.label, "darwin-system-25.05.20260401.deadbee");
    assert_eq!(sys.rev.as_deref(), Some("deadbee"));
    assert!(sys.activated_at.is_some());
}

#[test]
fn standalone_hm_reads_only_home_manager_and_handles_missing_links() {
    let dir = TempDir::new().expect("tempdir");
    let hm_profiles = dir.path().join("hm");
    std::fs::create_dir_all(&hm_profiles).expect("mkdir hm");

    let hm_store = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-home-manager-generation";
    symlink(hm_store, hm_profiles.join("home-manager-9-link")).expect("symlink hm 9");
    let hm_profile = hm_profiles.join("home-manager");
    symlink("home-manager-9-link", &hm_profile).expect("symlink hm");

    let engine = NixEngine::new(NixConfig {
        platform: Platform::StandaloneHM,
        current_system: None,
        system_profiles_dir: None,
        home_manager_profile: Some(hm_profile),
        auto_update: false,
        ..Default::default()
    });

    let status = engine.status();
    assert_eq!(status.platform, Platform::StandaloneHM);
    assert!(status.system.is_none());
    let hm = status.home_manager.expect("hm must resolve");
    assert_eq!(hm.generation, 9);
    assert_eq!(hm.store_path, hm_store);

    // Missing paths produce None cleanly.
    let empty_engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(dir.path().join("no-such-system")),
        system_profiles_dir: Some(dir.path().join("no-such-profiles")),
        home_manager_profile: Some(dir.path().join("no-such-hm")),
        auto_update: false,
        ..Default::default()
    });
    let empty_status = empty_engine.status();
    assert!(empty_status.system.is_none());
    assert!(empty_status.home_manager.is_none());
}

#[test]
fn detect_resolves_host_config_without_panicking() {
    let cfg = NixConfig::detect();
    let engine = NixEngine::new(cfg.clone());
    let status = engine.status();
    assert_eq!(status.platform, cfg.platform);
}

#[test]
fn wire_dispatch_round_trips_status_and_rejects_unknown_or_malformed() {
    let dir = TempDir::new().expect("tempdir");
    let sys_profiles = dir.path().join("profiles");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir profiles");

    let sys_store =
        "/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-nixos-system-box-26.05.20260501.cafebabe";
    let current_system = dir.path().join("current-system");
    symlink(sys_store, &current_system).expect("symlink current");
    symlink(sys_store, sys_profiles.join("system-12-link")).expect("symlink 12");

    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        system_profiles_dir: Some(sys_profiles),
        home_manager_profile: None,
        auto_update: true,
        ..Default::default()
    });

    let req = wire::encode(&StatusRequest {}).expect("encode status request");
    let raw = wire::dispatch(&engine, "status", &req).expect("dispatch status");
    let reply: StatusReply = wire::decode(&raw).expect("decode status reply");
    assert_eq!(reply.platform, Platform::NixOS);
    assert!(reply.auto_update);
    assert!(reply.home_manager.is_none());
    let sys = reply.system.expect("system present in reply");
    assert_eq!(sys.generation, 12);
    assert_eq!(sys.rev.as_deref(), Some("cafebabe"));

    let unknown_err =
        wire::dispatch(&engine, "rebuild", b"{}").expect_err("unknown method must be refused");
    assert!(matches!(unknown_err, WireError::UnknownMethod(ref m) if m == "rebuild"));

    let bad_req = wire::dispatch(&engine, "status", b"not valid styx{{{")
        .expect_err("malformed request must be refused");
    assert!(matches!(bad_req, WireError::Request { .. }));
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn write_script(path: &Path, body: &str) -> String {
    std::fs::write(path, body).expect("write script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod script");
    path.to_string_lossy().into_owned()
}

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

#[test]
fn update_dry_build_only_runs_build_and_never_runs_switch() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let build_sh = write_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let switch_sh = write_script(
        &dir.path().join("switch.sh"),
        &format!("#!/bin/sh\necho switch >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            system_switch: vec![switch_sh],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect("dry build starts");
    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait dry build");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(recorded.lines().collect::<Vec<_>>(), vec!["build"]);
}

#[test]
fn update_build_failure_never_runs_switch() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let build_sh = write_script(
        &dir.path().join("build-fail.sh"),
        &format!(
            "#!/bin/sh\necho build-fail >> '{}'\nexit 42\n",
            log.display()
        ),
    );
    let switch_sh = write_script(
        &dir.path().join("switch.sh"),
        &format!("#!/bin/sh\necho switch >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            system_switch: vec![switch_sh],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: None,
        })
        .expect("update job starts");
    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait failed build");
    assert_eq!(outcome.status, JobStatus::Done { code: 42 });

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(recorded.lines().collect::<Vec<_>>(), vec!["build-fail"]);
}

#[test]
fn update_happy_path_runs_build_before_switch_for_both_scopes() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let sys_build = write_script(
        &dir.path().join("sys-build.sh"),
        &format!("#!/bin/sh\necho sys-build >> '{}'\n", log.display()),
    );
    let sys_switch = write_script(
        &dir.path().join("sys-switch.sh"),
        &format!("#!/bin/sh\necho sys-switch >> '{}'\n", log.display()),
    );
    let hm_build = write_script(
        &dir.path().join("hm-build.sh"),
        &format!("#!/bin/sh\necho hm-build >> '{}'\n", log.display()),
    );
    let hm_switch = write_script(
        &dir.path().join("hm-switch.sh"),
        &format!("#!/bin/sh\necho hm-switch >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        commands: Some(NixCommands {
            system_build: vec![sys_build],
            system_switch: vec![sys_switch],
            home_manager_build: vec![hm_build],
            home_manager_switch: vec![hm_switch],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let req = wire::encode(&UpdateRequest {
        target_sha: None,
        scope: UpdateScope::Both,
        dry_build_only: false,
        rollback_timeout_secs: None,
    })
    .expect("encode update request");
    let raw = wire::dispatch(&engine, "update", &req).expect("dispatch update");
    let reply: UpdateReply = wire::decode(&raw).expect("decode update reply");

    let outcome = jobs.wait(&JobId::new(&reply.job_id)).expect("wait update");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(
        recorded.lines().collect::<Vec<_>>(),
        vec!["sys-build", "hm-build", "sys-switch", "hm-switch"]
    );
}

#[test]
fn update_validates_clean_flake_repo_and_target_sha() {
    let dir = TempDir::new().expect("tempdir");
    let flake = dir.path().join("flake");
    std::fs::create_dir(&flake).expect("mkdir flake");
    run_git(&flake, &["init", "-b", "main"]);
    std::fs::write(flake.join("flake.nix"), "{}\n").expect("write flake.nix");
    run_git(&flake, &["add", "flake.nix"]);
    run_git(&flake, &["commit", "-m", "init flake"]);
    let head_sha = run_git(&flake, &["rev-parse", "HEAD"]);

    let noop = write_script(&dir.path().join("noop.sh"), "#!/bin/sh\nexit 0\n");
    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        flake_repo: Some(flake.clone()),
        commands: Some(NixCommands {
            system_build: vec![noop.clone()],
            system_switch: vec![noop],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    // Dirty flake repo is refused.
    std::fs::write(flake.join("untracked.nix"), "dirty\n").expect("write dirty");
    let dirty_err = engine
        .update(UpdateRequest {
            target_sha: Some(head_sha.clone()),
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect_err("dirty flake repo must be refused");
    assert!(
        matches!(dirty_err, NixError::DirtyFlakeRepo { .. }),
        "expected DirtyFlakeRepo, got {dirty_err:?}"
    );
    std::fs::remove_file(flake.join("untracked.nix")).expect("remove dirty");

    // Mismatched target_sha is refused.
    let mismatch_err = engine
        .update(UpdateRequest {
            target_sha: Some("0000000000000000000000000000000000000000".into()),
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect_err("mismatched target_sha must be refused");
    assert!(
        matches!(mismatch_err, NixError::TargetShaMismatch { .. }),
        "expected TargetShaMismatch, got {mismatch_err:?}"
    );

    // Matching target_sha succeeds.
    let ok_reply = engine
        .update(UpdateRequest {
            target_sha: Some(head_sha),
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect("matching target_sha succeeds");
    let outcome = jobs
        .wait(&JobId::new(&ok_reply.job_id))
        .expect("wait matching sha update");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });
}

#[test]
fn update_tracks_active_job_id_and_enforces_single_flight() {
    let dir = TempDir::new().expect("tempdir");
    let slow_build = write_script(&dir.path().join("slow.sh"), "#!/bin/sh\nsleep 0.5\n");
    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        commands: Some(NixCommands {
            system_build: vec![slow_build.clone()],
            system_switch: vec![slow_build],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    assert_eq!(engine.status().active_job_id, None);

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect("start slow update");

    assert_eq!(
        engine.status().active_job_id.as_deref(),
        Some(reply.job_id.as_str())
    );

    let second = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: None,
        })
        .expect_err("concurrent update must be refused");
    assert!(
        matches!(second, NixError::UpdateInProgress { ref active_job_id } if active_job_id == &reply.job_id),
        "expected UpdateInProgress, got {second:?}"
    );

    let outcome = jobs.wait(&JobId::new(&reply.job_id)).expect("wait slow");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });
    assert_eq!(engine.status().active_job_id, None);
}

#[test]
fn set_auto_update_toggles_runtime_flag_and_round_trips_over_wire() {
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        auto_update: false,
        ..Default::default()
    });

    assert!(!engine.status().auto_update);

    let req = wire::encode(&SetAutoUpdateRequest { enabled: true }).expect("encode toggle");
    let raw = wire::dispatch(&engine, "set_auto_update", &req).expect("dispatch set_auto_update");
    let reply: SetAutoUpdateReply = wire::decode(&raw).expect("decode toggle reply");
    assert!(reply.auto_update);
    assert!(engine.status().auto_update);

    let disabled = engine.set_auto_update(false);
    assert!(!disabled.auto_update);
    assert!(!engine.status().auto_update);
}

#[test]
fn tier2_update_arms_rollback_runs_test_redacts_token_and_confirms() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let sys_profiles = dir.path().join("profiles");
    std::fs::create_dir_all(&sys_profiles).expect("mkdir profiles");

    let prev_store =
        "/nix/store/11111111111111111111111111111111-nixos-system-prev-27.05.20261201.aaaaaaa";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");
    symlink(prev_store, sys_profiles.join("system-35-link")).expect("symlink 35");

    let build_sh = write_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let switch_sh = write_script(
        &dir.path().join("switch.sh"),
        &format!("#!/bin/sh\necho switch >> '{}'\n", log.display()),
    );
    let arm_sh = write_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho \"arm $1 $2 $3\" >> '{}'\n", log.display()),
    );
    let test_sh = write_script(
        &dir.path().join("test.sh"),
        &format!("#!/bin/sh\necho test >> '{}'\n", log.display()),
    );
    let cancel_sh = write_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho \"cancel $1\" >> '{}'\n", log.display()),
    );
    let boot_sh = write_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        system_profiles_dir: Some(sys_profiles),
        require_external_confirm: true,
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            system_switch: vec![switch_sh],
            test_cmd: vec![test_sh],
            boot_cmd: vec![boot_sh],
            arm_rollback_cmd: vec![
                arm_sh,
                "{timer_unit}".into(),
                "{timeout_secs}".into(),
                "{previous_system}".into(),
            ],
            cancel_rollback_cmd: vec![cancel_sh, "{timer_unit}".into()],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let req = wire::encode(&UpdateRequest {
        target_sha: None,
        scope: UpdateScope::System,
        dry_build_only: false,
        rollback_timeout_secs: Some(60),
    })
    .expect("encode tier2 update");
    let raw = wire::dispatch(&engine, "update", &req).expect("dispatch tier2 update");
    let reply: UpdateReply = wire::decode(&raw).expect("decode tier2 update reply");
    let token = reply
        .confirm_token
        .clone()
        .expect("tier 2 update must return confirm_token directly to caller");
    assert!(!token.is_empty(), "confirm_token must be non-empty");

    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait tier 2 update");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });

    // Status over wire exposes pending_rollback and NEVER leaks confirm_token.
    let raw_status = wire::dispatch(&engine, "status", b"{}").expect("dispatch status");
    let raw_status_str = String::from_utf8_lossy(&raw_status);
    assert!(
        !raw_status_str.contains(&token),
        "confirm_token MUST NEVER appear in serialized NixStatus: {raw_status_str}"
    );
    let status: StatusReply = wire::decode(&raw_status).expect("decode status");
    let pending = status
        .pending_rollback
        .expect("pending_rollback must be set after Tier 2 activation");
    assert_eq!(pending.previous_system, prev_store);
    assert!(pending.require_external_confirm);
    assert!(pending.deadline_unix_secs > 0);
    assert!(!pending.timer_unit.is_empty());

    // `take_auto_confirm_token` returns None when require_external_confirm=true.
    assert!(
        engine.take_auto_confirm_token().is_none(),
        "critical host must never hand out auto-confirm token"
    );

    // Exact execution sequence before confirm: build -> arm -> test (NEVER switch or boot).
    let before_confirm = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(
        before_confirm.lines().collect::<Vec<_>>(),
        vec![
            "build".to_string(),
            format!("arm {} 60 {}", pending.timer_unit, prev_store),
            "test".to_string(),
        ]
    );

    // Concurrent update while rollback is pending is refused.
    let pending_err = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: Some(60),
        })
        .expect_err("cannot start another update while rollback confirmation is pending");
    assert!(
        matches!(pending_err, NixError::RollbackPending { .. }),
        "expected RollbackPending, got {pending_err:?}"
    );

    // Wrong confirm token fails and leaves timer armed and boot uncalled.
    let bad_confirm = wire::encode(&ConfirmRequest {
        token: "wrong-token".into(),
    })
    .expect("encode bad confirm");
    let bad_err = wire::dispatch(&engine, "confirm", &bad_confirm)
        .expect_err("wrong confirm token must be refused");
    assert!(
        matches!(bad_err, WireError::Nix(NixError::InvalidConfirmToken)),
        "expected InvalidConfirmToken, got {bad_err:?}"
    );
    assert!(engine.status().pending_rollback.is_some());
    let still_before = std::fs::read_to_string(&log).expect("read log after bad confirm");
    assert_eq!(still_before, before_confirm);

    // Valid confirm token cancels timer, runs boot, and clears pending_rollback.
    let good_confirm = wire::encode(&ConfirmRequest { token }).expect("encode good confirm");
    let raw_confirm =
        wire::dispatch(&engine, "confirm", &good_confirm).expect("dispatch valid confirm");
    let confirmed: ConfirmReply = wire::decode(&raw_confirm).expect("decode confirm reply");
    assert!(confirmed.pending_rollback.is_none());
    assert!(engine.status().pending_rollback.is_none());

    let after_confirm = std::fs::read_to_string(&log).expect("read log after valid confirm");
    assert_eq!(
        after_confirm.lines().collect::<Vec<_>>(),
        vec![
            "build".to_string(),
            format!("arm {} 60 {}", pending.timer_unit, prev_store),
            "test".to_string(),
            format!("cancel {}", pending.timer_unit),
            "boot".to_string(),
        ]
    );
}

#[test]
fn tier2_build_failure_never_arms_timer_or_runs_test_or_boot() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let prev_store =
        "/nix/store/22222222222222222222222222222222-nixos-system-prev-27.05.20261201.bbbbbbb";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");

    let build_sh = write_script(
        &dir.path().join("build-fail.sh"),
        &format!(
            "#!/bin/sh\necho build-fail >> '{}'\nexit 42\n",
            log.display()
        ),
    );
    let arm_sh = write_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho arm >> '{}'\n", log.display()),
    );
    let test_sh = write_script(
        &dir.path().join("test.sh"),
        &format!("#!/bin/sh\necho test >> '{}'\n", log.display()),
    );
    let cancel_sh = write_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho cancel >> '{}'\n", log.display()),
    );
    let boot_sh = write_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        default_rollback_timeout_secs: Some(60),
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            test_cmd: vec![test_sh],
            boot_cmd: vec![boot_sh],
            arm_rollback_cmd: vec![arm_sh],
            cancel_rollback_cmd: vec![cancel_sh],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: None,
        })
        .expect("tier 2 job starts");
    assert!(reply.confirm_token.is_some());

    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait failed tier2 build");
    assert_eq!(outcome.status, JobStatus::Done { code: 42 });

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(recorded.lines().collect::<Vec<_>>(), vec!["build-fail"]);
    assert!(engine.status().pending_rollback.is_none());
    assert!(engine.take_auto_confirm_token().is_none());
}

#[test]
fn tier2_dry_build_only_never_arms_timer_or_runs_test_or_boot() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let prev_store =
        "/nix/store/33333333333333333333333333333333-nixos-system-prev-27.05.20261201.ccccccc";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");

    let build_sh = write_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let arm_sh = write_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho arm >> '{}'\n", log.display()),
    );
    let test_sh = write_script(
        &dir.path().join("test.sh"),
        &format!("#!/bin/sh\necho test >> '{}'\n", log.display()),
    );
    let cancel_sh = write_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho cancel >> '{}'\n", log.display()),
    );
    let boot_sh = write_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        default_rollback_timeout_secs: Some(60),
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            test_cmd: vec![test_sh],
            boot_cmd: vec![boot_sh],
            arm_rollback_cmd: vec![arm_sh],
            cancel_rollback_cmd: vec![cancel_sh],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: true,
            rollback_timeout_secs: Some(60),
        })
        .expect("dry build with tier2 config starts");
    assert!(
        reply.confirm_token.is_none(),
        "dry_build_only must not return confirm_token"
    );

    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait dry build");
    assert_eq!(outcome.status, JobStatus::Done { code: 0 });

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(recorded.lines().collect::<Vec<_>>(), vec!["build"]);
    assert!(engine.status().pending_rollback.is_none());
}

#[test]
fn tier2_test_failure_cancels_timer_and_clears_pending_rollback() {
    let dir = TempDir::new().expect("tempdir");
    let log = dir.path().join("events.log");
    let prev_store =
        "/nix/store/44444444444444444444444444444444-nixos-system-prev-27.05.20261201.ddddddd";
    let current_system = dir.path().join("current-system");
    symlink(prev_store, &current_system).expect("symlink current-system");

    let build_sh = write_script(
        &dir.path().join("build.sh"),
        &format!("#!/bin/sh\necho build >> '{}'\n", log.display()),
    );
    let arm_sh = write_script(
        &dir.path().join("arm.sh"),
        &format!("#!/bin/sh\necho arm >> '{}'\n", log.display()),
    );
    let test_fail_sh = write_script(
        &dir.path().join("test-fail.sh"),
        &format!("#!/bin/sh\necho test-fail >> '{}'\nexit 7\n", log.display()),
    );
    let cancel_sh = write_script(
        &dir.path().join("cancel.sh"),
        &format!("#!/bin/sh\necho cancel >> '{}'\n", log.display()),
    );
    let boot_sh = write_script(
        &dir.path().join("boot.sh"),
        &format!("#!/bin/sh\necho boot >> '{}'\n", log.display()),
    );

    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));
    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(current_system),
        commands: Some(NixCommands {
            system_build: vec![build_sh],
            test_cmd: vec![test_fail_sh],
            boot_cmd: vec![boot_sh],
            arm_rollback_cmd: vec![arm_sh],
            cancel_rollback_cmd: vec![cancel_sh],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let reply = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: Some(60),
        })
        .expect("tier 2 job starts");

    let outcome = jobs
        .wait(&JobId::new(&reply.job_id))
        .expect("wait failed test");
    assert!(matches!(outcome.status, JobStatus::Done { code } if code != 0));

    let recorded = std::fs::read_to_string(&log).expect("read events log");
    assert_eq!(
        recorded.lines().collect::<Vec<_>>(),
        vec!["build", "arm", "test-fail", "cancel"]
    );
    assert!(engine.status().pending_rollback.is_none());
}

#[test]
fn tier2_rejects_zero_timeout_and_missing_previous_system() {
    let dir = TempDir::new().expect("tempdir");
    let noop = write_script(&dir.path().join("noop.sh"), "#!/bin/sh\nexit 0\n");
    let jobs = Arc::new(JobRegistry::ungoverned().expect("job registry"));

    let engine = NixEngine::new(NixConfig {
        platform: Platform::NixOS,
        current_system: Some(dir.path().join("missing-current-system")),
        commands: Some(NixCommands {
            system_build: vec![noop.clone()],
            test_cmd: vec![noop.clone()],
            boot_cmd: vec![noop.clone()],
            arm_rollback_cmd: vec![noop.clone()],
            cancel_rollback_cmd: vec![noop],
            ..Default::default()
        }),
        ..Default::default()
    })
    .with_jobs(Arc::clone(&jobs));

    let zero_err = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: Some(0),
        })
        .expect_err("zero rollback timeout must be refused");
    assert!(
        matches!(
            zero_err,
            NixError::RollbackTimeoutInvalid { timeout_secs: 0 }
        ),
        "expected RollbackTimeoutInvalid, got {zero_err:?}"
    );

    let missing_prev_err = engine
        .update(UpdateRequest {
            target_sha: None,
            scope: UpdateScope::System,
            dry_build_only: false,
            rollback_timeout_secs: Some(60),
        })
        .expect_err("missing current-system must be refused for Tier 2");
    assert!(
        matches!(missing_prev_err, NixError::MissingPreviousSystem { .. }),
        "expected MissingPreviousSystem, got {missing_prev_err:?}"
    );
}

#[test]
fn targeted_sudo_elevation_prefixes_only_privileged_system_commands() {
    let flake = Path::new("/home/yjpark/.flakes");

    let nixos_elevated =
        NixCommands::defaults_for_with_elevation(Platform::NixOS, Some(flake), true);
    assert_eq!(
        nixos_elevated.system_build,
        vec!["nixos-rebuild", "build", "--flake", "/home/yjpark/.flakes"],
        "system_build must stay unprivileged"
    );
    assert_eq!(
        nixos_elevated.home_manager_build,
        vec!["home-manager", "build", "--flake", "/home/yjpark/.flakes"],
        "home_manager_build must stay unprivileged"
    );
    assert_eq!(
        nixos_elevated.home_manager_switch,
        vec!["home-manager", "switch", "--flake", "/home/yjpark/.flakes"],
        "home_manager_switch must stay unprivileged"
    );
    assert_eq!(
        nixos_elevated.system_switch,
        vec![
            "sudo",
            "-n",
            "nixos-rebuild",
            "switch",
            "--flake",
            "/home/yjpark/.flakes",
        ]
    );
    assert_eq!(
        nixos_elevated.test_cmd,
        vec![
            "sudo",
            "-n",
            "nixos-rebuild",
            "test",
            "--flake",
            "/home/yjpark/.flakes",
        ]
    );
    assert_eq!(
        nixos_elevated.boot_cmd,
        vec![
            "sudo",
            "-n",
            "nixos-rebuild",
            "boot",
            "--flake",
            "/home/yjpark/.flakes",
        ]
    );
    assert_eq!(
        &nixos_elevated.arm_rollback_cmd[..3],
        &["sudo", "-n", "systemd-run"]
    );
    assert_eq!(
        nixos_elevated.cancel_rollback_cmd,
        vec!["sudo", "-n", "systemctl", "stop", "{timer_unit}"]
    );

    let nixos_plain = NixCommands::defaults_for(Platform::NixOS, Some(flake));
    assert_eq!(
        nixos_plain.system_switch,
        vec!["nixos-rebuild", "switch", "--flake", "/home/yjpark/.flakes"]
    );
    assert_eq!(nixos_plain.arm_rollback_cmd[0], "systemd-run");
    assert_eq!(nixos_plain.cancel_rollback_cmd[0], "systemctl");

    let darwin_elevated =
        NixCommands::defaults_for_with_elevation(Platform::Darwin, Some(flake), true);
    assert_eq!(
        darwin_elevated.system_build,
        vec!["darwin-rebuild", "build", "--flake", "/home/yjpark/.flakes"]
    );
    assert_eq!(
        darwin_elevated.system_switch,
        vec![
            "sudo",
            "-n",
            "darwin-rebuild",
            "switch",
            "--flake",
            "/home/yjpark/.flakes",
        ]
    );
    assert_eq!(darwin_elevated.home_manager_switch[0], "home-manager");

    let hm_elevated =
        NixCommands::defaults_for_with_elevation(Platform::StandaloneHM, Some(flake), true);
    assert!(hm_elevated.system_switch.is_empty());
    assert_eq!(hm_elevated.home_manager_switch[0], "home-manager");
}
