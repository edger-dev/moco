//! Schema types for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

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
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub rollback_timeout_secs: Option<u64>,
}

/// Reply returned when a guarded `update` job is accepted and started via `moco-job`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct UpdateReply {
    pub job_id: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub confirm_token: Option<String>,
}

/// Public metadata for an armed Tier 2 rollback timer awaiting confirmation.
///
/// Deliberately excludes `confirm_token` so retained `fleet.<node>.nix` snapshots
/// never leak confirmation secrets.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PendingRollbackInfo {
    pub timer_unit: String,
    pub deadline_unix_secs: u64,
    pub require_external_confirm: bool,
    pub previous_system: String,
}

/// Request payload for `confirm`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ConfirmRequest {
    pub token: String,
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
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub pending_rollback: Option<PendingRollbackInfo>,
}
