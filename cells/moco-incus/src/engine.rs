//! Live CLI inspection engine for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;

use crate::config::IncusConfig;
use crate::error::IncusError;
use crate::parse::parse_incus_list_json;
use crate::schema::ContainerStatus;

/// Read-only Incus host inspection engine.
#[derive(Debug, Clone)]
pub struct IncusEngine {
    config: IncusConfig,
}

impl IncusEngine {
    /// Create a new engine from `config`.
    pub fn new(config: IncusConfig) -> Self {
        Self { config }
    }

    /// Engine configuration.
    pub fn config(&self) -> &IncusConfig {
        &self.config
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
