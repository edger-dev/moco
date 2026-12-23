//! Pure-Rust Nix profile symlink inspection and Tier 1 guarded update engine for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use moco_job::{JobId, JobRegistry, JobRequest};

use crate::config::{NixCommands, NixConfig};
use crate::error::NixError;
use crate::schema::{GenInfo, NixStatus, UpdateReply, UpdateRequest, UpdateScope};

const MAX_SYMLINK_DEPTH: usize = 16;

/// Nix profile symlink inspection and Tier 1 guarded update engine.
#[derive(Clone)]
pub struct NixEngine {
    config: NixConfig,
    auto_update: Arc<AtomicBool>,
    jobs: Option<Arc<JobRegistry>>,
    active_job: Arc<Mutex<Option<JobId>>>,
}

impl std::fmt::Debug for NixEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NixEngine")
            .field("config", &self.config)
            .field("auto_update", &self.auto_update.load(Ordering::SeqCst))
            .field("has_jobs", &self.jobs.is_some())
            .finish()
    }
}

impl NixEngine {
    /// Create a new engine from `config`.
    pub fn new(config: NixConfig) -> Self {
        let initial_auto_update = config.auto_update;
        Self {
            config,
            auto_update: Arc::new(AtomicBool::new(initial_auto_update)),
            jobs: None,
            active_job: Arc::new(Mutex::new(None)),
        }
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

    fn current_active_job_id(&self) -> Option<String> {
        let jobs = self.jobs.as_ref()?;
        let mut slot = self
            .active_job
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let id = slot.as_ref()?;
        match jobs.tail(id, u64::MAX) {
            Ok(tail) if !tail.status.is_terminal() => Some(id.0.clone()),
            _ => {
                *slot = None;
                None
            }
        }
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
            auto_update: self.auto_update.load(Ordering::SeqCst),
            active_job_id: self.current_active_job_id(),
            pending_rollback: None,
        }
    }

    /// In-process helper returning the auto-confirm token when a Tier 2 update
    /// succeeded on a normal (`!require_external_confirm`) node. Never exposed on the wire.
    pub fn take_auto_confirm_token(&self) -> Option<String> {
        None
    }

    /// Confirm a pending Tier 2 rollback update by validating `token`, cancelling
    /// the rollback timer, and running `boot`.
    pub fn confirm(&self, _token: &str) -> Result<NixStatus, NixError> {
        Err(NixError::NoPendingRollback)
    }

    /// Toggle runtime `auto_update` and return refreshed [`NixStatus`].
    pub fn set_auto_update(&self, enabled: bool) -> NixStatus {
        self.auto_update.store(enabled, Ordering::SeqCst);
        self.status()
    }

    /// Run a guarded Tier 1 build-before-switch Nix update via `moco-job`.
    ///
    /// Enforces single-flight, validates clean flake repo + matching `target_sha`
    /// when `flake_repo` is configured, ALWAYS runs `build` before `switch`, and
    /// leaves the live system untouched if `dry_build_only` is true or any build
    /// fails.
    pub fn update(&self, req: UpdateRequest) -> Result<UpdateReply, NixError> {
        let jobs = self.jobs.as_ref().ok_or(NixError::JobsUnavailable)?;

        let mut slot = self
            .active_job
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = slot.as_ref() {
            match jobs.tail(existing, u64::MAX) {
                Ok(tail) if !tail.status.is_terminal() => {
                    return Err(NixError::UpdateInProgress {
                        active_job_id: existing.0.clone(),
                    });
                }
                _ => {
                    *slot = None;
                }
            }
        }

        let cmds = self.config.commands.clone().unwrap_or_else(|| {
            NixCommands::defaults_for(self.config.platform, self.config.flake_repo.as_deref())
        });
        let plan =
            select_scope_commands(self.config.platform, &cmds, req.scope, req.dry_build_only)?;

        if let Some(ref flake_repo) = self.config.flake_repo {
            verify_flake_repo(
                flake_repo,
                req.target_sha.as_deref(),
                &self.config.proxy_env,
            )?;
        }

        let script = render_update_script(&plan.build, &plan.switch, req.dry_build_only);
        let argv = vec![
            "/bin/sh".to_string(),
            "-eu".to_string(),
            "-c".to_string(),
            script,
        ];

        let mut env: Vec<(String, String)> = self
            .config
            .proxy_env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        env.push(("MOCO_NIX_SCOPE".to_string(), format!("{:?}", req.scope)));
        if let Some(ref sha) = req.target_sha {
            env.push(("MOCO_NIX_TARGET_SHA".to_string(), sha.clone()));
        }

        let cwd = resolve_job_cwd(jobs, self.config.flake_repo.as_deref());
        let job_req = JobRequest::new(argv, cwd).with_env(env);
        let job_id = jobs
            .start_vouched(job_req)
            .map_err(|e| NixError::Job(e.to_string()))?;

        *slot = Some(job_id.clone());
        Ok(UpdateReply {
            job_id: job_id.0,
            confirm_token: None,
        })
    }
}

struct ScopePlan {
    build: Vec<Vec<String>>,
    switch: Vec<Vec<String>>,
}

fn select_scope_commands(
    platform: crate::schema::Platform,
    cmds: &NixCommands,
    scope: UpdateScope,
    dry_build_only: bool,
) -> Result<ScopePlan, NixError> {
    let need_system = matches!(scope, UpdateScope::System | UpdateScope::Both);
    let need_hm = matches!(scope, UpdateScope::HomeManager | UpdateScope::Both);

    let mut build = Vec::new();
    let mut switch = Vec::new();

    if need_system {
        if cmds.system_build.is_empty() || (!dry_build_only && cmds.system_switch.is_empty()) {
            return Err(NixError::UnsupportedScope { platform, scope });
        }
        build.push(cmds.system_build.clone());
        if !dry_build_only {
            switch.push(cmds.system_switch.clone());
        }
    }

    if need_hm {
        if cmds.home_manager_build.is_empty()
            || (!dry_build_only && cmds.home_manager_switch.is_empty())
        {
            return Err(NixError::UnsupportedScope { platform, scope });
        }
        build.push(cmds.home_manager_build.clone());
        if !dry_build_only {
            switch.push(cmds.home_manager_switch.clone());
        }
    }

    Ok(ScopePlan { build, switch })
}

fn verify_flake_repo(
    flake_repo: &Path,
    target_sha: Option<&str>,
    proxy_env: &std::collections::BTreeMap<String, String>,
) -> Result<(), NixError> {
    let path_str = flake_repo.to_string_lossy().into_owned();
    let status_out = Command::new("git")
        .arg("-C")
        .arg(flake_repo)
        .envs(proxy_env)
        .args(["status", "--porcelain"])
        .output()
        .map_err(|e| NixError::FlakeGitFailed {
            path: path_str.clone(),
            detail: e.to_string(),
        })?;
    if !status_out.status.success() {
        let stderr = String::from_utf8_lossy(&status_out.stderr)
            .trim()
            .to_string();
        return Err(NixError::FlakeGitFailed {
            path: path_str,
            detail: stderr,
        });
    }
    if !String::from_utf8_lossy(&status_out.stdout)
        .trim()
        .is_empty()
    {
        return Err(NixError::DirtyFlakeRepo { path: path_str });
    }

    if let Some(expected_raw) = target_sha {
        let expected = expected_raw.trim();
        let head_out = Command::new("git")
            .arg("-C")
            .arg(flake_repo)
            .envs(proxy_env)
            .args(["rev-parse", "HEAD"])
            .output()
            .map_err(|e| NixError::FlakeGitFailed {
                path: path_str.clone(),
                detail: e.to_string(),
            })?;
        if !head_out.status.success() {
            let stderr = String::from_utf8_lossy(&head_out.stderr).trim().to_string();
            return Err(NixError::FlakeGitFailed {
                path: path_str,
                detail: stderr,
            });
        }
        let actual = String::from_utf8_lossy(&head_out.stdout).trim().to_string();
        let hex_prefix_match = expected.len() >= 7
            && expected.bytes().all(|b| b.is_ascii_hexdigit())
            && actual.starts_with(&expected.to_ascii_lowercase());
        if actual != expected && !hex_prefix_match {
            return Err(NixError::TargetShaMismatch {
                expected: expected_raw.to_string(),
                actual,
            });
        }
    }

    Ok(())
}

fn render_update_script(
    build_cmds: &[Vec<String>],
    switch_cmds: &[Vec<String>],
    dry_build_only: bool,
) -> String {
    let mut lines = Vec::new();
    lines.push("set -eu".to_string());
    for cmd in build_cmds {
        let rendered = shell_join(cmd);
        lines.push(format!(
            "echo {}",
            shell_quote(&format!("==> moco-nix: build: {}", cmd.join(" ")))
        ));
        lines.push(rendered);
    }
    if dry_build_only {
        lines.push(format!(
            "echo {}",
            shell_quote("==> moco-nix: dry_build_only=true; build succeeded, skipping switch")
        ));
        lines.push("exit 0".to_string());
    } else {
        for cmd in switch_cmds {
            let rendered = shell_join(cmd);
            lines.push(format!(
                "echo {}",
                shell_quote(&format!("==> moco-nix: switch: {}", cmd.join(" ")))
            ));
            lines.push(rendered);
        }
    }
    lines.join("\n")
}

fn shell_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

fn shell_join(argv: &[String]) -> String {
    argv.iter()
        .map(|a| shell_quote(a))
        .collect::<Vec<_>>()
        .join(" ")
}

fn resolve_job_cwd(jobs: &JobRegistry, preferred: Option<&Path>) -> PathBuf {
    match (jobs.policy(), preferred) {
        (Some(policy), Some(dir)) => {
            if let (Ok(resolved), Ok(root)) =
                (dir.canonicalize(), policy.allowed_root().canonicalize())
                && resolved.starts_with(&root)
            {
                return resolved;
            }
            PathBuf::new()
        }
        (Some(_), None) => PathBuf::new(),
        (None, Some(dir)) => dir.to_path_buf(),
        (None, None) => PathBuf::new(),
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
