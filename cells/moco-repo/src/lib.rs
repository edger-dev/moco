//! moco-repo — fleet git inspection, fetch, and Tier 1 guarded sync cell.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

pub mod engine;
pub mod error;
pub mod schema;
pub mod wire;

pub use engine::RepoEngine;
pub use error::RepoError;
pub use schema::{RepoConfig, RepoStatus, SyncReply};
pub use wire::{METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The repo cell: exposes git repository status, fetch, Tier 1 guarded sync,
/// and runtime auto-sync toggle as moco functions.
pub struct RepoCell;

impl Cell for RepoCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "repo",
        version: "0.1.0-dev",
        title: "Repo Cell",
        description: "Inspection, fetch, and Tier 1 guarded fast-forward sync over tracked git repositories",
    };
}

/// Inspect status of all configured repositories.
pub struct StatusRepo;

impl Func for StatusRepo {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "status",
        title: "Repo Status",
        description: "Return HEAD metadata, dirtiness, and ahead/behind counts for tracked repositories",
    };
}

/// Fetch upstream refs for one or all configured repositories and return refreshed status.
pub struct FetchRepo;

impl Func for FetchRepo {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "fetch",
        title: "Fetch Repo",
        description: "Run git fetch for one or all tracked repositories and return refreshed status",
    };
}

/// Fast-forward a clean tracked repository on its configured branch via `moco-job`.
pub struct SyncFunc;

impl Func for SyncFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "sync",
        title: "Sync Repo",
        description: "Run guarded fast-forward-only git sync for a tracked repository via moco-job",
    };
}

/// Toggle runtime `auto_sync` state for one configured repository.
pub struct SetAutoSyncFunc;

impl Func for SetAutoSyncFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "set_auto_sync",
        title: "Set Auto Sync",
        description: "Enable or disable runtime auto-sync for a tracked repository",
    };
}
