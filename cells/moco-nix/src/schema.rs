//! Schema types for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc

use facet::Facet;

/// Host Nix management platform.
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Platform {
    NixOS,
    Darwin,
    StandaloneHM,
}

/// Which Nix profile(s) a Tier 1 update targets.
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum UpdateScope {
    System,
    HomeManager,
    Both,
}

/// Request payload for `update`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct UpdateRequest {
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub target_sha: Option<String>,
    pub scope: UpdateScope,
    #[facet(default)]
    pub dry_build_only: bool,
}

/// Reply returned when a guarded `update` job is accepted and started via `moco-job`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct UpdateReply {
    pub job_id: String,
}

/// Metadata describing one resolved Nix generation.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct GenInfo {
    pub generation: u64,
    pub label: String,
    pub store_path: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub activated_at: Option<u64>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub rev: Option<String>,
}

/// Snapshot of active Nix generations and update state on a node.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct NixStatus {
    pub platform: Platform,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub system: Option<GenInfo>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub home_manager: Option<GenInfo>,
    pub auto_update: bool,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub active_job_id: Option<String>,
}
