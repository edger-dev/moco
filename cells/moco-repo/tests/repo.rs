//! TDD tests for `moco-repo` (engine + wire surface).
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use std::path::Path;
use std::process::Command;

use moco_core::{Cell, Func};
use moco_repo::wire::{self, FetchReply, FetchRequest, StatusReply, StatusRequest, WireError};
use moco_repo::{FetchRepo, RepoCell, RepoConfig, RepoEngine, RepoError, StatusRepo};
use tempfile::TempDir;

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
        "git {args:?} failed in {}: {}",
        cwd.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[allow(clippy::expect_used, reason = "test harness helper")]
fn setup_remote_and_clone() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = TempDir::new().expect("tempdir");
    let bare = dir.path().join("remote.git");
    let local = dir.path().join("local");

    std::fs::create_dir(&bare).expect("create bare dir");
    run_git(&bare, &["init", "--bare", "--initial-branch=main"]);

    run_git(
        dir.path(),
        &[
            "clone",
            bare.to_str().expect("utf8 path"),
            local.to_str().expect("utf8 path"),
        ],
    );
    run_git(&local, &["checkout", "-B", "main"]);
    std::fs::write(local.join("README.md"), "hello\n").expect("write readme");
    run_git(&local, &["add", "README.md"]);
    run_git(&local, &["commit", "-m", "initial commit"]);
    run_git(&local, &["push", "-u", "origin", "main"]);

    (dir, bare, local)
}

#[test]
fn cell_and_func_specs_match_contract() {
    assert_eq!(RepoCell::SPEC.name, "repo");
    assert_eq!(StatusRepo::SPEC.name, "status");
    assert_eq!(FetchRepo::SPEC.name, "fetch");
    assert_eq!(wire::METHODS, &["status", "fetch"]);
}

#[test]
fn status_reports_clean_dirty_ahead_and_missing_repos() {
    let (dir, _bare, local) = setup_remote_and_clone();
    let expected_sha = run_git(&local, &["rev-parse", "HEAD"]);
    let missing = dir.path().join("does-not-exist");

    let engine = RepoEngine::new(vec![
        RepoConfig {
            name: "moco".into(),
            path: local.to_string_lossy().into_owned(),
            branch: "main".into(),
            auto_sync: true,
        },
        RepoConfig {
            name: "missing".into(),
            path: missing.to_string_lossy().into_owned(),
            branch: "main".into(),
            auto_sync: false,
        },
    ]);

    let statuses = engine.status();
    assert_eq!(statuses.len(), 2);

    let clean = &statuses[0];
    assert_eq!(clean.name, "moco");
    assert_eq!(clean.branch, "main");
    assert_eq!(clean.head_sha, expected_sha);
    assert_eq!(clean.head_subject, "initial commit");
    assert!(clean.head_ts > 0);
    assert!(!clean.dirty);
    assert_eq!(clean.ahead, 0);
    assert_eq!(clean.behind, 0);
    assert!(clean.auto_sync);
    assert!(clean.last_error.is_none());

    let broken = &statuses[1];
    assert_eq!(broken.name, "missing");
    assert!(broken.last_error.is_some());

    // Make the working tree dirty and commit locally (ahead = 1).
    std::fs::write(local.join("note.txt"), "ahead\n").expect("write note");
    run_git(&local, &["add", "note.txt"]);
    run_git(&local, &["commit", "-m", "local ahead commit"]);
    std::fs::write(local.join("dirty.txt"), "untracked\n").expect("write dirty");

    let updated = engine.status();
    let after = &updated[0];
    assert_eq!(after.head_subject, "local ahead commit");
    assert!(after.dirty);
    assert_eq!(after.ahead, 1);
    assert_eq!(after.behind, 0);
    assert!(after.last_error.is_none());
}

#[test]
fn fetch_updates_behind_count_from_remote_and_rejects_unknown_name() {
    let (dir, bare, local) = setup_remote_and_clone();
    let peer = dir.path().join("peer");

    run_git(
        dir.path(),
        &[
            "clone",
            bare.to_str().expect("utf8 path"),
            peer.to_str().expect("utf8 path"),
        ],
    );
    std::fs::write(peer.join("upstream.txt"), "from remote\n").expect("write upstream");
    run_git(&peer, &["add", "upstream.txt"]);
    run_git(&peer, &["commit", "-m", "upstream commit"]);
    run_git(&peer, &["push", "origin", "main"]);

    let engine = RepoEngine::new(vec![RepoConfig {
        name: "moco".into(),
        path: local.to_string_lossy().into_owned(),
        branch: "main".into(),
        auto_sync: false,
    }]);

    // Before fetch, local tracking ref hasn't seen the remote commit yet.
    let before = engine.status();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].behind, 0);

    // Unknown repo returns typed error.
    let err = engine
        .fetch(Some("nonexistent"))
        .expect_err("unknown repo must fail");
    assert!(matches!(err, RepoError::UnknownRepo { .. }));

    // Targeted fetch refreshes remote tracking refs and exposes behind == 1.
    let fetched = engine.fetch(Some("moco")).expect("targeted fetch succeeds");
    assert_eq!(fetched.len(), 1);
    assert_eq!(fetched[0].name, "moco");
    assert_eq!(fetched[0].ahead, 0);
    assert_eq!(fetched[0].behind, 1);
    assert!(fetched[0].last_error.is_none());

    // Fetch all (None) also succeeds and returns refreshed status.
    let fetched_all = engine.fetch(None).expect("fetch all succeeds");
    assert_eq!(fetched_all.len(), 1);
    assert_eq!(fetched_all[0].behind, 1);
}

#[test]
fn wire_dispatch_round_trips_status_fetch_and_rejects_unknown_or_malformed() {
    let (dir, _bare, local) = setup_remote_and_clone();
    let missing = dir.path().join("absent");

    let engine = RepoEngine::new(vec![
        RepoConfig {
            name: "moco".into(),
            path: local.to_string_lossy().into_owned(),
            branch: "main".into(),
            auto_sync: true,
        },
        RepoConfig {
            name: "absent".into(),
            path: missing.to_string_lossy().into_owned(),
            branch: "main".into(),
            auto_sync: false,
        },
    ]);

    let req = wire::encode(&StatusRequest {}).expect("encode status request");
    let raw = wire::dispatch(&engine, "status", &req).expect("dispatch status");
    let reply: StatusReply = wire::decode(&raw).expect("decode status reply");
    assert_eq!(reply.repos.len(), 2);
    assert_eq!(reply.repos[0].name, "moco");
    assert!(reply.repos[0].last_error.is_none());
    assert_eq!(reply.repos[1].name, "absent");
    assert!(reply.repos[1].last_error.is_some());

    let fetch_req = wire::encode(&FetchRequest {
        name: Some("moco".into()),
    })
    .expect("encode fetch request");
    let fetch_raw = wire::dispatch(&engine, "fetch", &fetch_req).expect("dispatch fetch");
    let fetch_reply: FetchReply = wire::decode(&fetch_raw).expect("decode fetch reply");
    assert_eq!(fetch_reply.repos.len(), 1);
    assert_eq!(fetch_reply.repos[0].name, "moco");

    let fetch_all_req = wire::encode(&FetchRequest { name: None }).expect("encode fetch-all");
    let fetch_all_raw =
        wire::dispatch(&engine, "fetch", &fetch_all_req).expect("dispatch fetch-all");
    let fetch_all_reply: FetchReply = wire::decode(&fetch_all_raw).expect("decode fetch-all reply");
    assert_eq!(fetch_all_reply.repos.len(), 2);
    assert!(fetch_all_reply.repos[0].last_error.is_none());
    assert!(fetch_all_reply.repos[1].last_error.is_some());

    let unknown_err =
        wire::dispatch(&engine, "push", b"{}").expect_err("unknown method must be refused");
    assert!(matches!(unknown_err, WireError::UnknownMethod(ref m) if m == "push"));

    let bad_req = wire::dispatch(&engine, "fetch", b"not a valid styx expr{{{")
        .expect_err("malformed request must be refused");
    assert!(matches!(bad_req, WireError::Request { .. }));
}

#[test]
fn targeted_fetch_captures_git_failure_in_last_error() {
    let (dir, bare, local) = setup_remote_and_clone();
    // Point origin at a missing directory so `git fetch` fails while `status` still works.
    let broken_remote = dir.path().join("gone.git");
    run_git(
        &local,
        &[
            "remote",
            "set-url",
            "origin",
            broken_remote.to_str().expect("utf8 path"),
        ],
    );
    let _ = bare;

    let engine = RepoEngine::new(vec![RepoConfig {
        name: "moco".into(),
        path: local.to_string_lossy().into_owned(),
        branch: "main".into(),
        auto_sync: false,
    }]);

    let res = engine
        .fetch(Some("moco"))
        .expect("targeted fetch captures git failure in last_error instead of returning Err");
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].name, "moco");
    assert!(res[0].last_error.is_some());
}

#[test]
fn status_reports_detached_head_with_zero_ahead_behind() {
    let (_dir, _bare, local) = setup_remote_and_clone();
    std::fs::write(local.join("extra.txt"), "extra\n").expect("write extra");
    run_git(&local, &["add", "extra.txt"]);
    run_git(&local, &["commit", "-m", "second commit"]);
    let head = run_git(&local, &["rev-parse", "HEAD"]);
    run_git(&local, &["checkout", "--detach", &head]);

    let engine = RepoEngine::new(vec![RepoConfig {
        name: "moco".into(),
        path: local.to_string_lossy().into_owned(),
        branch: "main".into(),
        auto_sync: false,
    }]);

    let statuses = engine.status();
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].branch, "HEAD");
    assert_eq!(statuses[0].head_sha, head);
    assert_eq!(statuses[0].ahead, 0);
    assert_eq!(statuses[0].behind, 0);
    assert!(statuses[0].last_error.is_none());
}
