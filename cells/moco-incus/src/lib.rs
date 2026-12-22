//! moco-incus — read-only host-side Incus container inspection cell.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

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
    ContainerGenInfo, ContainerKind, ContainerState, ContainerStatus, SnapshotInfo,
};
pub use wire::{METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The incus cell: exposes read-only host-side Incus container status as a moco function.
pub struct IncusCell;

impl Cell for IncusCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "incus",
        version: "0.1.0-dev",
        title: "Incus Cell",
        description: "Read-only inspection of host-side Incus containers",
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
