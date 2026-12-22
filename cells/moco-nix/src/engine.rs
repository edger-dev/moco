//! Engine stub for `moco-nix` (TDD pre-implementation scaffold).
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422

use crate::config::NixConfig;
use crate::schema::NixStatus;

/// Pure-Rust Nix profile symlink inspection engine.
#[derive(Debug, Clone)]
pub struct NixEngine {
    config: NixConfig,
}

impl NixEngine {
    /// Create a new engine from `config`.
    pub fn new(config: NixConfig) -> Self {
        Self { config }
    }

    /// Configured paths and flags.
    pub fn config(&self) -> &NixConfig {
        &self.config
    }

    /// Inspect active system and Home Manager generations directly from symlinks.
    pub fn status(&self) -> NixStatus {
        NixStatus {
            platform: self.config.platform,
            system: None,
            home_manager: None,
            auto_update: self.config.auto_update,
            active_job_id: None,
        }
    }
}
