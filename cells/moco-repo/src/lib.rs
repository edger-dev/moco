//! moco-repo — read-only fleet git inspection and fetch cell.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

pub mod engine;
pub mod error;
pub mod schema;
pub mod wire;

pub use engine::RepoEngine;
pub use error::RepoError;
pub use schema::{RepoConfig, RepoStatus};
pub use wire::{METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The repo cell: exposes read-only git repository status and fetch as moco functions.
pub struct RepoCell;

impl Cell for RepoCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "repo",
        version: "0.1.0-dev",
        title: "Repo Cell",
        description: "Read-only inspection and fetch over tracked git repositories",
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
