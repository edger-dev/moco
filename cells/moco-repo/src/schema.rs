//! Schema types for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87

use facet::Facet;

/// Configuration for one tracked git repository.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RepoConfig {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub auto_sync: bool,
}

/// Read-only status snapshot for one tracked git repository.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RepoStatus {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub head_sha: String,
    pub head_subject: String,
    pub head_ts: i64,
    pub dirty: bool,
    pub ahead: u64,
    pub behind: u64,
    pub auto_sync: bool,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub last_error: Option<String>,
}
