//! moco-incus — host-side Incus container inspection and Tier 1 guarded mutations cell.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

pub mod config;
pub mod engine;
pub mod error;
pub mod parse;
pub mod schema;
pub mod wire;

pub use config::IncusConfig;
pub use engine::IncusEngine;
pub use error::IncusError;
pub use parse::parse_incus_list_json;
pub use schema::{
    ContainerGenInfo, ContainerKind, ContainerState, ContainerStatus, JobReply, SnapshotInfo,
};
pub use wire::{METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The incus cell: exposes host-side Incus container status and Tier 1 mutations
/// as moco functions.
pub struct IncusCell;

impl Cell for IncusCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "incus",
        version: "0.1.0-dev",
        title: "Incus Cell",
        description: "Inspection and Tier 1 snapshot/restore/update mutations for host-side Incus containers",
    };
}

/// Inspect host-side Incus containers.
pub struct StatusIncus;

impl Func for StatusIncus {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "status",
        title: "Incus Status",
        description: "Return status, IPs, kind, node correlation, and snapshots for Incus containers",
    };
}

/// Create a named snapshot of an Incus container via `moco-job`.
pub struct SnapshotFunc;

impl Func for SnapshotFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "snapshot",
        title: "Snapshot Container",
        description: "Create a snapshot of an Incus container via moco-job",
    };
}

/// Restore an Incus container from a named snapshot via `moco-job`.
pub struct RestoreFunc;

impl Func for RestoreFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "restore",
        title: "Restore Container",
        description: "Restore an Incus container from an existing snapshot via moco-job",
    };
}

/// Run a snapshot-guarded Incus container update with automatic rollback on failure via `moco-job`.
pub struct UpdateFunc;

impl Func for UpdateFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "update",
        title: "Update Container",
        description: "Snapshot, rebuild, health-check, and auto-rollback an Incus container via moco-job",
    };
}
