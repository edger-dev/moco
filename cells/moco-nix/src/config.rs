//! Configuration for `moco-nix` with injectable paths and command templates for unit testing.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! implements: 269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf@269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4
//! task: 95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d@95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::schema::Platform;

/// Injectable `build`, `switch`, and Tier 2 rollback command templates for [`crate::NixEngine`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NixCommands {
    pub system_build: Vec<String>,
    pub system_switch: Vec<String>,
    pub home_manager_build: Vec<String>,
    pub home_manager_switch: Vec<String>,
    /// Tier 2 activation command leaving bootloader untouched (NixOS default: `nixos-rebuild test`).
    pub test_cmd: Vec<String>,
    /// Tier 2 finalization command updating bootloader after confirmation (NixOS default: `nixos-rebuild boot`).
    pub boot_cmd: Vec<String>,
    /// Tier 2 out-of-cgroup rollback timer arming command.
    /// Supports `{timer_unit}`, `{timeout_secs}`, and `{previous_system}` placeholders.
    pub arm_rollback_cmd: Vec<String>,
    /// Tier 2 rollback timer cancellation command.
    /// Supports `{timer_unit}` placeholder.
    pub cancel_rollback_cmd: Vec<String>,
}

impl NixCommands {
    /// Sensible default build/switch/rollback commands for `platform` and optional `flake_repo`.
    pub fn defaults_for(platform: Platform, flake_repo: Option<&Path>) -> Self {
        Self::defaults_for_with_elevation(platform, flake_repo, false)
    }

    /// Sensible default build/switch/rollback commands with optional targeted `sudo -n` elevation.
    ///
    /// When `elevate` is true, prefixes only privileged system activation and rollback
    /// commands (`system_switch`, `test_cmd`, `boot_cmd`, `arm_rollback_cmd`,
    /// `cancel_rollback_cmd`) with `sudo -n`. Build and Home Manager commands always
    /// remain unprivileged.
    pub fn defaults_for_with_elevation(
        platform: Platform,
        flake_repo: Option<&Path>,
        elevate: bool,
    ) -> Self {
        let flake_arg = flake_repo.map(|p| p.to_string_lossy().into_owned());
        let with_flake = |base: &[&str]| -> Vec<String> {
            let mut cmd: Vec<String> = base.iter().map(|s| (*s).to_string()).collect();
            if let Some(ref flake) = flake_arg {
                cmd.push("--flake".to_string());
                cmd.push(flake.clone());
            }
            cmd
        };
        let maybe_sudo = |mut cmd: Vec<String>| -> Vec<String> {
            if elevate && !cmd.is_empty() {
                let mut prefixed = Vec::with_capacity(cmd.len() + 2);
                prefixed.push("sudo".to_string());
                prefixed.push("-n".to_string());
                prefixed.append(&mut cmd);
                prefixed
            } else {
                cmd
            }
        };

        let (
            system_build,
            system_switch,
            test_cmd,
            boot_cmd,
            arm_rollback_cmd,
            cancel_rollback_cmd,
        ) = match platform {
            Platform::NixOS => (
                with_flake(&["nixos-rebuild", "build"]),
                maybe_sudo(with_flake(&["nixos-rebuild", "switch"])),
                maybe_sudo(with_flake(&["nixos-rebuild", "test"])),
                maybe_sudo(with_flake(&["nixos-rebuild", "boot"])),
                maybe_sudo(vec![
                    "systemd-run".to_string(),
                    "--unit".to_string(),
                    "{timer_unit}".to_string(),
                    "--on-active={timeout_secs}s".to_string(),
                    "{previous_system}/bin/switch-to-configuration".to_string(),
                    "switch".to_string(),
                ]),
                maybe_sudo(vec![
                    "systemctl".to_string(),
                    "stop".to_string(),
                    "{timer_unit}".to_string(),
                ]),
            ),
            Platform::Darwin => (
                with_flake(&["darwin-rebuild", "build"]),
                maybe_sudo(with_flake(&["darwin-rebuild", "switch"])),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
            Platform::StandaloneHM => (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
        };

        Self {
            system_build,
            system_switch,
            home_manager_build: with_flake(&["home-manager", "build"]),
            home_manager_switch: with_flake(&["home-manager", "switch"]),
            test_cmd,
            boot_cmd,
            arm_rollback_cmd,
            cancel_rollback_cmd,
        }
    }
}

/// Injectable filesystem paths, command templates, and flags for [`crate::NixEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NixConfig {
    pub platform: Platform,
    pub current_system: Option<PathBuf>,
    pub system_profiles_dir: Option<PathBuf>,
    pub home_manager_profile: Option<PathBuf>,
    pub auto_update: bool,
    pub flake_repo: Option<PathBuf>,
    pub proxy_env: BTreeMap<String, String>,
    pub commands: Option<NixCommands>,
    pub require_external_confirm: bool,
    pub default_rollback_timeout_secs: Option<u64>,
    /// Elevate privileged system activation/rollback commands with `sudo -n`.
    /// `None` auto-detects `geteuid() != 0` on Unix (`false` on non-Unix).
    pub use_sudo: Option<bool>,
}

impl Default for NixConfig {
    fn default() -> Self {
        Self {
            platform: Platform::StandaloneHM,
            current_system: None,
            system_profiles_dir: None,
            home_manager_profile: None,
            auto_update: false,
            flake_repo: None,
            proxy_env: BTreeMap::new(),
            commands: None,
            require_external_confirm: false,
            default_rollback_timeout_secs: None,
            use_sudo: None,
        }
    }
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
            flake_repo: None,
            proxy_env: BTreeMap::new(),
            commands: None,
            require_external_confirm: false,
            default_rollback_timeout_secs: None,
            use_sudo: None,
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

#[cfg(unix)]
#[allow(unsafe_code, reason = "POSIX geteuid(2) has no safe stdlib wrapper")]
pub(crate) fn current_euid_is_non_root() -> bool {
    // SAFETY: geteuid(2) is always safe to call and cannot fail.
    unsafe { libc::geteuid() != 0 }
}

#[cfg(not(unix))]
pub(crate) fn current_euid_is_non_root() -> bool {
    false
}
