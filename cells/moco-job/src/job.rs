use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use facet::Facet;

use crate::audit::Verdict;
use crate::lifecycle::{Lifetime, RestartPolicy};
use crate::scope::Scope;

/// A job's identity — registry-assigned, addressable across a disconnect, and
/// **node-unique**: stable across a restart of the daemon that created it, and
/// non-colliding between two daemons sharing one registry directory. A
/// per-process counter is not a job id.
///
/// The value is opaque; only its uniqueness is contracted. It is minted by the
/// registry, which resolves any collision by exclusive file creation, so
/// uniqueness does not rest on the clock or on pid non-reuse alone.
///
/// implements: job-is-the-unit-not-rpc
/// implements: registry-is-node-state-on-disk
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobId(pub String);

impl JobId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a job was denied.
///
/// implements: approval-is-a-job-state
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum DeniedReason {
    /// A deny rule matched this exact argv.
    Rule,
    /// A human decided against it.
    Decision,
    /// Nobody decided in time — the fail-closed default.
    NoApprover,
    /// Its cwd did not resolve inside the node's allowed root.
    CwdEscape,
    /// The session that asked withdrew it before any verdict.
    Withdrawn,
}

/// The lifecycle state of a job.
///
/// Approval is modeled as job *states*, not a side feature:
/// `pending-approval → running → done | denied | killed | timed-out`.
///
/// implements: job-is-the-unit-not-rpc
/// implements: approval-is-a-job-state
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum JobStatus {
    /// Registered but not spawned: awaiting a human decision.
    PendingApproval,
    Running,
    Done {
        code: i32,
    },
    Killed,
    TimedOut,
    /// Permitted, but it could not be started at all.
    Failed {
        error: String,
    },
    /// Never ran, and never will.
    ///
    /// A struct variant, not a tuple one: a tuple variant wrapping another enum
    /// does not round-trip through Styx (`@Denied@Rule` is not re-readable).
    Denied {
        reason: DeniedReason,
    },
    /// The job ended, but the daemon that owns it now cannot say how.
    ///
    /// This is the honest terminal state of a **re-adopted** job: it is no
    /// longer our child, so there is no exit code to reap — only the fact that
    /// its pid is gone. Reported truthfully rather than fabricating a code or
    /// losing the job. The degraded mode is transient: one restart makes the job
    /// our child again and full fidelity returns.
    ///
    /// implements: registry-is-node-state-on-disk
    /// implements: job-durability-both-kill-vectors
    OutcomeUnknown,
}

impl JobStatus {
    /// A terminal state is any state the job will not leave. A pending job is
    /// *not* terminal — it is waiting on a decision.
    /// Is this job currently executing? The complement of neither `is_terminal`
    /// nor pending — a job awaiting approval is running nothing.
    pub fn is_running(&self) -> bool {
        matches!(self, JobStatus::Running)
    }

    pub fn is_terminal(&self) -> bool {
        !matches!(self, JobStatus::Running | JobStatus::PendingApproval)
    }
}

/// What to run, as an **argument vector** — never a shell string. The daemon
/// spawns the program directly, so shell metacharacters are inert data. This is
/// the structural security decision; it holds regardless of any rule-set.
///
/// implements: argv-not-shell
#[derive(Debug, Clone)]
pub struct JobRequest {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    /// Who owns this job. `None` means "resolve it from `cwd`", which is the
    /// right default for an ad-hoc job: it belongs to the workspace it runs in.
    /// A caller that knows better — a session starting work on behalf of its own
    /// workspace while the job runs elsewhere — says so.
    pub scope: Option<Scope>,
    /// The manifest name this job is declared under, if any.
    pub name: Option<String>,
    /// Whether this is expected to end or to keep running.
    pub lifetime: Lifetime,
    /// What happens when it exits. Meaningful only for a service.
    pub restart: RestartPolicy,
    /// The port the node allocated, if any. Resolved before the spawn.
    pub port: Option<u16>,
    /// The environment variable the port arrives in.
    pub port_env: String,
    /// Whether a human watches this through a pty.
    pub human_view: crate::lens::HumanView,
    /// Variables set for the job on top of the node's environment, in order
    /// (a later name overrides an earlier one). The port variable, when the
    /// node allocates one, is set after these: it is the node's to set.
    pub env: Vec<(String, String)>,
    /// Variables composed in-process by the hosting daemon itself (never
    /// exposed on the wire). Under governance, `JobRegistry::start` accepts
    /// these only when every variable name is in the registry's
    /// `with_allowed_node_env` allowlist; client-supplied `env` stays refused.
    pub(crate) node_env: Vec<(String, String)>,
    /// The declared machine-lens sidecar, relative to the job's directory.
    pub machine_file: String,
    /// What is in it.
    pub machine_format: String,
    /// Advisory resource ceilings. Crossing one is reported, never acted on.
    pub limits: crate::stats::Limits,
    /// Optional execution deadline. A job still running past it lands
    /// `TimedOut` when it is next awaited (`wait` / `run`). v1 has no background
    /// reaper, so a job that is never awaited is not force-expired — a full
    /// job-owned deadline waits for the durability phase.
    pub deadline: Option<Duration>,
}

impl JobRequest {
    pub fn new<I, S>(argv: I, cwd: impl Into<PathBuf>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            argv: argv.into_iter().map(Into::into).collect(),
            cwd: cwd.into(),
            deadline: None,
            scope: None,
            name: None,
            lifetime: Lifetime::OneShot,
            restart: RestartPolicy::Never,
            port: None,
            port_env: String::new(),
            human_view: crate::lens::HumanView::Logs,
            env: Vec::new(),
            node_env: Vec::new(),
            machine_file: String::new(),
            machine_format: String::new(),
            limits: crate::stats::Limits::default(),
        }
    }

    /// Declare advisory resource ceilings.
    ///
    /// Crossing one is **reported and nothing more** — no throttle, no kill.
    /// Enforcement would need cgroup delegation this does not have, and calling
    /// it by the same name as monitoring is how a supervisor ends up killing
    /// the job someone was trying to diagnose.
    pub fn with_limits(mut self, limits: crate::stats::Limits) -> Self {
        self.limits = limits;
        self
    }

    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Declare which workspace owns this job.
    pub fn in_scope(mut self, scope: Scope) -> Self {
        self.scope = Some(scope);
        self
    }

    /// Record the manifest name this job was declared under.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Hand this job an already-allocated port, delivered in `env`.
    pub fn with_port(mut self, port: u16, env: impl Into<String>) -> Self {
        self.port = Some(port);
        self.port_env = env.into();
        self
    }

    /// Set these variables for the job, on top of the node's environment.
    // implements: adhoc-start-carries-env-and-view
    pub fn with_env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = env;
        self
    }

    /// Set hosting-daemon-composed variables for the job (in-process only,
    /// never accepted over the wire). Under governance, `JobRegistry::start`
    /// permits only names explicitly declared via
    /// [`crate::JobRegistry::with_allowed_node_env`].
    pub fn with_node_env(mut self, env: Vec<(String, String)>) -> Self {
        self.node_env = env;
        self
    }

    /// Run this job under a pty, so it draws as it would for a person.
    pub fn with_human_view(mut self, view: crate::lens::HumanView) -> Self {
        self.human_view = view;
        self
    }

    /// Declare the sidecar an agent should read instead of scrollback.
    pub fn with_machine_view(mut self, file: impl Into<String>, format: impl Into<String>) -> Self {
        self.machine_file = file.into();
        self.machine_format = format.into();
        self
    }

    /// Declare what kind of job this is and what happens when it exits.
    pub fn with_lifecycle(mut self, lifetime: Lifetime, restart: RestartPolicy) -> Self {
        self.lifetime = lifetime;
        self.restart = restart;
        self
    }
}

/// An incremental read of a job's output plus its live status — the second
/// property of a job (observable while it runs).
///
/// implements: job-is-the-unit-not-rpc
#[derive(Debug, Clone)]
pub struct Tail {
    pub bytes: Vec<u8>,
    /// Resume here. A **logical** offset: total bytes ever written, not a
    /// position in the file, so compaction cannot silently redirect a caller's
    /// resume point onto different content.
    pub next_offset: u64,
    /// How many bytes were discarded before what you are holding.
    ///
    /// Non-zero means this reader fell behind a bounded scrollback and some
    /// output is gone. Said out loud, because the alternative is a caller
    /// quietly missing the very lines it was polling for.
    pub skipped: u64,
    pub status: JobStatus,
}

/// A job's terminal record — the fourth property of a job, and **self-
/// describing**: it says where it ran and under what authority, so the agent
/// never has to guess whether a relative cwd landed where it meant or whether an
/// unmatched command was auto-allowed or approved once.
///
/// `verdict` here is the *same* value written to the audit record — one source
/// of truth, not a parallel one.
///
/// implements: job-is-the-unit-not-rpc
/// implements: agent-self-sufficiency
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub status: JobStatus,
    /// The authority this job resolved under.
    pub verdict: Verdict,
    /// The absolute, symlink-resolved directory it was confined to.
    pub resolved_cwd: PathBuf,
}

impl Outcome {
    /// The exit code, if the job exited normally.
    pub fn code(&self) -> Option<i32> {
        match self.status {
            JobStatus::Done { code } => Some(code),
            _ => None,
        }
    }
}
