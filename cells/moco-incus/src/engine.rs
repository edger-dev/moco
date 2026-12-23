//! Live CLI inspection engine for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use moco_job::JobRegistry;

use crate::config::IncusConfig;
use crate::error::IncusError;
use crate::parse::parse_incus_list_json;
use crate::schema::{ContainerStatus, JobReply};

/// Incus host inspection and Tier 1 guarded container mutation engine.
#[derive(Clone)]
pub struct IncusEngine {
    config: IncusConfig,
    jobs: Option<Arc<JobRegistry>>,
}

impl std::fmt::Debug for IncusEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IncusEngine")
            .field("config", &self.config)
            .field("has_jobs", &self.jobs.is_some())
            .finish()
    }
}

impl IncusEngine {
    /// Create a new engine from `config`.
    pub fn new(config: IncusConfig) -> Self {
        Self { config, jobs: None }
    }

    /// Attach a shared [`JobRegistry`] used to execute container mutations.
    pub fn with_jobs(mut self, jobs: Arc<JobRegistry>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Attached [`JobRegistry`], if any.
    pub fn jobs(&self) -> Option<&Arc<JobRegistry>> {
        self.jobs.as_ref()
    }

    /// Engine configuration.
    pub fn config(&self) -> &IncusConfig {
        &self.config
    }

    /// Create a container snapshot via `moco-job`.
    pub fn snapshot(&self, _name: &str, _label: &str) -> Result<JobReply, IncusError> {
        Err(IncusError::Job("snapshot not yet implemented".into()))
    }

    /// Restore a container from a snapshot via `moco-job`.
    pub fn restore(&self, _name: &str, _snapshot: &str) -> Result<JobReply, IncusError> {
        Err(IncusError::Job("restore not yet implemented".into()))
    }

    /// Snapshot, rebuild, health-check, and auto-rollback a container via `moco-job`.
    pub fn update(&self, _name: &str, _target_sha: Option<&str>) -> Result<JobReply, IncusError> {
        Err(IncusError::Job("update not yet implemented".into()))
    }

    /// Invoke `incus list --format json` and parse container statuses.
    ///
    /// Returns [`IncusError::BinaryNotFound`] gracefully when the `incus`
    /// binary is absent on the host.
    pub fn status(&self) -> Result<Vec<ContainerStatus>, IncusError> {
        let bin = self
            .config
            .incus_bin
            .as_deref()
            .unwrap_or_else(|| Path::new("incus"));
        let bin_display = bin.to_string_lossy().into_owned();

        let output = Command::new(bin)
            .args(["list", "--format", "json"])
            .output()
            .map_err(|source| {
                if source.kind() == ErrorKind::NotFound {
                    IncusError::BinaryNotFound {
                        bin: bin_display.clone(),
                    }
                } else {
                    IncusError::Io {
                        bin: bin_display.clone(),
                        source,
                    }
                }
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(IncusError::CommandFailed {
                bin: bin_display,
                status: output.status.code(),
                stderr,
            });
        }

        let stdout = String::from_utf8(output.stdout).map_err(|e| IncusError::Parse {
            detail: format!("non-UTF-8 output from `{bin_display}`: {e}"),
        })?;

        parse_incus_list_json(&stdout, &self.config.self_node_ids)
    }
}
