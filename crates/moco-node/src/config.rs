//! Styx configuration file and environment loading for `moco-node`.
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! implements: 269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf@269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf
//! task: 95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d@95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use facet::Facet;
use hub_protocol::LinkLabel;
use moco_incus::IncusConfig;
use moco_nix::{NixConfig, Platform};
use moco_repo::RepoConfig;
use node::HubEndpoint;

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
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub flake_repo: Option<String>,
    #[facet(default)]
    pub auto_update: bool,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub require_external_confirm: Option<bool>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub rollback_timeout_secs: Option<u64>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub use_sudo: Option<bool>,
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
    #[facet(default = true)]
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
    pub proxy_env: BTreeMap<String, String>,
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
    pub proxy_env: BTreeMap<String, String>,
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

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::FileRead { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl DaemonConfig {
    /// Load configuration from `MOCO_NODE_CONFIG` (if set) and environment variables.
    pub fn load_with_env(env: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let nonempty = |key: &str| env(key).filter(|v| !v.trim().is_empty());

        let file = match nonempty("MOCO_NODE_CONFIG") {
            Some(path) => {
                let raw =
                    std::fs::read_to_string(&path).map_err(|source| ConfigError::FileRead {
                        path: path.clone(),
                        source,
                    })?;
                facet_styx::from_str::<FileConfig>(&raw).map_err(|err| ConfigError::FileParse {
                    path,
                    detail: err.to_string(),
                })?
            }
            None => FileConfig::default(),
        };

        let node_id = nonempty("NODE_ID")
            .or(file.node_id)
            .unwrap_or_else(hostname_fallback);
        if node_id.trim().is_empty() {
            return Err(ConfigError::InvalidValue {
                field: "node_id".into(),
                detail: "must be non-empty".into(),
            });
        }

        let link = nonempty("NODE_LINK")
            .or(file.link)
            .unwrap_or_else(|| LinkLabel::STABLE.to_string());

        let hub_addr = nonempty("HUB_ADDR")
            .or(file.hub_addr)
            .ok_or(ConfigError::MissingHub)?;
        HubEndpoint(hub_addr.clone())
            .dial_target()
            .map_err(|err| ConfigError::InvalidValue {
                field: "hub_addr".into(),
                detail: err.to_string(),
            })?;

        let auth_token = nonempty("HUB_AUTH_TOKEN").or(file.auth_token);
        let private_key_file = nonempty("HUB_PRIVATE_KEY_FILE")
            .or(file.private_key_file)
            .map(PathBuf::from);

        let status_interval_secs = match nonempty("MOCO_STATUS_INTERVAL_SECS") {
            Some(raw) => {
                let secs = raw.parse::<u64>().map_err(|err| ConfigError::InvalidEnv {
                    var: "MOCO_STATUS_INTERVAL_SECS".into(),
                    detail: format!("expected positive integer seconds, got `{raw}`: {err}"),
                })?;
                if secs == 0 {
                    return Err(ConfigError::InvalidEnv {
                        var: "MOCO_STATUS_INTERVAL_SECS".into(),
                        detail: "must be >= 1 second".into(),
                    });
                }
                secs
            }
            None => match file.status_interval_secs {
                Some(0) => {
                    return Err(ConfigError::InvalidValue {
                        field: "status_interval_secs".into(),
                        detail: "must be >= 1 second".into(),
                    });
                }
                Some(secs) => secs,
                None => DEFAULT_STATUS_INTERVAL_SECS,
            },
        };

        let proxy_env = file.proxy_env;

        let repos: Vec<RepoConfig> = file
            .repos
            .into_iter()
            .map(|r| RepoConfig {
                name: r.name,
                path: r.path,
                branch: r.branch,
                auto_sync: r.auto_sync,
            })
            .collect();

        let nix = match file.nix {
            None => {
                let mut resolved = NixConfig::detect();
                resolved.proxy_env = proxy_env.clone();
                Some(resolved)
            }
            Some(n) if !n.enabled => None,
            Some(n) => {
                let mut resolved = NixConfig::detect();
                if let Some(ref plat) = n.platform {
                    resolved.platform = parse_platform(plat)?;
                }
                if let Some(cs) = n.current_system {
                    resolved.current_system = Some(PathBuf::from(cs));
                }
                if let Some(spd) = n.system_profiles_dir {
                    resolved.system_profiles_dir = Some(PathBuf::from(spd));
                }
                if let Some(hm) = n.home_manager_profile {
                    resolved.home_manager_profile = Some(PathBuf::from(hm));
                }
                if let Some(flake) = n.flake_repo {
                    let resolved_flake = repos
                        .iter()
                        .find(|r| r.name == flake)
                        .map(|r| PathBuf::from(&r.path))
                        .unwrap_or_else(|| PathBuf::from(flake));
                    resolved.flake_repo = Some(resolved_flake);
                }
                resolved.auto_update = n.auto_update;
                resolved.use_sudo = n.use_sudo;
                if let Some(require_external_confirm) = n.require_external_confirm {
                    resolved.require_external_confirm = require_external_confirm;
                }
                if let Some(secs) = n.rollback_timeout_secs {
                    if secs == 0 {
                        return Err(ConfigError::InvalidValue {
                            field: "nix.rollback_timeout_secs".into(),
                            detail: "must be >= 1 second".into(),
                        });
                    }
                    resolved.default_rollback_timeout_secs = Some(secs);
                }
                resolved.proxy_env = proxy_env.clone();
                Some(resolved)
            }
        };

        let incus = match file.incus {
            Some(i) if i.enabled => Some(IncusConfig {
                self_node_ids: i.self_node_ids,
                incus_bin: i.incus_bin.map(PathBuf::from),
                proxy_env: proxy_env.clone(),
                ..Default::default()
            }),
            _ => None,
        };

        let job = file.job.filter(|j| j.enabled).map(|mut j| {
            if j.state_dir.is_none() {
                j.state_dir = default_job_state_dir(&env).map(|p| p.to_string_lossy().into_owned());
            }
            j
        });

        Ok(Self {
            node_id,
            link,
            hub_addr,
            auth_token,
            private_key_file,
            status_interval: Duration::from_secs(status_interval_secs),
            proxy_env,
            repos,
            nix,
            incus,
            job,
        })
    }
}

fn parse_platform(raw: &str) -> Result<Platform, ConfigError> {
    match raw.to_ascii_lowercase().as_str() {
        "nixos" => Ok(Platform::NixOS),
        "darwin" => Ok(Platform::Darwin),
        "standalone_hm" | "standalone-hm" | "standalonehm" => Ok(Platform::StandaloneHM),
        other => Err(ConfigError::InvalidValue {
            field: "nix.platform".into(),
            detail: format!(
                "unsupported platform `{other}` (expected `nixos`, `darwin`, or `standalone_hm`)"
            ),
        }),
    }
}

fn hostname_fallback() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "moco-node".to_string())
}

fn default_job_state_dir(env: &impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    env("XDG_STATE_HOME")
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env("HOME")
                .filter(|v| !v.trim().is_empty())
                .map(|h| PathBuf::from(h).join(".local/state"))
        })
        .map(|state| state.join("moco-node").join("jobs"))
}
