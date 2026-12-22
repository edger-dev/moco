//! Schema types for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422

use facet::Facet;

/// Host Nix management platform.
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Platform {
    NixOS,
    Darwin,
    StandaloneHM,
}

/// Metadata describing one resolved Nix generation.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct GenInfo {
    pub generation: u64,
    pub label: String,
    pub store_path: String,
    #[facet(default)]
    pub activated_at: Option<u64>,
    #[facet(default)]
    pub rev: Option<String>,
}

/// Read-only snapshot of active Nix generations on a node.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct NixStatus {
    pub platform: Platform,
    #[facet(default)]
    pub system: Option<GenInfo>,
    #[facet(default)]
    pub home_manager: Option<GenInfo>,
    pub auto_update: bool,
    #[facet(default)]
    pub active_job_id: Option<String>,
}
