//! Error types for `moco-nix`.
//!
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use std::fmt;

use crate::schema::{Platform, UpdateScope};

/// Errors returned by [`crate::NixEngine`].
#[derive(Debug)]
pub enum NixError {
    /// A mutating operation requires a `moco-job` registry, but none was attached.
    JobsUnavailable,
    /// Another Nix update job is already active on this engine.
    UpdateInProgress { active_job_id: String },
    /// The configured flake repository has uncommitted or untracked changes.
    DirtyFlakeRepo { path: String },
    /// The flake repository HEAD does not match the requested `target_sha`.
    TargetShaMismatch { expected: String, actual: String },
    /// Inspecting the flake repository with `git` failed.
    FlakeGitFailed { path: String, detail: String },
    /// The requested update scope is not configured/supported for this platform.
    UnsupportedScope {
        platform: Platform,
        scope: UpdateScope,
    },
    /// Starting the mutation job in `moco-job` failed.
    Job(String),
    /// A previous Tier 2 update is still awaiting rollback confirmation.
    RollbackPending { timer_unit: String },
    /// A Tier 2 rollback timeout of 0 seconds is invalid.
    RollbackTimeoutInvalid { timeout_secs: u64 },
    /// Tier 2 rollback requires resolving the current system store path first.
    MissingPreviousSystem { path: String },
    /// `confirm` was invoked when no Tier 2 rollback confirmation is pending.
    NoPendingRollback,
    /// `confirm` was invoked with an invalid confirmation token.
    InvalidConfirmToken,
    /// `confirm` was invoked after the rollback timer deadline elapsed.
    ConfirmExpired { timer_unit: String },
    /// A confirmation finalization command (`cancel_rollback` or `boot`) failed.
    ConfirmCommandFailed { step: &'static str, detail: String },
}

impl fmt::Display for NixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NixError::JobsUnavailable => {
                write!(
                    f,
                    "update requires a moco-job JobRegistry, but none is attached"
                )
            }
            NixError::UpdateInProgress { active_job_id } => {
                write!(
                    f,
                    "refusing to start nix update: job `{active_job_id}` is already active"
                )
            }
            NixError::DirtyFlakeRepo { path } => {
                write!(
                    f,
                    "refusing to start nix update: flake repo at {path} has uncommitted changes"
                )
            }
            NixError::TargetShaMismatch { expected, actual } => write!(
                f,
                "refusing to start nix update: flake repo HEAD `{actual}` does not match target_sha `{expected}`"
            ),
            NixError::FlakeGitFailed { path, detail } => {
                write!(f, "failed to inspect flake repo at {path}: {detail}")
            }
            NixError::UnsupportedScope { platform, scope } => write!(
                f,
                "update scope `{scope:?}` is not supported on platform `{platform:?}`"
            ),
            NixError::Job(detail) => write!(f, "moco-job failed to start nix update: {detail}"),
            NixError::RollbackPending { timer_unit } => write!(
                f,
                "refusing to start nix update: rollback timer `{timer_unit}` is still awaiting confirmation"
            ),
            NixError::RollbackTimeoutInvalid { timeout_secs } => write!(
                f,
                "invalid rollback_timeout_secs `{timeout_secs}`: must be >= 1 second"
            ),
            NixError::MissingPreviousSystem { path } => write!(
                f,
                "tier 2 rollback requires resolving current system generation at `{path}`"
            ),
            NixError::NoPendingRollback => {
                write!(f, "no pending Tier 2 rollback awaiting confirmation")
            }
            NixError::InvalidConfirmToken => {
                write!(f, "invalid rollback confirmation token")
            }
            NixError::ConfirmExpired { timer_unit } => write!(
                f,
                "rollback confirmation for `{timer_unit}` expired before confirmation arrived"
            ),
            NixError::ConfirmCommandFailed { step, detail } => {
                write!(f, "rollback confirmation step `{step}` failed: {detail}")
            }
        }
    }
}

impl std::error::Error for NixError {}
