//! Error types for `moco-nix`.
//!
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc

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
        }
    }
}

impl std::error::Error for NixError {}
