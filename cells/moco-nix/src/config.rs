//! Configuration for `moco-nix` with injectable paths for unit testing.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422

use std::path::PathBuf;

use crate::schema::Platform;

/// Injectable filesystem paths and flags for [`crate::NixEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixConfig {
    pub platform: Platform,
    pub current_system: Option<PathBuf>,
    pub system_profiles_dir: Option<PathBuf>,
    pub home_manager_profile: Option<PathBuf>,
    pub auto_update: bool,
}

impl NixConfig {
    /// Detect standard host paths for the current machine.
    pub fn detect() -> Self {
        Self {
            platform: Platform::StandaloneHM,
            current_system: None,
            system_profiles_dir: None,
            home_manager_profile: None,
            auto_update: false,
        }
    }
}
