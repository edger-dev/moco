//! Configuration for `moco-nix` with injectable paths for unit testing.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::path::{Path, PathBuf};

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
    /// Detect standard host paths for NixOS, Darwin, or Standalone Home Manager.
    pub fn detect() -> Self {
        let current_sys_path = Path::new("/run/current-system");
        let has_current_system = current_sys_path.symlink_metadata().is_ok();

        let platform = if cfg!(target_os = "macos") && has_current_system {
            Platform::Darwin
        } else if Path::new("/etc/NIXOS").exists() || has_current_system {
            Platform::NixOS
        } else {
            Platform::StandaloneHM
        };

        let (current_system, system_profiles_dir) = match platform {
            Platform::NixOS | Platform::Darwin => (
                Some(PathBuf::from("/run/current-system")),
                Some(PathBuf::from("/nix/var/nix/profiles")),
            ),
            Platform::StandaloneHM => (None, None),
        };

        let home_manager_profile = detect_home_manager_profile();

        Self {
            platform,
            current_system,
            system_profiles_dir,
            home_manager_profile,
            auto_update: false,
        }
    }
}

fn detect_home_manager_profile() -> Option<PathBuf> {
    let xdg_candidate = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .map(|state| state.join("nix/profiles/home-manager"));

    if let Some(ref path) = xdg_candidate
        && path.symlink_metadata().is_ok()
    {
        return Some(path.clone());
    }

    let per_user_candidate = std::env::var_os("USER")
        .filter(|v| !v.is_empty())
        .map(|user| {
            PathBuf::from("/nix/var/nix/profiles/per-user")
                .join(user)
                .join("home-manager")
        });

    if let Some(ref path) = per_user_candidate
        && path.symlink_metadata().is_ok()
    {
        return Some(path.clone());
    }

    xdg_candidate.or(per_user_candidate)
}
