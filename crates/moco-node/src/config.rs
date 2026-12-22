//! Configuration loading stub for `moco-node` (TDD pre-implementation scaffold).
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use facet::Facet;
use moco_incus::IncusConfig;
use moco_nix::NixConfig;
use moco_repo::RepoConfig;

/// Default interval between periodic retained status snapshots.
pub const DEFAULT_STATUS_INTERVAL_SECS: u64 = 30;

/// One repository entry in a `moco-node` Styx config file.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RepoFileConfig {
    pub name: String,
    pub path: String,
    #[facet(default = default_branch())]
    pub branch: String,
    #[facet(default)]
    pub auto_sync: bool,
}

fn default_branch() -> String {
    "main".to_string()
}

/// Optional `nix` section in a `moco-node` Styx config file.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct NixFileConfig {
    #[facet(default = true)]
    pub enabled: bool,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub platform: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub current_system: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub system_profiles_dir: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub home_manager_profile: Option<String>,
    #[facet(default)]
    pub auto_update: bool,
}

/// Optional `incus` section in a `moco-node` Styx config file.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct IncusFileConfig {
    #[facet(default = true)]
    pub enabled: bool,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub incus_bin: Option<String>,
    #[facet(default)]
    pub self_node_ids: BTreeMap<String, String>,
}

/// Optional `job` section in a `moco-node` Styx config file.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct JobFileConfig {
    #[facet(default)]
    pub enabled: bool,
    #[facet(default = default_job_connector_id())]
    pub connector_id: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub state_dir: Option<String>,
}

fn default_job_connector_id() -> String {
    "jobs-0".to_string()
}

/// Root Styx config file schema (`MOCO_NODE_CONFIG`).
#[derive(Facet, Debug, Clone, Default, PartialEq, Eq)]
pub struct FileConfig {
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub node_id: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub link: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub hub_addr: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub auth_token: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub private_key_file: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub status_interval_secs: Option<u64>,
    #[facet(default)]
    pub repos: Vec<RepoFileConfig>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub nix: Option<NixFileConfig>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub incus: Option<IncusFileConfig>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub job: Option<JobFileConfig>,
}

/// Resolved runtime configuration for `moco-node`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonConfig {
    pub node_id: String,
    pub link: String,
    pub hub_addr: String,
    pub auth_token: Option<String>,
    pub private_key_file: Option<PathBuf>,
    pub status_interval: Duration,
    pub repos: Vec<RepoConfig>,
    pub nix: Option<NixConfig>,
    pub incus: Option<IncusConfig>,
    pub job: Option<JobFileConfig>,
}

/// Why `moco-node` configuration could not be loaded.
#[derive(Debug)]
pub enum ConfigError {
    MissingHub,
    FileRead {
        path: String,
        source: std::io::Error,
    },
    FileParse {
        path: String,
        detail: String,
    },
    InvalidEnv {
        var: String,
        detail: String,
    },
    InvalidValue {
        field: String,
        detail: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::MissingHub => write!(
                f,
                "no hub address configured (set HUB_ADDR or hub_addr in MOCO_NODE_CONFIG)"
            ),
            ConfigError::FileRead { path, source } => {
                write!(f, "failed to read config file {path}: {source}")
            }
            ConfigError::FileParse { path, detail } => {
                write!(f, "failed to parse Styx config file {path}: {detail}")
            }
            ConfigError::InvalidEnv { var, detail } => {
                write!(f, "invalid environment variable {var}: {detail}")
            }
            ConfigError::InvalidValue { field, detail } => {
                write!(f, "invalid configuration field `{field}`: {detail}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl DaemonConfig {
    /// Load configuration from `MOCO_NODE_CONFIG` (if set) and environment variables.
    pub fn load_with_env(_env: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        Err(ConfigError::MissingHub)
    }
}
