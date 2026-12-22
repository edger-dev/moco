//! Read-only git status and fetch engine for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461

use std::path::Path;
use std::process::Command;

use crate::error::RepoError;
use crate::schema::{RepoConfig, RepoStatus};

/// Read-only git status and fetch engine over a configured list of repositories.
#[derive(Debug, Clone)]
pub struct RepoEngine {
    repos: Vec<RepoConfig>,
}

impl RepoEngine {
    /// Create a new engine tracking `repos`.
    pub fn new(repos: Vec<RepoConfig>) -> Self {
        Self { repos }
    }

    /// Configured repositories.
    pub fn repos(&self) -> &[RepoConfig] {
        &self.repos
    }

    /// Inspect all configured repositories via the `git` CLI.
    ///
    /// Per-repository errors (missing paths, non-git directories, git failures)
    /// are captured in [`RepoStatus::last_error`] without panicking or failing
    /// healthy sibling repositories.
    pub fn status(&self) -> Vec<RepoStatus> {
        self.repos.iter().map(status_one).collect()
    }

    /// Run `git fetch` for one named repository (or all configured repositories
    /// when `name` is `None`), honoring inherited environment proxy variables,
    /// then return refreshed [`RepoStatus`] entries.
    pub fn fetch(&self, name: Option<&str>) -> Result<Vec<RepoStatus>, RepoError> {
        match name {
            Some(target) => {
                let repo = self
                    .repos
                    .iter()
                    .find(|r| r.name == target)
                    .ok_or_else(|| RepoError::UnknownRepo {
                        name: target.to_string(),
                        known: self.repos.iter().map(|r| r.name.clone()).collect(),
                    })?;
                run_git_fetch(repo)?;
                Ok(vec![status_one(repo)])
            }
            None => {
                let mut out = Vec::with_capacity(self.repos.len());
                for repo in &self.repos {
                    match run_git_fetch(repo) {
                        Ok(()) => out.push(status_one(repo)),
                        Err(err) => {
                            let mut st = status_one(repo);
                            if st.last_error.is_none() {
                                st.last_error = Some(err.to_string());
                            }
                            out.push(st);
                        }
                    }
                }
                Ok(out)
            }
        }
    }
}

fn error_status(repo: &RepoConfig, msg: String) -> RepoStatus {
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
        auto_sync: repo.auto_sync,
        last_error: Some(msg),
    }
}

fn git_run(repo: &RepoConfig, args: &[&str]) -> Result<String, RepoError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(&repo.path)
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

fn run_git_fetch(repo: &RepoConfig) -> Result<(), RepoError> {
    if !Path::new(&repo.path).exists() {
        return Err(RepoError::GitFailed {
            repo: repo.name.clone(),
            path: repo.path.clone(),
            detail: "repository path does not exist".to_string(),
        });
    }
    git_run(repo, &["fetch", "--prune"]).map(|_| ())
}

fn status_one(repo: &RepoConfig) -> RepoStatus {
    if !Path::new(&repo.path).exists() {
        return error_status(
            repo,
            format!("repository path does not exist: {}", repo.path),
        );
    }

    let head_line = match git_run(repo, &["log", "-1", "--format=%H%x1f%s%x1f%ct"]) {
        Ok(out) => out,
        Err(err) => return error_status(repo, err.to_string()),
    };
    let mut parts = head_line.trim_end_matches(['\r', '\n']).split('\x1f');
    let head_sha = parts.next().unwrap_or_default().to_string();
    let head_subject = parts.next().unwrap_or_default().to_string();
    let head_ts = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let branch = match git_run(repo, &["symbolic-ref", "--short", "HEAD"]) {
        Ok(out) => {
            let trimmed = out.trim();
            if trimmed.is_empty() {
                repo.branch.clone()
            } else {
                trimmed.to_string()
            }
        }
        Err(_) => repo.branch.clone(),
    };

    let porcelain = match git_run(repo, &["status", "--porcelain"]) {
        Ok(out) => out,
        Err(err) => return error_status(repo, err.to_string()),
    };
    let dirty = !porcelain.trim().is_empty();

    let (ahead, behind) = ahead_behind(repo, &branch);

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
        auto_sync: repo.auto_sync,
        last_error: None,
    }
}

fn ahead_behind(repo: &RepoConfig, branch: &str) -> (u64, u64) {
    let raw = git_run(
        repo,
        &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
    )
    .or_else(|_| {
        let range = format!("HEAD...origin/{branch}");
        git_run(repo, &["rev-list", "--left-right", "--count", &range])
    });

    let Ok(out) = raw else {
        return (0, 0);
    };

    let mut nums = out.split_whitespace();
    let ahead = nums.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let behind = nums.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    (ahead, behind)
}
