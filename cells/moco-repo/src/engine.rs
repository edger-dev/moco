//! Git status, fetch, and Tier 1 guarded fast-forward sync engine for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, RwLock};

use moco_job::{JobId, JobRegistry, JobRequest};

use crate::error::RepoError;
use crate::schema::{RepoConfig, RepoStatus, SyncReply};

/// Git status, fetch, and Tier 1 guarded sync engine over a configured list of repositories.
#[derive(Clone)]
pub struct RepoEngine {
    repos: Vec<RepoConfig>,
    auto_sync: Arc<RwLock<BTreeMap<String, bool>>>,
    jobs: Option<Arc<JobRegistry>>,
    active_sync_jobs: Arc<Mutex<BTreeMap<String, JobId>>>,
    proxy_env: BTreeMap<String, String>,
}

impl std::fmt::Debug for RepoEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepoEngine")
            .field("repos", &self.repos)
            .field("has_jobs", &self.jobs.is_some())
            .field("proxy_env", &self.proxy_env)
            .finish()
    }
}

impl RepoEngine {
    /// Create a new engine tracking `repos`.
    pub fn new(repos: Vec<RepoConfig>) -> Self {
        let flags: BTreeMap<String, bool> = repos
            .iter()
            .map(|r| (r.name.clone(), r.auto_sync))
            .collect();
        Self {
            repos,
            auto_sync: Arc::new(RwLock::new(flags)),
            jobs: None,
            active_sync_jobs: Arc::new(Mutex::new(BTreeMap::new())),
            proxy_env: BTreeMap::new(),
        }
    }

    /// Attach a shared [`JobRegistry`] used to execute guarded `sync` mutations.
    pub fn with_jobs(mut self, jobs: Arc<JobRegistry>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Configure proxy environment variables forwarded to git commands and sync jobs.
    pub fn with_proxy_env(mut self, proxy_env: BTreeMap<String, String>) -> Self {
        self.proxy_env = proxy_env;
        self
    }

    /// Attached [`JobRegistry`], if any.
    pub fn jobs(&self) -> Option<&Arc<JobRegistry>> {
        self.jobs.as_ref()
    }

    /// Configured proxy environment variables.
    pub fn proxy_env(&self) -> &BTreeMap<String, String> {
        &self.proxy_env
    }

    /// Configured repositories.
    pub fn repos(&self) -> &[RepoConfig] {
        &self.repos
    }

    fn find_repo(&self, name: &str) -> Result<&RepoConfig, RepoError> {
        self.repos
            .iter()
            .find(|r| r.name == name)
            .ok_or_else(|| RepoError::UnknownRepo {
                name: name.to_string(),
                known: self.repos.iter().map(|r| r.name.clone()).collect(),
            })
    }

    fn auto_sync_for(&self, repo: &RepoConfig) -> bool {
        let guard = self
            .auto_sync
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.get(&repo.name).copied().unwrap_or(repo.auto_sync)
    }

    /// Inspect all configured repositories via the `git` CLI.
    ///
    /// Per-repository errors (missing paths, non-git directories, git failures)
    /// are captured in [`RepoStatus::last_error`] without panicking or failing
    /// healthy sibling repositories.
    pub fn status(&self) -> Vec<RepoStatus> {
        self.repos
            .iter()
            .map(|repo| status_one(repo, self.auto_sync_for(repo), &self.proxy_env))
            .collect()
    }

    /// Run `git fetch` for one named repository (or all configured repositories
    /// when `name` is `None`), honoring configured and inherited proxy variables,
    /// then return refreshed [`RepoStatus`] entries.
    ///
    /// Returns [`RepoError::UnknownRepo`] when a targeted name is not configured.
    /// Git fetch failures are captured per-repository in [`RepoStatus::last_error`].
    pub fn fetch(&self, name: Option<&str>) -> Result<Vec<RepoStatus>, RepoError> {
        match name {
            Some(target) => {
                let repo = self.find_repo(target)?;
                Ok(vec![fetch_one(
                    repo,
                    self.auto_sync_for(repo),
                    &self.proxy_env,
                )])
            }
            None => Ok(self
                .repos
                .iter()
                .map(|repo| fetch_one(repo, self.auto_sync_for(repo), &self.proxy_env))
                .collect()),
        }
    }

    /// Toggle runtime `auto_sync` for `name` and return refreshed [`RepoStatus`].
    pub fn set_auto_sync(&self, name: &str, enabled: bool) -> Result<RepoStatus, RepoError> {
        let repo = self.find_repo(name)?;
        {
            let mut guard = self
                .auto_sync
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.insert(repo.name.clone(), enabled);
        }
        Ok(status_one(repo, enabled, &self.proxy_env))
    }

    /// Guarded Tier 1 fast-forward sync executing `git merge --ff-only <target>` via `moco-job`.
    ///
    /// Refuses unless:
    /// - a [`JobRegistry`] is attached,
    /// - `name` is configured and its path exists,
    /// - no prior sync job for `name` is still running (single-flight),
    /// - HEAD is attached to `repo.branch` (never detached or another branch),
    /// - the working tree is clean (`git status --porcelain` empty),
    /// - `target` (`target_sha` or `origin/<branch>`) resolves to a commit and is a
    ///   fast-forward descendant of `HEAD` (`git merge-base --is-ancestor HEAD <target>`).
    pub fn sync(&self, name: &str, target_sha: Option<&str>) -> Result<SyncReply, RepoError> {
        let jobs = self.jobs.as_ref().ok_or(RepoError::JobsUnavailable)?;
        let repo = self.find_repo(name)?;

        let mut active = self
            .active_sync_jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = active.get(&repo.name) {
            match jobs.tail(existing, u64::MAX) {
                Ok(tail) if !tail.status.is_terminal() => {
                    return Err(RepoError::SyncInProgress {
                        repo: repo.name.clone(),
                        active_job_id: existing.0.clone(),
                    });
                }
                _ => {
                    active.remove(&repo.name);
                }
            }
        }

        if !Path::new(&repo.path).exists() {
            return Err(RepoError::GitFailed {
                repo: repo.name.clone(),
                path: repo.path.clone(),
                detail: "repository path does not exist".to_string(),
            });
        }

        // Guard 1: must be on configured branch (not detached HEAD or another branch).
        let current_branch =
            match git_run(repo, &["symbolic-ref", "--short", "HEAD"], &self.proxy_env) {
                Ok(out) => {
                    let trimmed = out.trim();
                    if trimmed.is_empty() {
                        return Err(RepoError::WrongBranch {
                            repo: repo.name.clone(),
                            expected: repo.branch.clone(),
                            actual: "HEAD (detached)".to_string(),
                        });
                    }
                    trimmed.to_string()
                }
                Err(_) => {
                    return Err(RepoError::WrongBranch {
                        repo: repo.name.clone(),
                        expected: repo.branch.clone(),
                        actual: "HEAD (detached)".to_string(),
                    });
                }
            };
        if current_branch != repo.branch {
            return Err(RepoError::WrongBranch {
                repo: repo.name.clone(),
                expected: repo.branch.clone(),
                actual: current_branch,
            });
        }

        // Guard 2: working tree must be completely clean.
        let porcelain = git_run(repo, &["status", "--porcelain"], &self.proxy_env)?;
        if !porcelain.trim().is_empty() {
            return Err(RepoError::DirtyWorkingTree {
                repo: repo.name.clone(),
                path: repo.path.clone(),
            });
        }

        // Guard 3: resolve and validate target commit.
        let target = match target_sha {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty()
                    || trimmed.starts_with('-')
                    || trimmed.chars().any(|c| c.is_whitespace() || c == '\0')
                {
                    return Err(RepoError::InvalidTarget {
                        repo: repo.name.clone(),
                        target: raw.to_string(),
                        reason: "target must be a non-empty git ref/SHA without leading '-' or whitespace"
                            .to_string(),
                    });
                }
                trimmed.to_string()
            }
            None => {
                let remote =
                    upstream_remote(repo, &self.proxy_env).unwrap_or_else(|| "origin".to_string());
                let candidate = format!("{remote}/{}", repo.branch);
                if candidate.starts_with('-')
                    || candidate.chars().any(|c| c.is_whitespace() || c == '\0')
                {
                    return Err(RepoError::InvalidTarget {
                        repo: repo.name.clone(),
                        target: candidate,
                        reason: "resolved remote/branch target must not start with '-' or contain whitespace"
                            .to_string(),
                    });
                }
                candidate
            }
        };

        let commit_spec = format!("{target}^{{commit}}");
        let resolved_sha = git_run(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &commit_spec,
            ],
            &self.proxy_env,
        )
        .map_err(|_| RepoError::InvalidTarget {
            repo: repo.name.clone(),
            target: target.clone(),
            reason: "target commit does not exist locally (run fetch first)".to_string(),
        })?;
        let resolved_sha = resolved_sha.trim().to_string();

        // Guard 4: target must be fast-forwardable from HEAD (`HEAD` is an ancestor of target).
        let ff_check = Command::new("git")
            .arg("-C")
            .arg(&repo.path)
            .envs(&self.proxy_env)
            .args(["merge-base", "--is-ancestor", "HEAD", &resolved_sha])
            .output()
            .map_err(|source| RepoError::Io {
                repo: repo.name.clone(),
                path: repo.path.clone(),
                source,
            })?;
        if !ff_check.status.success() {
            if ff_check.status.code() == Some(1) {
                return Err(RepoError::NotFastForward {
                    repo: repo.name.clone(),
                    target,
                });
            }
            let stderr = String::from_utf8_lossy(&ff_check.stderr).trim().to_string();
            return Err(RepoError::GitFailed {
                repo: repo.name.clone(),
                path: repo.path.clone(),
                detail: if stderr.is_empty() {
                    format!("git merge-base exited with {}", ff_check.status)
                } else {
                    stderr
                },
            });
        }

        // Launch `git merge --ff-only <resolved_sha>` through `moco-job` via `start_vouched`,
        // pinning the merge to the exact validated commit OID to avoid TOCTOU ref drift.
        let argv = vec![
            "git".to_string(),
            "-C".to_string(),
            repo.path.clone(),
            "merge".to_string(),
            "--ff-only".to_string(),
            resolved_sha,
        ];
        let cwd = resolve_job_cwd(jobs, Some(Path::new(&repo.path)));
        let env: Vec<(String, String)> = self
            .proxy_env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let req = JobRequest::new(argv, cwd).with_env(env);
        let job_id = jobs
            .start_vouched(req)
            .map_err(|e| RepoError::Job(e.to_string()))?;

        active.insert(repo.name.clone(), job_id.clone());
        Ok(SyncReply { job_id: job_id.0 })
    }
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

fn fetch_one(
    repo: &RepoConfig,
    auto_sync: bool,
    proxy_env: &BTreeMap<String, String>,
) -> RepoStatus {
    match run_git_fetch(repo, proxy_env) {
        Ok(()) => status_one(repo, auto_sync, proxy_env),
        Err(err) => {
            let mut st = status_one(repo, auto_sync, proxy_env);
            if st.last_error.is_none() {
                st.last_error = Some(err.to_string());
            }
            st
        }
    }
}

fn error_status(repo: &RepoConfig, auto_sync: bool, msg: String) -> RepoStatus {
    RepoStatus {
        name: repo.name.clone(),
        path: repo.path.clone(),
        branch: repo.branch.clone(),
        head_sha: String::new(),
        head_subject: String::new(),
        head_ts: 0,
        dirty: false,
        ahead: 0,
        behind: 0,
        auto_sync,
        last_error: Some(msg),
    }
}

fn git_run(
    repo: &RepoConfig,
    args: &[&str],
    proxy_env: &BTreeMap<String, String>,
) -> Result<String, RepoError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(&repo.path)
        .envs(proxy_env)
        .args(args)
        .output()
        .map_err(|source| RepoError::Io {
            repo: repo.name.clone(),
            path: repo.path.clone(),
            source,
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("git {} exited with {}", args.join(" "), output.status)
        } else {
            stderr
        };
        return Err(RepoError::GitFailed {
            repo: repo.name.clone(),
            path: repo.path.clone(),
            detail,
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn run_git_fetch(repo: &RepoConfig, proxy_env: &BTreeMap<String, String>) -> Result<(), RepoError> {
    if !Path::new(&repo.path).exists() {
        return Err(RepoError::GitFailed {
            repo: repo.name.clone(),
            path: repo.path.clone(),
            detail: "repository path does not exist".to_string(),
        });
    }
    if let Some(remote) = upstream_remote(repo, proxy_env) {
        git_run(repo, &["fetch", "--prune", &remote], proxy_env).map(|_| ())
    } else {
        git_run(repo, &["fetch", "--prune"], proxy_env).map(|_| ())
    }
}

fn upstream_remote(repo: &RepoConfig, proxy_env: &BTreeMap<String, String>) -> Option<String> {
    let branch = git_run(repo, &["symbolic-ref", "--short", "HEAD"], proxy_env).ok()?;
    let branch = branch.trim();
    if branch.is_empty() {
        return None;
    }
    let key = format!("branch.{branch}.remote");
    let remote = git_run(repo, &["config", "--get", &key], proxy_env).ok()?;
    let remote = remote.trim();
    (!remote.is_empty()).then(|| remote.to_string())
}

fn status_one(
    repo: &RepoConfig,
    auto_sync: bool,
    proxy_env: &BTreeMap<String, String>,
) -> RepoStatus {
    if !Path::new(&repo.path).exists() {
        return error_status(
            repo,
            auto_sync,
            format!("repository path does not exist: {}", repo.path),
        );
    }

    let head_line = match git_run(repo, &["log", "-1", "--format=%H%x1f%s%x1f%ct"], proxy_env) {
        Ok(out) => out,
        Err(err) => return error_status(repo, auto_sync, err.to_string()),
    };
    let mut parts = head_line.trim_end_matches(['\r', '\n']).split('\x1f');
    let head_sha = parts.next().unwrap_or_default().to_string();
    let head_subject = parts.next().unwrap_or_default().to_string();
    let head_ts = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let (branch, detached) = match git_run(repo, &["symbolic-ref", "--short", "HEAD"], proxy_env) {
        Ok(out) => {
            let trimmed = out.trim();
            if trimmed.is_empty() {
                ("HEAD".to_string(), true)
            } else {
                (trimmed.to_string(), false)
            }
        }
        Err(_) => ("HEAD".to_string(), true),
    };

    let porcelain = match git_run(repo, &["status", "--porcelain"], proxy_env) {
        Ok(out) => out,
        Err(err) => return error_status(repo, auto_sync, err.to_string()),
    };
    let dirty = !porcelain.trim().is_empty();

    let (ahead, behind) = if detached {
        (0, 0)
    } else {
        ahead_behind(repo, &branch, proxy_env)
    };

    RepoStatus {
        name: repo.name.clone(),
        path: repo.path.clone(),
        branch,
        head_sha,
        head_subject,
        head_ts,
        dirty,
        ahead,
        behind,
        auto_sync,
        last_error: None,
    }
}

fn ahead_behind(
    repo: &RepoConfig,
    branch: &str,
    proxy_env: &BTreeMap<String, String>,
) -> (u64, u64) {
    let raw = git_run(
        repo,
        &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
        proxy_env,
    )
    .or_else(|_| {
        let range = format!("HEAD...origin/{branch}");
        git_run(
            repo,
            &["rev-list", "--left-right", "--count", &range],
            proxy_env,
        )
    });

    let Ok(out) = raw else {
        return (0, 0);
    };

    let mut nums = out.split_whitespace();
    let ahead = nums.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let behind = nums.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    (ahead, behind)
}
