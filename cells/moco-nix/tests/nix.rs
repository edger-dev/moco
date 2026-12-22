//! TDD tests for `moco-nix` (pure-Rust symlink inspection + wire surface).
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use std::os::unix::fs::symlink;

use moco_core::{Cell, Func};
use moco_nix::wire::{self, StatusReply, StatusRequest, WireError};
use moco_nix::{NixCell, NixConfig, NixEngine, Platform, StatusNix};
use tempfile::TempDir;

#[test]
fn cell_and_func_specs_match_contract() {
    assert_eq!(NixCell::SPEC.name, "nix");
    assert_eq!(StatusNix::SPEC.name, "status");
    assert_eq!(wire::METHODS, &["status"]);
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
    let hm_store_114 =
        "/nix/store/qcznv0dgzn7cg4cry2v04k2c0sbpbpgr-home-manager-generation";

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

    let hm_store =
        "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-home-manager-generation";
    symlink(hm_store, hm_profiles.join("home-manager-9-link")).expect("symlink hm 9");
    let hm_profile = hm_profiles.join("home-manager");
    symlink("home-manager-9-link", &hm_profile).expect("symlink hm");

    let engine = NixEngine::new(NixConfig {
        platform: Platform::StandaloneHM,
        current_system: None,
        system_profiles_dir: None,
        home_manager_profile: Some(hm_profile),
        auto_update: false,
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

    let unknown_err = wire::dispatch(&engine, "rebuild", b"{}")
        .expect_err("unknown method must be refused");
    assert!(matches!(unknown_err, WireError::UnknownMethod(ref m) if m == "rebuild"));

    let bad_req = wire::dispatch(&engine, "status", b"not valid styx{{{")
        .expect_err("malformed request must be refused");
    assert!(matches!(bad_req, WireError::Request { .. }));
}
