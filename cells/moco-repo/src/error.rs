//! Error types for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87

use std::fmt;

/// Errors returned by [`crate::RepoEngine`].
#[derive(Debug)]
pub enum RepoError {
    /// A targeted operation named a repository not present in the configuration.
    UnknownRepo { name: String, known: Vec<String> },
    /// A `git` subprocess exited with a non-zero status.
    GitFailed {
        repo: String,
        path: String,
        detail: String,
    },
    /// Spawning or interacting with `git` failed at the OS level.
    Io {
        repo: String,
        path: String,
        source: std::io::Error,
    },
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RepoError::UnknownRepo { name, known } => {
                if known.is_empty() {
                    write!(
                        f,
                        "unknown repository `{name}` (no repositories configured)"
                    )
                } else {
                    write!(
                        f,
                        "unknown repository `{name}` (configured: {})",
                        known.join(", ")
                    )
                }
            }
            RepoError::GitFailed { repo, path, detail } => {
                write!(f, "git failed for `{repo}` at {path}: {detail}")
            }
            RepoError::Io { repo, path, source } => {
                write!(f, "failed to run git for `{repo}` at {path}: {source}")
            }
        }
    }
}

impl std::error::Error for RepoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RepoError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
