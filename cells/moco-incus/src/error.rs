//! Error types for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa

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
