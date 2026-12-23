//! moco-nix — fleet NixOS, Darwin, and Home Manager generation inspection and Tier 1 guarded updates.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

pub mod config;
pub mod engine;
pub mod error;
pub mod schema;
pub mod wire;

pub use config::{NixCommands, NixConfig};
pub use engine::NixEngine;
pub use error::NixError;
pub use schema::{
    ConfirmRequest, GenInfo, NixStatus, PendingRollbackInfo, Platform, UpdateReply, UpdateRequest,
    UpdateScope,
};
pub use wire::{ConfirmReply, METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The nix cell: exposes Nix generation status, Tier 1 guarded updates, and
/// runtime auto-update toggle as moco functions.
pub struct NixCell;

impl Cell for NixCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "nix",
        version: "0.1.0-dev",
        title: "Nix Cell",
        description: "Inspection and Tier 1 guarded updates for NixOS, Darwin, and Home Manager",
    };
}

/// Inspect active system and Home Manager Nix generations.
pub struct StatusNix;

impl Func for StatusNix {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "status",
        title: "Nix Status",
        description: "Read active Nix system and Home Manager generations from profile symlinks",
    };
}

/// Run a Tier 1 guarded build-before-switch Nix update via `moco-job`.
pub struct UpdateFunc;

impl Func for UpdateFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "update",
        title: "Update Nix",
        description: "Run build-before-switch NixOS, Darwin, or Home Manager update via moco-job",
    };
}

/// Confirm a pending Tier 2 rollback update, cancelling the rollback timer
/// and finalizing the bootloader.
pub struct ConfirmFunc;

impl Func for ConfirmFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "confirm",
        title: "Confirm Nix Update",
        description: "Cancel pending Tier 2 rollback timer and finalize bootloader",
    };
}

/// Toggle runtime `auto_update` state for this node's Nix cell.
pub struct SetAutoUpdateFunc;

impl Func for SetAutoUpdateFunc {
    const SPEC: &'static FuncSpec = &FuncSpec {
        name: "set_auto_update",
        title: "Set Auto Update",
        description: "Enable or disable runtime auto-update for the Nix cell",
    };
}
