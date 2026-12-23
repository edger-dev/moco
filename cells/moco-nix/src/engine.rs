//! Pure-Rust Nix profile symlink inspection engine for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use moco_job::JobRegistry;

use crate::config::NixConfig;
use crate::error::NixError;
use crate::schema::{GenInfo, NixStatus, UpdateReply, UpdateRequest};

const MAX_SYMLINK_DEPTH: usize = 16;

/// Nix profile symlink inspection and Tier 1 guarded update engine.
#[derive(Clone)]
pub struct NixEngine {
    config: NixConfig,
    jobs: Option<Arc<JobRegistry>>,
}

impl std::fmt::Debug for NixEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NixEngine")
            .field("config", &self.config)
            .field("has_jobs", &self.jobs.is_some())
            .finish()
    }
}

impl NixEngine {
    /// Create a new engine from `config`.
    pub fn new(config: NixConfig) -> Self {
        Self { config, jobs: None }
    }

    /// Attach a shared [`JobRegistry`] used to execute guarded `update` mutations.
    pub fn with_jobs(mut self, jobs: Arc<JobRegistry>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Attached [`JobRegistry`], if any.
    pub fn jobs(&self) -> Option<&Arc<JobRegistry>> {
        self.jobs.as_ref()
    }

    /// Configured paths and flags.
    pub fn config(&self) -> &NixConfig {
        &self.config
    }

    /// Run a guarded Tier 1 Nix update via `moco-job`.
    pub fn update(&self, _req: UpdateRequest) -> Result<UpdateReply, NixError> {
        Err(NixError::Job("update not yet implemented".into()))
    }

    /// Toggle runtime `auto_update` and return refreshed [`NixStatus`].
    pub fn set_auto_update(&self, _enabled: bool) -> NixStatus {
        self.status()
    }

    /// Inspect active system and Home Manager generations directly from profile
    /// symlinks and symlink mtimes without invoking external Nix CLIs.
    pub fn status(&self) -> NixStatus {
        let system = resolve_system(
            self.config.current_system.as_deref(),
            self.config.system_profiles_dir.as_deref(),
        );
        let home_manager = self
            .config
            .home_manager_profile
            .as_deref()
            .and_then(|p| resolve_profile_symlink(p, "home-manager"));

        NixStatus {
            platform: self.config.platform,
            system,
            home_manager,
            auto_update: self.config.auto_update,
            active_job_id: None,
        }
    }
}

fn resolve_system(current_system: Option<&Path>, profiles_dir: Option<&Path>) -> Option<GenInfo> {
    if let Some(current) = current_system
        && let Some((store_path, _hops)) = follow_symlinks(current)
    {
        let store_str = store_path.to_string_lossy().into_owned();
        let (generation, matched_link) = profiles_dir
            .and_then(|dir| find_matching_generation(dir, "system", &store_path))
            .map(|(gen_num, link)| (gen_num, Some(link)))
            .unwrap_or((0, None));

        let activated_at = matched_link
            .as_deref()
            .and_then(symlink_mtime_secs)
            .or_else(|| symlink_mtime_secs(current));

        let label = label_from_store_path(&store_str);
        let rev = extract_rev(&label, &store_path);

        return Some(GenInfo {
            generation,
            label,
            store_path: store_str,
            activated_at,
            rev,
        });
    }

    // Fallback: resolve `<system_profiles_dir>/system` directly when `current_system`
    // is absent.
    let dir = profiles_dir?;
    resolve_profile_symlink(&dir.join("system"), "system")
}

fn resolve_profile_symlink(profile_path: &Path, prefix: &str) -> Option<GenInfo> {
    let (store_path, hops) = follow_symlinks(profile_path)?;
    let store_str = store_path.to_string_lossy().into_owned();

    let mut generation = 0u64;
    let mut gen_link: Option<&Path> = None;
    for hop in &hops {
        if let Some(name) = hop.file_name().and_then(|n| n.to_str())
            && let Some(num) = parse_generation_link_name(name, prefix)
        {
            generation = num;
            gen_link = Some(hop.as_path());
        }
    }

    let activated_at = gen_link
        .and_then(symlink_mtime_secs)
        .or_else(|| symlink_mtime_secs(profile_path));

    let label = label_from_store_path(&store_str);
    let rev = extract_rev(&label, &store_path);

    Some(GenInfo {
        generation,
        label,
        store_path: store_str,
        activated_at,
        rev,
    })
}

/// Follow symlink hops without requiring the final target to exist on disk.
/// Returns `(final_target, visited_paths)` if `start` is a readable symlink.
fn follow_symlinks(start: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    let mut current = start.to_path_buf();
    let mut hops = Vec::new();

    for _ in 0..MAX_SYMLINK_DEPTH {
        let Ok(target) = fs::read_link(&current) else {
            break;
        };
        hops.push(current.clone());
        current = if target.is_absolute() {
            target
        } else if let Some(parent) = current.parent() {
            parent.join(target)
        } else {
            target
        };
    }

    if hops.is_empty() {
        return None;
    }

    hops.push(current.clone());
    Some((current, hops))
}

fn find_matching_generation(
    profiles_dir: &Path,
    prefix: &str,
    target_store_path: &Path,
) -> Option<(u64, PathBuf)> {
    let entries = fs::read_dir(profiles_dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(gen_num) = parse_generation_link_name(name, prefix) else {
            continue;
        };
        let Some((resolved, _)) = follow_symlinks(&path) else {
            continue;
        };
        if resolved == target_store_path && best.as_ref().is_none_or(|(prev, _)| gen_num > *prev) {
            best = Some((gen_num, path));
        }
    }

    best
}

fn parse_generation_link_name(name: &str, prefix: &str) -> Option<u64> {
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    let digits = rest.strip_suffix("-link")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()
}

fn symlink_mtime_secs(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn label_from_store_path(store_path: &str) -> String {
    let basename = Path::new(store_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(store_path);

    let bytes = basename.as_bytes();
    if bytes.len() > 33 && bytes[32] == b'-' && bytes[..32].iter().all(u8::is_ascii_alphanumeric) {
        basename[33..].to_string()
    } else {
        basename.to_string()
    }
}

fn extract_rev(label: &str, store_path: &Path) -> Option<String> {
    if let Ok(version) = fs::read_to_string(store_path.join("nixos-version"))
        && let Some(rev) = trailing_hex_rev(version.trim())
    {
        return Some(rev);
    }
    trailing_hex_rev(label)
}

fn trailing_hex_rev(text: &str) -> Option<String> {
    let (_, candidate) = text.rsplit_once('.')?;
    if (7..=40).contains(&candidate.len()) && candidate.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(candidate.to_string())
    } else {
        None
    }
}
