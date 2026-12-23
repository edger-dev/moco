//! Live CLI inspection and Tier 1 guarded container mutation engine for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use moco_job::{JobId, JobRegistry, JobRequest};

use crate::config::IncusConfig;
use crate::error::IncusError;
use crate::parse::parse_incus_list_json;
use crate::schema::{ContainerStatus, JobReply};

const MAX_IDENTIFIER_LEN: usize = 128;

/// Incus host inspection and Tier 1 guarded container mutation engine.
#[derive(Clone)]
pub struct IncusEngine {
    config: IncusConfig,
    jobs: Option<Arc<JobRegistry>>,
    active_jobs: Arc<Mutex<BTreeMap<String, JobId>>>,
}

impl std::fmt::Debug for IncusEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IncusEngine")
            .field("config", &self.config)
            .field("has_jobs", &self.jobs.is_some())
            .finish()
    }
}

impl IncusEngine {
    /// Create a new engine from `config`.
    pub fn new(config: IncusConfig) -> Self {
        Self {
            config,
            jobs: None,
            active_jobs: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// Attach a shared [`JobRegistry`] used to execute container mutations.
    pub fn with_jobs(mut self, jobs: Arc<JobRegistry>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    /// Attached [`JobRegistry`], if any.
    pub fn jobs(&self) -> Option<&Arc<JobRegistry>> {
        self.jobs.as_ref()
    }

    /// Engine configuration.
    pub fn config(&self) -> &IncusConfig {
        &self.config
    }

    fn incus_bin_string(&self) -> String {
        self.config
            .incus_bin
            .as_deref()
            .unwrap_or_else(|| Path::new("incus"))
            .to_string_lossy()
            .into_owned()
    }

    fn start_for_container(
        &self,
        container: &str,
        argv: Vec<String>,
        extra_env: Vec<(String, String)>,
    ) -> Result<JobReply, IncusError> {
        let jobs = self.jobs.as_ref().ok_or(IncusError::JobsUnavailable)?;
        let mut active = self
            .active_jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(existing) = active.get(container) {
            match jobs.tail(existing, u64::MAX) {
                Ok(tail) if !tail.status.is_terminal() => {
                    return Err(IncusError::OperationInProgress {
                        container: container.to_string(),
                        active_job_id: existing.0.clone(),
                    });
                }
                _ => {
                    active.remove(container);
                }
            }
        }

        let mut env: Vec<(String, String)> = self
            .config
            .proxy_env
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        env.extend(extra_env);

        let req = JobRequest::new(argv, PathBuf::new()).with_env(env);
        let job_id = jobs
            .start_vouched(req)
            .map_err(|e| IncusError::Job(e.to_string()))?;

        active.insert(container.to_string(), job_id.clone());
        Ok(JobReply { job_id: job_id.0 })
    }

    /// Create a container snapshot (`incus snapshot create <name> <label>`) via `moco-job`.
    pub fn snapshot(&self, name: &str, label: &str) -> Result<JobReply, IncusError> {
        validate_identifier("container name", name)?;
        validate_identifier("snapshot label", label)?;

        let argv = vec![
            self.incus_bin_string(),
            "snapshot".to_string(),
            "create".to_string(),
            name.to_string(),
            label.to_string(),
        ];
        self.start_for_container(name, argv, Vec::new())
    }

    /// Restore a container from a snapshot (`incus snapshot restore <name> <snapshot>`) via `moco-job`.
    pub fn restore(&self, name: &str, snapshot: &str) -> Result<JobReply, IncusError> {
        validate_identifier("container name", name)?;
        validate_identifier("snapshot name", snapshot)?;

        let argv = vec![
            self.incus_bin_string(),
            "snapshot".to_string(),
            "restore".to_string(),
            name.to_string(),
            snapshot.to_string(),
        ];
        self.start_for_container(name, argv, Vec::new())
    }

    /// Snapshot, rebuild, health-check, and automatically restore `pre-update-<ts>` on failure
    /// inside a single `moco-job`.
    pub fn update(&self, name: &str, target_sha: Option<&str>) -> Result<JobReply, IncusError> {
        validate_identifier("container name", name)?;
        if let Some(sha) = target_sha {
            validate_identifier("target_sha", sha)?;
        }

        let unix_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let snap_name = format!("pre-update-{unix_ts}");
        let incus_bin = self.incus_bin_string();

        let rebuild_argv = match &self.config.rebuild_cmd {
            Some(template) => substitute_placeholders(template, name, target_sha),
            None => vec![
                incus_bin.clone(),
                "exec".to_string(),
                name.to_string(),
                "--".to_string(),
                "nixos-rebuild".to_string(),
                "switch".to_string(),
            ],
        };
        let health_argv = match &self.config.health_check_cmd {
            Some(template) => substitute_placeholders(template, name, target_sha),
            None => vec![
                incus_bin.clone(),
                "exec".to_string(),
                name.to_string(),
                "--".to_string(),
                "true".to_string(),
            ],
        };

        let create_cmd = shell_join(&[
            incus_bin.clone(),
            "snapshot".to_string(),
            "create".to_string(),
            name.to_string(),
            snap_name.clone(),
        ]);
        let restore_cmd = shell_join(&[
            incus_bin,
            "snapshot".to_string(),
            "restore".to_string(),
            name.to_string(),
            snap_name.clone(),
        ]);
        let rebuild_line = shell_join(&rebuild_argv);
        let health_line = shell_join(&health_argv);

        let script = format!(
            "set -u\n\
             echo {create_msg}\n\
             if {create_cmd}; then\n\
               :\n\
             else\n\
               rc=$?\n\
               echo {create_fail_msg} >&2\n\
               exit $rc\n\
             fi\n\
             echo {rebuild_msg}\n\
             if {rebuild_line}; then\n\
               :\n\
             else\n\
               rc=$?\n\
               echo {rebuild_fail_msg} >&2\n\
               {restore_cmd} || echo {restore_warn_msg} >&2\n\
               exit $rc\n\
             fi\n\
             echo {health_msg}\n\
             if {health_line}; then\n\
               :\n\
             else\n\
               rc=$?\n\
               echo {health_fail_msg} >&2\n\
               {restore_cmd} || echo {restore_warn_msg} >&2\n\
               exit $rc\n\
             fi\n\
             echo {ok_msg}\n",
            create_msg = shell_quote(&format!(
                "==> moco-incus: creating snapshot `{snap_name}` for container `{name}`"
            )),
            create_fail_msg = shell_quote(&format!(
                "==> moco-incus: failed to create snapshot `{snap_name}` for `{name}`"
            )),
            rebuild_msg = shell_quote(&format!(
                "==> moco-incus: running rebuild for container `{name}`"
            )),
            rebuild_fail_msg = shell_quote(&format!(
                "==> moco-incus: rebuild failed for `{name}`; auto-restoring `{snap_name}`"
            )),
            health_msg = shell_quote(&format!(
                "==> moco-incus: running health check for container `{name}`"
            )),
            health_fail_msg = shell_quote(&format!(
                "==> moco-incus: health check failed for `{name}`; auto-restoring `{snap_name}`"
            )),
            restore_warn_msg = shell_quote(&format!(
                "==> moco-incus: WARNING automatic restore of `{snap_name}` failed"
            )),
            ok_msg = shell_quote(&format!(
                "==> moco-incus: update succeeded for `{name}` (snapshot `{snap_name}` retained)"
            )),
        );

        let mut extra_env = vec![
            ("MOCO_INCUS_CONTAINER".to_string(), name.to_string()),
            ("MOCO_INCUS_SNAPSHOT".to_string(), snap_name),
        ];
        if let Some(sha) = target_sha {
            extra_env.push(("MOCO_INCUS_TARGET_SHA".to_string(), sha.to_string()));
        }

        let argv = vec![
            "/bin/sh".to_string(),
            "-u".to_string(),
            "-c".to_string(),
            script,
        ];
        self.start_for_container(name, argv, extra_env)
    }

    /// Invoke `incus list --format json` and parse container statuses.
    ///
    /// Returns [`IncusError::BinaryNotFound`] gracefully when the `incus`
    /// binary is absent on the host.
    pub fn status(&self) -> Result<Vec<ContainerStatus>, IncusError> {
        let bin = self
            .config
            .incus_bin
            .as_deref()
            .unwrap_or_else(|| Path::new("incus"));
        let bin_display = bin.to_string_lossy().into_owned();

        let output = Command::new(bin)
            .args(["list", "--format", "json"])
            .output()
            .map_err(|source| {
                if source.kind() == ErrorKind::NotFound {
                    IncusError::BinaryNotFound {
                        bin: bin_display.clone(),
                    }
                } else {
                    IncusError::Io {
                        bin: bin_display.clone(),
                        source,
                    }
                }
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(IncusError::CommandFailed {
                bin: bin_display,
                status: output.status.code(),
                stderr,
            });
        }

        let stdout = String::from_utf8(output.stdout).map_err(|e| IncusError::Parse {
            detail: format!("non-UTF-8 output from `{bin_display}`: {e}"),
        })?;

        parse_incus_list_json(&stdout, &self.config.self_node_ids)
    }
}

fn validate_identifier(kind: &'static str, value: &str) -> Result<(), IncusError> {
    if value.is_empty()
        || value.len() > MAX_IDENTIFIER_LEN
        || value.starts_with('-')
        || value.starts_with('.')
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(IncusError::InvalidName {
            kind,
            value: value.to_string(),
        });
    }
    Ok(())
}

fn substitute_placeholders(
    template: &[String],
    name: &str,
    target_sha: Option<&str>,
) -> Vec<String> {
    let sha = target_sha.unwrap_or("");
    template
        .iter()
        .map(|part| part.replace("{name}", name).replace("{target_sha}", sha))
        .collect()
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
