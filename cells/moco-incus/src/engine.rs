//! Engine stub for `moco-incus` (TDD pre-implementation scaffold).
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa

use crate::config::IncusConfig;
use crate::error::IncusError;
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
    pub fn status(&self) -> Result<Vec<ContainerStatus>, IncusError> {
        let _ = &self.config;
        Err(IncusError::Parse {
            detail: "not yet implemented".to_string(),
        })
    }
}
