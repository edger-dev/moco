//! Pure-Rust Nix profile symlink inspection, Tier 1 guarded updates, and Tier 2
//! dead-man's-switch rollback engine for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! implements: 269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf@269c7493facfb3b2ee50d347a4d209b428dd97d577a933619c709fc476a149cf
//! task: 95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d@95e6077ba068917c088851538cab2b04d45306f1876a98f1746c2348693cde2d
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use moco_job::{JobId, JobRegistry, JobRequest, JobStatus};

use crate::config::{NixCommands, NixConfig};
use crate::error::NixError;
use crate::schema::{
    GenInfo, NixStatus, PendingRollbackInfo, UpdateReply, UpdateRequest, UpdateScope,
};

const MAX_SYMLINK_DEPTH: usize = 16;
static ROLLBACK_UNIT_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
struct PendingRollback {
    job_id: JobId,
    token: String,
    timer_unit: String,
    previous_system: String,
    timeout_secs: u64,
    deadline_unix_secs: Option<u64>,
    require_external_confirm: bool,
    auto_confirm_taken: bool,
    confirming: bool,
    cancel_rollback_cmd: Vec<String>,
    boot_cmd: Vec<String>,
}

/// Nix profile symlink inspection, Tier 1 guarded updates, and Tier 2
/// dead-man's-switch rollback engine.
#[derive(Clone)]
pub struct NixEngine {
    config: NixConfig,
    auto_update: Arc<AtomicBool>,
    jobs: Option<Arc<JobRegistry>>,
    active_job: Arc<Mutex<Option<JobId>>>,
    pending_rollback: Arc<Mutex<Option<PendingRollback>>>,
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
            pending_rollback: Arc::new(Mutex::new(None)),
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

    fn current_pending_rollback_info(&self) -> Option<PendingRollbackInfo> {
        let now = now_unix_secs();
        let mut slot = self
            .pending_rollback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reconcile_pending_locked(&mut slot, self.jobs.as_ref(), now);
        let p = slot.as_ref()?;
        let deadline = p.deadline_unix_secs?;
        if now > deadline {
            *slot = None;
            return None;
        }
        Some(PendingRollbackInfo {
            timer_unit: p.timer_unit.clone(),
            deadline_unix_secs: deadline,
            require_external_confirm: p.require_external_confirm,
            previous_system: p.previous_system.clone(),
        })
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
            pending_rollback: self.current_pending_rollback_info(),
        }
    }

    /// In-process helper returning the auto-confirm token once a Tier 2 update
    /// has succeeded on a normal (`!require_external_confirm`) node.
    ///
    /// Never exposed on the wire and always returns `None` when
    /// `require_external_confirm` is true.
    pub fn take_auto_confirm_token(&self) -> Option<String> {
        let now = now_unix_secs();
        let mut slot = self
            .pending_rollback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        reconcile_pending_locked(&mut slot, self.jobs.as_ref(), now);
        let p = slot.as_mut()?;
        let deadline = p.deadline_unix_secs?;
        if now > deadline {
            *slot = None;
            return None;
        }
        if p.require_external_confirm || p.auto_confirm_taken || p.confirming {
            return None;
        }
        p.auto_confirm_taken = true;
        Some(p.token.clone())
    }

    /// Confirm a pending Tier 2 rollback update by validating `token`, cancelling
    /// the rollback timer, and running `boot` to finalize the bootloader.
    pub fn confirm(&self, token: &str) -> Result<NixStatus, NixError> {
        let now = now_unix_secs();
        let (timer_unit, previous_system, cancel_cmd, boot_cmd) = {
            let mut slot = self
                .pending_rollback
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            reconcile_pending_locked(&mut slot, self.jobs.as_ref(), now);
            let Some(p) = slot.as_mut() else {
                return Err(NixError::NoPendingRollback);
            };
            let Some(deadline) = p.deadline_unix_secs else {
                return Err(NixError::UpdateInProgress {
                    active_job_id: p.job_id.0.clone(),
                });
            };
            if now > deadline {
                let unit = p.timer_unit.clone();
                *slot = None;
                return Err(NixError::ConfirmExpired { timer_unit: unit });
            }
            if p.confirming {
                return Err(NixError::UpdateInProgress {
                    active_job_id: p.job_id.0.clone(),
                });
            }
            if !constant_time_eq(p.token.as_bytes(), token.as_bytes()) {
                return Err(NixError::InvalidConfirmToken);
            }
            p.confirming = true;
            (
                p.timer_unit.clone(),
                p.previous_system.clone(),
                p.cancel_rollback_cmd.clone(),
                p.boot_cmd.clone(),
            )
        };

        let mut env = self.config.proxy_env.clone();
        env.insert("MOCO_NIX_TIMER_UNIT".to_string(), timer_unit.clone());
        env.insert(
            "MOCO_NIX_PREVIOUS_SYSTEM".to_string(),
            previous_system.clone(),
        );

        let cancel_res = run_confirm_step("cancel_rollback", &cancel_cmd, &env);
        if let Err(err) = cancel_res {
            let mut slot = self
                .pending_rollback
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(p) = slot.as_mut() {
                p.confirming = false;
            }
            return Err(err);
        }

        let boot_res = run_confirm_step("boot", &boot_cmd, &env);
        if let Err(err) = boot_res {
            let mut slot = self
                .pending_rollback
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(p) = slot.as_mut() {
                p.confirming = false;
            }
            return Err(err);
        }

        {
            let mut slot = self
                .pending_rollback
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *slot = None;
        }

        Ok(self.status())
    }

    /// Toggle runtime `auto_update` and return refreshed [`NixStatus`].
    pub fn set_auto_update(&self, enabled: bool) -> NixStatus {
        self.auto_update.store(enabled, Ordering::SeqCst);
        self.status()
    }

    /// Run a guarded Tier 1 build-before-switch or Tier 2 dead-man's-switch
    /// Nix update via `moco-job`.
    ///
    /// Enforces single-flight, validates clean flake repo + matching `target_sha`
    /// when `flake_repo` is configured, ALWAYS runs `build` before activation, and
    /// leaves the live system untouched if `dry_build_only` is true or any build
    /// fails.
    pub fn update(&self, req: UpdateRequest) -> Result<UpdateReply, NixError> {
        let jobs = self.jobs.as_ref().ok_or(NixError::JobsUnavailable)?;

        let tier2_timeout = if !req.dry_build_only
            && matches!(req.scope, UpdateScope::System | UpdateScope::Both)
        {
            req.rollback_timeout_secs
                .or(self.config.default_rollback_timeout_secs)
        } else {
            None
        };
        if let Some(0) = tier2_timeout {
            return Err(NixError::RollbackTimeoutInvalid { timeout_secs: 0 });
        }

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

        let mut pending_slot = self
            .pending_rollback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = now_unix_secs();
        reconcile_pending_locked(&mut pending_slot, Some(jobs), now);
        if let Some(existing) = pending_slot.as_ref() {
            if existing.deadline_unix_secs.is_some_and(|d| now > d) {
                *pending_slot = None;
            } else {
                return Err(NixError::RollbackPending {
                    timer_unit: existing.timer_unit.clone(),
                });
            }
        }

        let cmds = self.config.commands.clone().unwrap_or_else(|| {
            let elevate = self
                .config
                .use_sudo
                .unwrap_or_else(crate::config::current_euid_is_non_root);
            NixCommands::defaults_for_with_elevation(
                self.config.platform,
                self.config.flake_repo.as_deref(),
                elevate,
            )
        });

        if let Some(timeout_secs) = tier2_timeout {
            let plan = select_tier2_commands(self.config.platform, &cmds, req.scope)?;
            let previous_system = resolve_system(
                self.config.current_system.as_deref(),
                self.config.system_profiles_dir.as_deref(),
            )
            .map(|info| info.store_path)
            .ok_or_else(|| NixError::MissingPreviousSystem {
                path: self
                    .config
                    .current_system
                    .as_deref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "/run/current-system".to_string()),
            })?;

            if let Some(ref flake_repo) = self.config.flake_repo {
                verify_flake_repo(
                    flake_repo,
                    req.target_sha.as_deref(),
                    &self.config.proxy_env,
                )?;
            }

            let timer_unit = generate_timer_unit();
            let token = generate_confirm_token();
            let timeout_str = timeout_secs.to_string();

            let arm_cmd = substitute_rollback_placeholders(
                &plan.arm_rollback_cmd,
                &timer_unit,
                &timeout_str,
                &previous_system,
            );
            let cancel_cmd = substitute_rollback_placeholders(
                &plan.cancel_rollback_cmd,
                &timer_unit,
                &timeout_str,
                &previous_system,
            );

            let script = render_tier2_script(
                &plan.build,
                &arm_cmd,
                &plan.test_cmd,
                &cancel_cmd,
                &plan.post_test_cmds,
                &timer_unit,
                timeout_secs,
            );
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
            env.push(("MOCO_NIX_TIMER_UNIT".to_string(), timer_unit.clone()));
            env.push(("MOCO_NIX_ROLLBACK_TIMEOUT_SECS".to_string(), timeout_str));
            env.push((
                "MOCO_NIX_PREVIOUS_SYSTEM".to_string(),
                previous_system.clone(),
            ));
            if let Some(ref sha) = req.target_sha {
                env.push(("MOCO_NIX_TARGET_SHA".to_string(), sha.clone()));
            }

            let cwd = resolve_job_cwd(jobs, self.config.flake_repo.as_deref());
            let job_req = JobRequest::new(argv, cwd).with_env(env);
            let job_id = jobs
                .start_vouched(job_req)
                .map_err(|e| NixError::Job(e.to_string()))?;

            *slot = Some(job_id.clone());
            *pending_slot = Some(PendingRollback {
                job_id: job_id.clone(),
                token: token.clone(),
                timer_unit,
                previous_system,
                timeout_secs,
                deadline_unix_secs: None,
                require_external_confirm: self.config.require_external_confirm,
                auto_confirm_taken: false,
                confirming: false,
                cancel_rollback_cmd: cancel_cmd,
                boot_cmd: plan.boot_cmd,
            });
            return Ok(UpdateReply {
                job_id: job_id.0,
                confirm_token: Some(token),
            });
        }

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

struct Tier2Plan {
    build: Vec<Vec<String>>,
    test_cmd: Vec<String>,
    boot_cmd: Vec<String>,
    arm_rollback_cmd: Vec<String>,
    cancel_rollback_cmd: Vec<String>,
    post_test_cmds: Vec<Vec<String>>,
}

fn reconcile_pending_locked(
    slot: &mut Option<PendingRollback>,
    jobs: Option<&Arc<JobRegistry>>,
    now: u64,
) {
    let Some(p) = slot.as_mut() else {
        return;
    };
    if p.deadline_unix_secs.is_some() {
        return;
    }
    let Some(jobs) = jobs else {
        *slot = None;
        return;
    };
    match jobs.tail(&p.job_id, u64::MAX) {
        Ok(tail) if !tail.status.is_terminal() => {}
        Ok(tail) if tail.status == JobStatus::Done { code: 0 } => {
            p.deadline_unix_secs = Some(now.saturating_add(p.timeout_secs));
        }
        _ => {
            *slot = None;
        }
    }
}

fn select_tier2_commands(
    platform: crate::schema::Platform,
    cmds: &NixCommands,
    scope: UpdateScope,
) -> Result<Tier2Plan, NixError> {
    if cmds.system_build.is_empty()
        || cmds.test_cmd.is_empty()
        || cmds.boot_cmd.is_empty()
        || cmds.arm_rollback_cmd.is_empty()
        || cmds.cancel_rollback_cmd.is_empty()
    {
        return Err(NixError::UnsupportedScope { platform, scope });
    }

    let mut build = vec![cmds.system_build.clone()];
    let mut post_test_cmds = Vec::new();
    if scope == UpdateScope::Both {
        if cmds.home_manager_build.is_empty() || cmds.home_manager_switch.is_empty() {
            return Err(NixError::UnsupportedScope { platform, scope });
        }
        build.push(cmds.home_manager_build.clone());
        post_test_cmds.push(cmds.home_manager_switch.clone());
    }

    Ok(Tier2Plan {
        build,
        test_cmd: cmds.test_cmd.clone(),
        boot_cmd: cmds.boot_cmd.clone(),
        arm_rollback_cmd: cmds.arm_rollback_cmd.clone(),
        cancel_rollback_cmd: cmds.cancel_rollback_cmd.clone(),
        post_test_cmds,
    })
}

fn substitute_rollback_placeholders(
    template: &[String],
    timer_unit: &str,
    timeout_secs: &str,
    previous_system: &str,
) -> Vec<String> {
    template
        .iter()
        .map(|arg| {
            arg.replace("{timer_unit}", timer_unit)
                .replace("{timeout_secs}", timeout_secs)
                .replace("{previous_system}", previous_system)
        })
        .collect()
}

fn render_tier2_script(
    build_cmds: &[Vec<String>],
    arm_cmd: &[String],
    test_cmd: &[String],
    cancel_cmd: &[String],
    post_test_cmds: &[Vec<String>],
    timer_unit: &str,
    timeout_secs: u64,
) -> String {
    let mut lines = Vec::new();
    lines.push("set -eu".to_string());
    for cmd in build_cmds {
        lines.push(format!(
            "echo {}",
            shell_quote(&format!("==> moco-nix: build: {}", cmd.join(" ")))
        ));
        lines.push(shell_join(cmd));
    }
    lines.push(format!(
        "echo {}",
        shell_quote(&format!(
            "==> moco-nix: arm rollback timer `{timer_unit}` ({timeout_secs}s)"
        ))
    ));
    lines.push(shell_join(arm_cmd));
    lines.push(format!(
        "echo {}",
        shell_quote(&format!("==> moco-nix: test: {}", test_cmd.join(" ")))
    ));
    lines.push(format!("if ! {}; then", shell_join(test_cmd)));
    lines.push(format!(
        "  echo {}",
        shell_quote("==> moco-nix: test activation failed; cancelling rollback timer")
    ));
    lines.push(format!("  {} || true", shell_join(cancel_cmd)));
    lines.push("  exit 1".to_string());
    lines.push("fi".to_string());
    for cmd in post_test_cmds {
        lines.push(format!(
            "echo {}",
            shell_quote(&format!("==> moco-nix: post-test: {}", cmd.join(" ")))
        ));
        lines.push(shell_join(cmd));
    }
    lines.join("\n")
}

fn run_confirm_step(
    step: &'static str,
    cmd: &[String],
    env: &BTreeMap<String, String>,
) -> Result<(), NixError> {
    let Some((program, args)) = cmd.split_first() else {
        return Err(NixError::ConfirmCommandFailed {
            step,
            detail: "empty command".to_string(),
        });
    };
    let output = Command::new(program)
        .args(args)
        .envs(env)
        .output()
        .map_err(|e| NixError::ConfirmCommandFailed {
            step,
            detail: format!("failed to spawn `{program}`: {e}"),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("exited with status {}", output.status)
        };
        return Err(NixError::ConfirmCommandFailed { step, detail });
    }
    Ok(())
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn generate_timer_unit() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = ROLLBACK_UNIT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("moco-nix-rollback-{millis}-{seq}")
}

fn generate_confirm_token() -> String {
    let mut bytes = [0u8; 16];
    let filled = fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = ROLLBACK_UNIT_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = u64::from(std::process::id());
        let hi = (nanos as u64) ^ pid.rotate_left(17);
        let lo = ((nanos >> 64) as u64) ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        bytes[..8].copy_from_slice(&hi.to_le_bytes());
        bytes[8..].copy_from_slice(&lo.to_le_bytes());
    }
    let mut out = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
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
