//! moco-nix — read-only fleet NixOS, Darwin, and Home Manager generation cell.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

pub mod config;
pub mod engine;
pub mod schema;
pub mod wire;

pub use config::NixConfig;
pub use engine::NixEngine;
pub use schema::{GenInfo, NixStatus, Platform};
pub use wire::{METHODS, WireError, dispatch};

use moco_core::{Cell, CellSpec, Func, FuncSpec};

/// The nix cell: exposes read-only Nix generation status as a moco function.
pub struct NixCell;

impl Cell for NixCell {
    const SPEC: &'static CellSpec = &CellSpec {
        name: "nix",
        version: "0.1.0-dev",
        title: "Nix Cell",
        description: "Read-only inspection of NixOS, Darwin, and Home Manager generations",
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
