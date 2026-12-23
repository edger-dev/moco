//! Error types for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c

use std::fmt;

/// Errors returned by [`crate::parse_incus_list_json`] and [`crate::IncusEngine`].
#[derive(Debug)]
pub enum IncusError {
    /// The configured `incus` binary could not be found.
    BinaryNotFound { bin: String },
    /// The `incus` CLI exited with a non-zero status.
    CommandFailed {
        bin: String,
        status: Option<i32>,
        stderr: String,
    },
    /// Spawning or communicating with `incus` failed at the OS level.
    Io { bin: String, source: std::io::Error },
    /// The JSON payload could not be parsed as `incus list --format json` output.
    Parse { detail: String },
    /// A mutating operation requires a `moco-job` registry, but none was attached.
    JobsUnavailable,
    /// A container name, snapshot label, or target identifier failed strict validation.
    InvalidName { kind: &'static str, value: String },
    /// Another mutation job for this container is already active.
    OperationInProgress {
        container: String,
        active_job_id: String,
    },
    /// Starting the mutation job in `moco-job` failed.
    Job(String),
}

impl fmt::Display for IncusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IncusError::BinaryNotFound { bin } => {
                write!(f, "incus binary `{bin}` was not found")
            }
            IncusError::CommandFailed {
                bin,
                status,
                stderr,
            } => write!(
                f,
                "`{bin} list --format json` failed (exit {:?}): {stderr}",
                status
            ),
            IncusError::Io { bin, source } => {
                write!(f, "failed to invoke `{bin}`: {source}")
            }
            IncusError::Parse { detail } => {
                write!(f, "could not parse incus container list JSON: {detail}")
            }
            IncusError::JobsUnavailable => {
                write!(
                    f,
                    "incus mutations require a moco-job JobRegistry, but none is attached"
                )
            }
            IncusError::InvalidName { kind, value } => write!(
                f,
                "invalid incus {kind} `{value}`: must be non-empty ASCII alphanumeric, '-', '_', or '.' (not starting with '-' or '.')"
            ),
            IncusError::OperationInProgress {
                container,
                active_job_id,
            } => write!(
                f,
                "refusing incus mutation on `{container}`: job `{active_job_id}` is already active"
            ),
            IncusError::Job(detail) => write!(f, "moco-job failed to start incus job: {detail}"),
        }
    }
}

impl std::error::Error for IncusError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            IncusError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
