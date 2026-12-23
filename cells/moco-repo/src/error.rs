//! Error types for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132

use std::fmt;

/// Errors returned by [`crate::RepoEngine`].
#[derive(Debug)]
pub enum RepoError {
    /// A targeted operation named a repository not present in the configuration.
    UnknownRepo { name: String, known: Vec<String> },
    /// A mutating operation requires a `moco-job` registry, but none was attached.
    JobsUnavailable,
    /// A sync was refused because the working tree has uncommitted or untracked changes.
    DirtyWorkingTree { repo: String, path: String },
    /// A sync was refused because HEAD is detached or on a branch other than the configured branch.
    WrongBranch {
        repo: String,
        expected: String,
        actual: String,
    },
    /// A sync was refused because the target commit is not a fast-forward descendant of HEAD.
    NotFastForward { repo: String, target: String },
    /// A sync was refused because another sync job for this repository is still active.
    SyncInProgress { repo: String, active_job_id: String },
    /// A caller-supplied target ref/SHA was malformed or rejected.
    InvalidTarget {
        repo: String,
        target: String,
        reason: String,
    },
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
    /// Starting the mutation job in `moco-job` failed.
    Job(String),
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
            RepoError::JobsUnavailable => {
                write!(
                    f,
                    "sync requires a moco-job JobRegistry, but none is attached"
                )
            }
            RepoError::DirtyWorkingTree { repo, path } => {
                write!(
                    f,
                    "refusing to sync `{repo}` at {path}: working tree is dirty"
                )
            }
            RepoError::WrongBranch {
                repo,
                expected,
                actual,
            } => write!(
                f,
                "refusing to sync `{repo}`: expected branch `{expected}`, currently on `{actual}`"
            ),
            RepoError::NotFastForward { repo, target } => write!(
                f,
                "refusing to sync `{repo}`: `{target}` is not fast-forwardable from HEAD"
            ),
            RepoError::SyncInProgress {
                repo,
                active_job_id,
            } => write!(
                f,
                "refusing to sync `{repo}`: sync job `{active_job_id}` is already active"
            ),
            RepoError::InvalidTarget {
                repo,
                target,
                reason,
            } => write!(f, "invalid sync target `{target}` for `{repo}`: {reason}"),
            RepoError::GitFailed { repo, path, detail } => {
                write!(f, "git failed for `{repo}` at {path}: {detail}")
            }
            RepoError::Io { repo, path, source } => {
                write!(f, "failed to run git for `{repo}` at {path}: {source}")
            }
            RepoError::Job(detail) => write!(f, "moco-job failed to start sync job: {detail}"),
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
