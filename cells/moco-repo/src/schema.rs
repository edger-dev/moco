//! Schema types for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132

use facet::Facet;

/// Configuration for one tracked git repository.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RepoConfig {
    pub name: String,
    pub path: String,
    pub branch: String,
    pub auto_sync: bool,
}

/// Status snapshot for one tracked git repository.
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

/// Reply returned when a guarded `sync` job is accepted and started via `moco-job`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SyncReply {
    pub job_id: String,
}
