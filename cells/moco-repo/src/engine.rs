//! Engine stub for `moco-repo` (TDD pre-implementation scaffold).
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87

use crate::error::RepoError;
use crate::schema::{RepoConfig, RepoStatus};

/// Read-only git status and fetch engine over a configured list of repositories.
#[derive(Debug, Clone)]
pub struct RepoEngine {
    repos: Vec<RepoConfig>,
}

impl RepoEngine {
    /// Create a new engine tracking `repos`.
    pub fn new(repos: Vec<RepoConfig>) -> Self {
        Self { repos }
    }

    /// Configured repositories.
    pub fn repos(&self) -> &[RepoConfig] {
        &self.repos
    }

    /// Inspect all configured repositories.
    pub fn status(&self) -> Vec<RepoStatus> {
        let _ = &self.repos;
        Vec::new()
    }

    /// Fetch one named repository (or all repositories when `name` is `None`) and
    /// return refreshed status entries.
    pub fn fetch(&self, name: Option<&str>) -> Result<Vec<RepoStatus>, RepoError> {
        Err(RepoError::GitFailed {
            repo: name.unwrap_or("*").to_string(),
            path: String::new(),
            detail: "not yet implemented".to_string(),
        })
    }
}
