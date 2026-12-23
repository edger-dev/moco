//! The job substrate's remote surface: bytes in, bytes out.
//!
//! This is what a daemon exposes when it offers the job substrate over a
//! transport — and deliberately **nothing more than bytes**. The engine names no
//! transport type and links no transport crate, so it can be hosted by whatever
//! daemon already exists rather than requiring one of its own. The adapter that
//! registers this with a particular daemon lives with that daemon's assembly,
//! not here.
//!
//! Owning both sides of the encoding is also what makes a version mismatch
//! between components a non-event: only bytes cross the boundary, never a
//! `Facet`-derived type.
//!
//! implements: job-connector-is-engine-owned-byte-dispatch
//! implements: job-substrate-is-a-moco-cell-layer

use std::path::PathBuf;
use std::time::Duration;

use facet::Facet;

use crate::error::JobError;
use crate::job::{JobId, JobRequest, JobStatus};
use crate::registry::JobRegistry;
use crate::rules::Decision;
use crate::scope::{Caller, Scope};

/// Who is asking, on the wire.
///
/// The caller sends **where it is**, not what that means: turning a directory
/// into a workspace is the engine's rule, and a second caller would need the
/// same one. `Console` is spelled out rather than implied by an absent field,
/// so global authority is always something a caller claimed.
///
/// implements: reads-global-writes-own-workspace
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum WireCaller {
    /// A session, identified by the directory it is running in.
    Session { cwd: String },
    /// The human console, acting globally.
    Console,
}

impl WireCaller {
    /// Resolve to the engine's notion of a caller.
    pub fn resolve(&self) -> Caller {
        match self {
            WireCaller::Session { cwd } => Caller::Scoped(Scope::resolve(cwd)),
            WireCaller::Console => Caller::Console,
        }
    }
}

/// Start a job.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StartRequest {
    pub argv: Vec<String>,
    /// Where the job runs; empty means the node's default directory (its
    /// allowed root when governed), for a caller that cannot name a path on
    /// this machine.
    pub cwd: String,
    /// Execution deadline in milliseconds; 0 means unbounded.
    pub deadline_ms: u64,
    /// Who is asking. The job is owned by that caller's workspace.
    pub caller: WireCaller,
    /// Variables set for the job on top of the node's environment, in order;
    /// a later name overrides an earlier one.
    #[facet(default)]
    pub env: Vec<EnvVar>,
    /// `Logs` (the default) or `Terminal`, as in a declaration.
    #[facet(default)]
    pub human_view: crate::lens::HumanView,
}

/// One environment variable for a job.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
}

/// The id a started job was given.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StartReply {
    pub id: String,
    /// How many environment variables were set (stub).
    #[facet(default)]
    pub env_set: u32,
    /// The view the job was started under (stub).
    #[facet(default)]
    pub human_view: crate::lens::HumanView,
}

/// Read a job's output from an offset.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct TailRequest {
    pub id: String,
    pub offset: u64,
}

/// Output plus the job's live status.
///
/// `bytes` is carried verbatim rather than as text: scrollback is whatever the
/// process wrote, and lossily converting it here would corrupt exactly the
/// output someone is reading to debug. (It costs roughly four characters per
/// byte in this encoding — a real cost, and a purely local one to change, since
/// both sides of this codec are the engine's.)
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct TailReply {
    pub bytes: Vec<u8>,
    pub next_offset: u64,
    /// Bytes discarded before these, because the scrollback is bounded.
    /// Non-zero means this reader fell behind and some output is gone.
    pub skipped: u64,
    pub status: JobStatus,
}

/// Read a job through its machine lens.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct MachineRequest {
    pub id: String,
    pub offset: u64,
}

/// The machine view, or scrollback with a label saying so.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct MachineReply {
    pub source: crate::lens::LensSource,
    pub format: String,
    pub bytes: Vec<u8>,
    pub next_offset: u64,
}

/// Read a job's current screen.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ScreenRequest {
    pub id: String,
}

/// The visible grid, and whether it was observed or reconstructed.
///
/// The screen travels as **bytes**, like scrollback and the machine view. Not a
/// stylistic choice: a `String` holding newlines is encoded as a heredoc and
/// does not survive the round trip, so a multi-line screen — which is every
/// screen — came back empty. Bytes are what every other payload on this wire
/// already uses, and they are what is proven to work.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ScreenReply {
    pub source: crate::lens::ScreenSource,
    pub rows: u16,
    pub cols: u16,
    pub bytes: Vec<u8>,
}

/// Type bytes into a terminal job.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct InputRequest {
    pub id: String,
    pub bytes: Vec<u8>,
    /// Who is typing: input is a write, scoped to the caller's workspace.
    pub caller: WireCaller,
}

/// Input accepted.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct InputReply {
    pub written: u64,
}

/// Read a job's recent resource history.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatsRequest {
    pub id: String,
}

/// What a job has been consuming, and what it was declared to be allowed.
///
/// A breach here is **information**. Nothing on either side of this wire acts
/// on it.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatsReply {
    pub samples: Vec<crate::stats::Sample>,
    pub limits: crate::stats::Limits,
    pub breach: crate::stats::Breach,
}

/// Wait for a job to reach a terminal state.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct WaitRequest {
    pub id: String,
}

/// A job's terminal record, echoing where it ran and under what authority.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct WaitReply {
    pub status: JobStatus,
    pub verdict: crate::audit::Verdict,
    pub resolved_cwd: String,
}

/// Start the job a workspace declares under `name`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StartNamedRequest {
    pub name: String,
    pub caller: WireCaller,
    /// The name is one of the node's own recipes, not the caller's
    /// workspace's. Absent (an older caller) means the workspace.
    ///
    /// implements: 7735b6fcb04483f5bb958b825bd6e7057146db208d5f5e5b9da25d4ad9dcff01
    #[facet(default)]
    pub node_recipe: bool,
}

/// List the node's own recipes.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RecipesRequest {}

/// One of the node's recipes: what it runs, where, and what it is for.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RecipeSummary {
    pub name: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub about: String,
    pub lifetime: crate::lifecycle::Lifetime,
}

/// The node's recipes, in manifest order.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RecipesReply {
    pub recipes: Vec<RecipeSummary>,
}

/// Stop a declared job and start it from its current declaration.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RestartRequest {
    pub id: String,
    pub caller: WireCaller,
}

/// Start this workspace's `session` entries that are not already running.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct EnsureRequest {
    pub caller: WireCaller,
}

/// The ids `ensure` started. Empty means everything declared was already up,
/// which is the normal answer on a re-run.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct EnsureReply {
    pub started: Vec<String>,
}

/// Remove terminal entries.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ClearRequest {
    pub caller: WireCaller,
}

/// How many tombstones went.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ClearReply {
    pub removed: u64,
}

/// Terminate a job.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct KillRequest {
    pub id: String,
    /// Who is asking. A job owned by another workspace is refused.
    pub caller: WireCaller,
}

/// Acknowledgement that a kill was requested.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct KillReply {
    pub id: String,
}

/// One job in a listing.
///
/// Carries its owner: reads are node-global, so a listing shows other
/// workspaces' jobs, and a caller needs to see which are its own.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct JobSummary {
    pub id: String,
    pub status: JobStatus,
    pub scope: Scope,
    /// The declaration it came from; empty for an ad-hoc job.
    pub name: String,
    /// The port the node gave it; 0 for none. Visible here rather than only in
    /// the child's environment, so it is possible to say which checkout's
    /// server is on which port.
    pub port: u16,
    /// Handed over rather than started here.
    pub external: bool,
    /// How many times the supervisor has brought it back.
    pub restarts: u64,
    /// Exactly the argv it ran, or would run — the corrected one once an
    /// approval edited it.
    ///
    /// implements: a-job-listing-says-what-each-job-runs
    pub argv: Vec<String>,
    /// The directory it runs in — the requested one while it waits for a
    /// verdict, the confined one once it runs.
    pub cwd: String,
    /// The authority it resolved under, so far.
    pub verdict: crate::Verdict,
    /// Seconds its current phase has lasted: waiting for a verdict, or since
    /// it was spawned (counted from re-adoption after a daemon restart); 0
    /// once it has ended.
    pub phase_s: u64,
}

/// A human's verdict on a job awaiting approval.
///
/// implements: four-verdicts-exact-argv
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WireVerdict {
    AllowOnce,
    AllowAlways,
    DenyOnce,
    DenyAlways,
}

/// Answer the gate for one pending job. The console's alone.
///
/// implements: intervention-is-the-only-human-write
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct DecideRequest {
    pub id: String,
    pub verdict: WireVerdict,
    /// A corrected argv to run instead (allow verdicts only); empty for none.
    #[facet(default)]
    pub edited_argv: Vec<String>,
    pub caller: WireCaller,
}

/// What the verdict led to. A verdict can be accepted and still run
/// nothing — one past the approval window, or an edit a deny rule forbids —
/// so the reply says where the job ended up, not merely that it was heard.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct DecideReply {
    pub id: String,
    pub status: JobStatus,
    pub verdict: crate::audit::Verdict,
}

/// What a start of this argv in this directory would meet — read-only.
///
/// implements: agent-self-sufficiency
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PreflightRequest {
    pub argv: Vec<String>,
    /// Where the job runs; empty means the node's default directory (its
    /// allowed root when governed), for a caller that cannot name a path on
    /// this machine.
    pub cwd: String,
}

/// Every problem a start would meet, at once. Empty strings mean none.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PreflightReply {
    pub disposition: crate::rules::Disposition,
    /// Where `argv[0]` resolves on the daemon's PATH; empty when it does not.
    pub program: String,
    pub effective_path: String,
    /// Where the job would run; empty when the cwd was refused.
    pub resolved_cwd: String,
    pub cwd_error: String,
}

/// List the jobs awaiting a verdict.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PendingRequest {}

/// One job awaiting a verdict: what a human needs to answer it.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PendingJob {
    pub id: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub scope: Scope,
    /// How long it has waited, and how long until it fails closed.
    pub waited_ms: u64,
    pub left_ms: u64,
}

/// The jobs awaiting a verdict, oldest first.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct PendingReply {
    pub jobs: Vec<PendingJob>,
}

/// Every job this registry knows about.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ListReply {
    pub jobs: Vec<JobSummary>,
}

/// Why a dispatched call could not be answered.
#[derive(Debug)]
pub enum WireError {
    /// No such method on this surface.
    UnknownMethod(String),
    /// The request bytes could not be read as this method's request type.
    ///
    /// Distinct from a job failure on purpose: a request nobody can read has
    /// not been attempted, and reporting it as a failed job would blame the
    /// wrong thing.
    Request { method: String, detail: String },
    /// The reply could not be encoded — an engine-side fault, not the caller's.
    Reply { method: String, detail: String },
    /// The engine ran the call and it failed.
    Job(JobError),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::UnknownMethod(method) => write!(
                f,
                "unknown method `{method}` on the job connector; \
                 known methods are: {}",
                METHODS.join(", ")
            ),
            WireError::Request { method, detail } => {
                write!(f, "could not decode the request for `{method}`: {detail}")
            }
            WireError::Reply { method, detail } => {
                write!(f, "could not encode the reply for `{method}`: {detail}")
            }
            WireError::Job(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<JobError> for WireError {
    fn from(e: JobError) -> Self {
        WireError::Job(e)
    }
}

/// Encode a wire value to compact single-line Styx expression bytes.
///
/// Uses a dedicated compact serializer rather than `facet_styx::to_string_compact`
/// so multi-line strings (such as shell scripts in `StartRequest.argv` or
/// `JobSummary.argv`) and heavily-escaped strings are ALWAYS encoded as quoted
/// strings — never as inline heredocs (`<<TEXT\n...\nTEXT`) or raw strings
/// (`r#"..."#`), which `facet_styx::from_str_expr` fails to round-trip.
pub fn encode<T: Facet<'static>>(value: &T) -> Result<Vec<u8>, String> {
    let mut serializer = CompactWireSerializer::new();
    facet_format::serialize_root(&mut serializer, facet_reflect::Peek::new(value))
        .map_err(|e| e.to_string())?;
    Ok(serializer.finish())
}

#[derive(Debug)]
struct WireSerializeError(&'static str);

impl std::fmt::Display for WireSerializeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for WireSerializeError {}

#[derive(Debug, Clone, Copy)]
enum WireContainer {
    Struct { first: bool },
    Seq { first: bool },
}

/// Compact, always-single-line Styx expression serializer for wire payloads.
struct CompactWireSerializer {
    out: Vec<u8>,
    stack: Vec<WireContainer>,
    skip_next_before_value: bool,
    just_wrote_tag: bool,
    next_variant_is_unit: bool,
}

impl CompactWireSerializer {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            stack: Vec::new(),
            skip_next_before_value: false,
            just_wrote_tag: false,
            next_variant_is_unit: false,
        }
    }

    fn finish(self) -> Vec<u8> {
        self.out
    }

    fn before_value(&mut self) {
        if self.skip_next_before_value {
            self.skip_next_before_value = false;
            if let Some(WireContainer::Seq { first }) = self.stack.last_mut() {
                *first = false;
            }
            return;
        }
        if let Some(WireContainer::Seq { first }) = self.stack.last_mut() {
            if !*first {
                self.out.push(b' ');
            }
            *first = false;
        }
    }

    fn write_scalar_string(&mut self, s: &str) {
        if can_be_bare_value(s) {
            self.out.extend_from_slice(s.as_bytes());
        } else {
            self.write_quoted_string(s);
        }
    }

    fn write_quoted_string(&mut self, s: &str) {
        self.out.push(b'"');
        for c in s.chars() {
            match c {
                '"' => self.out.extend_from_slice(b"\\\""),
                '\\' => self.out.extend_from_slice(b"\\\\"),
                '\n' => self.out.extend_from_slice(b"\\n"),
                '\r' => self.out.extend_from_slice(b"\\r"),
                '\t' => self.out.extend_from_slice(b"\\t"),
                c if c.is_ascii_control() => {
                    use std::io::Write as _;
                    let _ = write!(self.out, "\\u{{{:04x}}}", c as u32);
                }
                c => {
                    let mut buf = [0u8; 4];
                    self.out
                        .extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                }
            }
        }
        self.out.push(b'"');
    }

    fn write_bytes_hex(&mut self, bytes: &[u8]) {
        self.out.push(b'"');
        for &byte in bytes {
            let hex = |d: u8| if d < 10 { b'0' + d } else { b'a' + (d - 10) };
            self.out.push(hex(byte >> 4));
            self.out.push(hex(byte & 0x0f));
        }
        self.out.push(b'"');
    }
}

fn can_be_bare_key(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with("//")
        && !s.starts_with("r#")
        && !s.starts_with("r\"")
        && !s.starts_with("<<")
        && !s.chars().any(|c| {
            matches!(c, '{' | '}' | '(' | ')' | ',' | '"' | '=' | '@')
                || c.is_whitespace()
                || c.is_ascii_control()
        })
}

fn can_be_bare_value(s: &str) -> bool {
    can_be_bare_key(s)
        && !matches!(s, "true" | "false" | "null")
        && s.parse::<i64>().is_err()
        && s.parse::<u64>().is_err()
        && s.parse::<f64>().is_err()
}

impl facet_format::FormatSerializer for CompactWireSerializer {
    type Error = WireSerializeError;

    fn begin_struct(&mut self) -> Result<(), Self::Error> {
        self.just_wrote_tag = false;
        self.before_value();
        self.out.push(b'{');
        self.stack.push(WireContainer::Struct { first: true });
        Ok(())
    }

    fn field_key(&mut self, key: &str) -> Result<(), Self::Error> {
        self.skip_next_before_value = false;
        self.just_wrote_tag = false;
        match self.stack.last_mut() {
            Some(WireContainer::Struct { first }) => {
                if !*first {
                    self.out.extend_from_slice(b", ");
                }
                *first = false;
            }
            _ => return Err(WireSerializeError("field_key called outside of struct")),
        }
        if can_be_bare_key(key) {
            self.out.extend_from_slice(key.as_bytes());
        } else {
            self.write_quoted_string(key);
        }
        self.out.push(b' ');
        Ok(())
    }

    fn end_struct(&mut self) -> Result<(), Self::Error> {
        self.skip_next_before_value = false;
        self.just_wrote_tag = false;
        match self.stack.pop() {
            Some(WireContainer::Struct { .. }) => {
                self.out.push(b'}');
                Ok(())
            }
            _ => Err(WireSerializeError(
                "end_struct called without matching begin_struct",
            )),
        }
    }

    fn begin_seq(&mut self) -> Result<(), Self::Error> {
        self.just_wrote_tag = false;
        self.before_value();
        self.out.push(b'(');
        self.stack.push(WireContainer::Seq { first: true });
        Ok(())
    }

    fn end_seq(&mut self) -> Result<(), Self::Error> {
        self.skip_next_before_value = false;
        self.just_wrote_tag = false;
        match self.stack.pop() {
            Some(WireContainer::Seq { .. }) => {
                self.out.push(b')');
                Ok(())
            }
            _ => Err(WireSerializeError(
                "end_seq called without matching begin_seq",
            )),
        }
    }

    fn scalar(&mut self, scalar: facet_format::ScalarValue<'_>) -> Result<(), Self::Error> {
        self.just_wrote_tag = false;
        self.before_value();
        match scalar {
            facet_format::ScalarValue::Unit | facet_format::ScalarValue::Null => {
                self.out.push(b'@');
            }
            facet_format::ScalarValue::Bool(v) => {
                self.out
                    .extend_from_slice(if v { b"true" } else { b"false" });
            }
            facet_format::ScalarValue::Char(c) => {
                let mut buf = [0u8; 4];
                self.write_scalar_string(c.encode_utf8(&mut buf));
            }
            facet_format::ScalarValue::I64(v) => {
                self.out.extend_from_slice(v.to_string().as_bytes());
            }
            facet_format::ScalarValue::U64(v) => {
                self.out.extend_from_slice(v.to_string().as_bytes());
            }
            facet_format::ScalarValue::I128(v) => {
                self.out.extend_from_slice(v.to_string().as_bytes());
            }
            facet_format::ScalarValue::U128(v) => {
                self.out.extend_from_slice(v.to_string().as_bytes());
            }
            facet_format::ScalarValue::F64(v) => {
                self.out.extend_from_slice(v.to_string().as_bytes());
            }
            facet_format::ScalarValue::Str(s) => {
                self.write_scalar_string(&s);
            }
            facet_format::ScalarValue::Bytes(bytes) => {
                self.write_bytes_hex(&bytes);
            }
        }
        Ok(())
    }

    fn serialize_none(&mut self) -> Result<(), Self::Error> {
        if self.just_wrote_tag {
            self.just_wrote_tag = false;
            self.skip_next_before_value = false;
            return Ok(());
        }
        self.before_value();
        self.out.push(b'@');
        Ok(())
    }

    fn variant_metadata(&mut self, variant: &'static facet::Variant) -> Result<(), Self::Error> {
        self.next_variant_is_unit = variant.data.kind == facet::StructKind::Unit;
        Ok(())
    }

    fn write_variant_tag(&mut self, variant_name: &str) -> Result<bool, Self::Error> {
        self.before_value();
        self.out.push(b'@');
        self.out.extend_from_slice(variant_name.as_bytes());
        if self.next_variant_is_unit {
            self.next_variant_is_unit = false;
            self.skip_next_before_value = false;
            self.just_wrote_tag = false;
        } else {
            self.skip_next_before_value = true;
            self.just_wrote_tag = true;
        }
        Ok(true)
    }

    fn begin_struct_after_tag(&mut self) -> Result<(), Self::Error> {
        self.skip_next_before_value = false;
        self.just_wrote_tag = false;
        self.out.push(b'{');
        self.stack.push(WireContainer::Struct { first: true });
        Ok(())
    }

    fn begin_seq_after_tag(&mut self) -> Result<(), Self::Error> {
        self.skip_next_before_value = false;
        self.just_wrote_tag = false;
        self.out.push(b'(');
        self.stack.push(WireContainer::Seq { first: true });
        Ok(())
    }
}

/// Decode a wire value from bytes.
///
/// Records are braced *expressions*, not document roots, so they are read with
/// `from_str_expr`.
pub fn decode<T: Facet<'static>>(bytes: &[u8]) -> Result<T, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    facet_styx::from_str_expr::<T>(text.trim()).map_err(|e| e.to_string())
}

fn read<T: Facet<'static>>(method: &str, bytes: &[u8]) -> Result<T, WireError> {
    decode(bytes).map_err(|detail| WireError::Request {
        method: method.to_string(),
        detail,
    })
}

fn write<T: Facet<'static>>(method: &str, value: &T) -> Result<Vec<u8>, WireError> {
    encode(value).map_err(|detail| WireError::Reply {
        method: method.to_string(),
        detail,
    })
}

/// Dispatch one call against a registry.
///
/// An unrecognised method is **refused, never ignored**: a caller must never be
/// able to believe work happened when it did not.
pub fn dispatch(
    registry: &JobRegistry,
    method: &str,
    request: &[u8],
) -> Result<Vec<u8>, WireError> {
    match method {
        "start" => {
            let req: StartRequest = read(method, request)?;
            // A name that cannot be one is refused here, not passed on to the
            // spawn to mean something else (`A=B` reads as `A` set to `B=…`).
            for var in &req.env {
                if var.name.is_empty() || var.name.contains(['=', '\0']) || var.value.contains('\0')
                {
                    return Err(WireError::Request {
                        method: method.to_string(),
                        detail: format!(
                            "environment variable {:?}: a name must be non-empty with no '=' \
                             or NUL, a value must hold no NUL",
                            var.name
                        ),
                    });
                }
            }
            let applied_env = u32::try_from(req.env.len()).unwrap_or(u32::MAX);
            let applied_view = req.human_view;
            let mut job = JobRequest::new(req.argv, PathBuf::from(req.cwd))
                .with_env(req.env.into_iter().map(|v| (v.name, v.value)).collect())
                .with_human_view(req.human_view);
            if req.deadline_ms > 0 {
                job = job.with_deadline(Duration::from_millis(req.deadline_ms));
            }
            // The job belongs to the caller's workspace. The console starts
            // nothing on anyone's behalf, so its jobs fall back to the workspace
            // the job runs in.
            if let Caller::Scoped(scope) = req.caller.resolve() {
                job = job.in_scope(scope);
            }
            let id = registry.start(job)?;
            write(
                method,
                &StartReply {
                    id: id.0,
                    env_set: applied_env,
                    human_view: applied_view,
                },
            )
        }
        "input" => {
            let req: InputRequest = read(method, request)?;
            registry.input(&JobId(req.id), &req.bytes, &req.caller.resolve())?;
            write(
                method,
                &InputReply {
                    written: req.bytes.len() as u64,
                },
            )
        }
        "tail" => {
            let req: TailRequest = read(method, request)?;
            let tail = registry.tail(&JobId(req.id), req.offset)?;
            write(
                method,
                &TailReply {
                    bytes: tail.bytes,
                    next_offset: tail.next_offset,
                    skipped: tail.skipped,
                    status: tail.status,
                },
            )
        }
        "screen" => {
            let req: ScreenRequest = read(method, request)?;
            let out = registry.screen(&JobId(req.id))?;
            write(
                method,
                &ScreenReply {
                    source: out.source,
                    rows: out.rows,
                    cols: out.cols,
                    bytes: out.text.into_bytes(),
                },
            )
        }
        "stats" => {
            let req: StatsRequest = read(method, request)?;
            let out = registry.stats(&JobId(req.id))?;
            write(
                method,
                &StatsReply {
                    samples: out.samples,
                    limits: out.limits,
                    breach: out.breach,
                },
            )
        }
        "machine" => {
            let req: MachineRequest = read(method, request)?;
            let out = registry.machine(&JobId(req.id), req.offset)?;
            write(
                method,
                &MachineReply {
                    source: out.source,
                    format: out.format,
                    bytes: out.bytes,
                    next_offset: out.next_offset,
                },
            )
        }
        "wait" => {
            let req: WaitRequest = read(method, request)?;
            let outcome = registry.wait(&JobId(req.id))?;
            write(
                method,
                &WaitReply {
                    status: outcome.status,
                    verdict: outcome.verdict,
                    resolved_cwd: outcome.resolved_cwd.to_string_lossy().into_owned(),
                },
            )
        }
        "start_named" => {
            let req: StartNamedRequest = read(method, request)?;
            let caller = req.caller.resolve();
            let id = if req.node_recipe {
                registry.start_recipe(&req.name, &caller)?
            } else {
                registry.start_named(&req.name, &caller)?
            };
            write(
                method,
                &StartReply {
                    id: id.0,
                    env_set: 0,
                    human_view: Default::default(),
                },
            )
        }
        "recipes" => {
            let _: RecipesRequest = read(method, request)?;
            let recipes = registry
                .recipes()?
                .into_iter()
                .map(|e| RecipeSummary {
                    name: e.name,
                    argv: e.argv,
                    cwd: e.cwd,
                    about: e.about,
                    lifetime: e.lifetime,
                })
                .collect();
            write(method, &RecipesReply { recipes })
        }
        "restart" => {
            let req: RestartRequest = read(method, request)?;
            let id = registry.restart(&JobId(req.id), &req.caller.resolve())?;
            write(
                method,
                &StartReply {
                    id: id.0,
                    env_set: 0,
                    human_view: Default::default(),
                },
            )
        }
        "ensure" => {
            let req: EnsureRequest = read(method, request)?;
            let started = registry.ensure(&req.caller.resolve())?;
            write(
                method,
                &EnsureReply {
                    started: started.into_iter().map(|id| id.0).collect(),
                },
            )
        }
        "clear" => {
            let req: ClearRequest = read(method, request)?;
            let removed = registry.clear(&req.caller.resolve())? as u64;
            write(method, &ClearReply { removed })
        }
        "kill" => {
            let req: KillRequest = read(method, request)?;
            registry.kill(&JobId(req.id.clone()), &req.caller.resolve())?;
            write(method, &KillReply { id: req.id })
        }
        "list" => {
            let jobs = registry
                .list()
                .into_iter()
                .map(|(id, status)| JobSummary {
                    scope: registry.scope_of(&id).unwrap_or(Scope::System),
                    name: registry.name_of(&id).unwrap_or_default(),
                    port: registry.port_of(&id).unwrap_or(0),
                    external: registry.is_external(&id),
                    restarts: registry.restarts_of(&id),
                    argv: registry.argv_of(&id).unwrap_or_default(),
                    cwd: registry
                        .cwd_of(&id)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    verdict: registry
                        .verdict_of(&id)
                        .unwrap_or(crate::Verdict::Ungoverned),
                    phase_s: registry.phase_of(&id).map_or(0, |d| d.as_secs()),
                    id: id.0,
                    status,
                })
                .collect();
            write(method, &ListReply { jobs })
        }
        "decide" => {
            let req: DecideRequest = read(method, request)?;
            let edited = (!req.edited_argv.is_empty()).then_some(req.edited_argv);
            let decision = match req.verdict {
                WireVerdict::AllowOnce => Decision::AllowOnce {
                    edited_argv: edited,
                },
                WireVerdict::AllowAlways => Decision::AllowAlways {
                    edited_argv: edited,
                },
                WireVerdict::DenyOnce | WireVerdict::DenyAlways if edited.is_some() => {
                    return Err(WireError::Request {
                        method: method.to_string(),
                        detail: "an edited argv goes with an allow verdict, not a deny".into(),
                    });
                }
                WireVerdict::DenyOnce => Decision::DenyOnce,
                WireVerdict::DenyAlways => Decision::DenyAlways,
            };
            let id = JobId(req.id.clone());
            registry.decide_as(&id, decision, &req.caller.resolve())?;
            let status = registry.tail(&id, u64::MAX)?.status;
            let verdict = registry
                .verdict_of(&id)
                .ok_or_else(|| JobError::NotFound(id.clone()))?;
            write(
                method,
                &DecideReply {
                    id: req.id,
                    status,
                    verdict,
                },
            )
        }
        "preflight" => {
            let req: PreflightRequest = read(method, request)?;
            let out = registry.preflight(&req.argv, std::path::Path::new(&req.cwd));
            let text = |p: Option<PathBuf>| p.map(|p| p.to_string_lossy().into_owned());
            write(
                method,
                &PreflightReply {
                    disposition: out.disposition,
                    program: text(out.program).unwrap_or_default(),
                    effective_path: out.effective_path,
                    resolved_cwd: text(out.resolved_cwd).unwrap_or_default(),
                    cwd_error: out.cwd_error.unwrap_or_default(),
                },
            )
        }
        "pending" => {
            let _: PendingRequest = read(method, request)?;
            let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
            let jobs = registry
                .pending()
                .into_iter()
                .map(|p| PendingJob {
                    id: p.id.0,
                    argv: p.argv,
                    cwd: p.cwd.to_string_lossy().into_owned(),
                    scope: p.scope,
                    waited_ms: ms(p.waited),
                    left_ms: ms(p.left),
                })
                .collect();
            write(method, &PendingReply { jobs })
        }
        other => Err(WireError::UnknownMethod(other.to_string())),
    }
}

/// The methods this surface answers, in a stable order.
///
/// `decide` is here as `input` is: the human's write, answered for the console
/// caller only — the engine refuses it for any session.
///
/// implements: intervention-is-the-only-human-write
pub const METHODS: &[&str] = &[
    "start",
    "start_named",
    "recipes",
    "restart",
    "ensure",
    "clear",
    "tail",
    "machine",
    "screen",
    "stats",
    "wait",
    "kill",
    "input",
    "list",
    "decide",
    "preflight",
    "pending",
];

// `adopt` is deliberately **not** here. Handing the supervisor an arbitrary pid
// is a node-level act — a peer registering itself, or the daemon handing over
// itself at startup — not something an agent should be able to ask for. It stays
// an in-process method until there is a caller with the standing to use it.
//
// implements: adopt-is-readopt-parameterized

#[cfg(test)]
#[allow(clippy::expect_used, reason = "unit tests fail fast on wire errors")]
mod tests {
    use super::*;
    use crate::audit::Verdict;
    use crate::lens::HumanView;

    fn sample_moco_nix_script() -> String {
        [
            "set -eu",
            "echo '==> moco-nix: build: nixos-rebuild build --flake /etc/nixos'",
            "'nixos-rebuild' 'build' '--flake' '/etc/nixos'",
            "echo '==> moco-nix: switch: nixos-rebuild switch --flake /etc/nixos'",
            "'nixos-rebuild' 'switch' '--flake' '/etc/nixos'",
        ]
        .join("\n")
    }

    fn sample_moco_incus_script() -> String {
        concat!(
            "set -u\n",
            "echo '==> moco-incus: snapshot `web-1` -> `pre-update-1700000000`'\n",
            "'incus' 'snapshot' 'create' 'web-1' 'pre-update-1700000000'\n",
            "if [ $? -ne 0 ]; then\n",
            "  echo '==> moco-incus: snapshot failed; aborting'\n",
            "  exit 1\n",
            "fi\n",
            "if ! 'rebuild-script' 'web-1'; then\n",
            "  echo \"restore \\\"pre-update-1700000000\\\"\"\n",
            "  'incus' 'snapshot' 'restore' 'web-1' 'pre-update-1700000000'\n",
            "  exit 1\n",
            "fi\n",
        )
        .to_string()
    }

    #[test]
    fn start_request_round_trips_multiline_and_special_scripts() {
        let scripts = vec![
            sample_moco_nix_script(),
            sample_moco_incus_script(),
            "line1\nline2\nline3".to_string(),
            "line1\r\nline2\rline3\twith\\backslash and \"double\" and 'single' quotes\n"
                .to_string(),
            "<<TEXT\nbody with TEXT and END and HEREDOC and DOC and STR and CONTENT\nTEXT\n"
                .to_string(),
            "echo \"a\" \"b\" \"c\" \"d\"".to_string(),
            "r#\"raw-looking\"# and //comment and true and 42".to_string(),
        ];

        for script in scripts {
            let req = StartRequest {
                argv: vec!["/bin/sh".into(), "-eu".into(), "-c".into(), script.clone()],
                cwd: "/tmp/work".into(),
                deadline_ms: 30_000,
                caller: WireCaller::Session {
                    cwd: "/tmp/work".into(),
                },
                env: vec![EnvVar {
                    name: "SCRIPT_BODY".into(),
                    value: script.clone(),
                }],
                human_view: HumanView::Logs,
            };

            let encoded = encode(&req).expect("encode StartRequest");
            assert!(
                !encoded.contains(&b'\n'),
                "compact wire encoding must stay single-line (no heredocs), got: {}",
                String::from_utf8_lossy(&encoded)
            );
            let decoded: StartRequest = decode(&encoded).expect("decode StartRequest");
            assert_eq!(decoded, req, "round-trip mismatch for script: {script:?}");
        }
    }

    #[test]
    fn list_reply_round_trips_multiline_job_argv() {
        let reply = ListReply {
            jobs: vec![
                JobSummary {
                    id: "job-nix-1".into(),
                    status: JobStatus::Running,
                    scope: Scope::System,
                    name: String::new(),
                    port: 0,
                    external: false,
                    restarts: 0,
                    argv: vec![
                        "/bin/sh".into(),
                        "-eu".into(),
                        "-c".into(),
                        sample_moco_nix_script(),
                    ],
                    cwd: "/etc/nixos".into(),
                    verdict: Verdict::Ungoverned,
                    phase_s: 12,
                },
                JobSummary {
                    id: "job-incus-2".into(),
                    status: JobStatus::Done { code: 0 },
                    scope: Scope::System,
                    name: "incus-update".into(),
                    port: 0,
                    external: false,
                    restarts: 1,
                    argv: vec![
                        "/bin/sh".into(),
                        "-u".into(),
                        "-c".into(),
                        sample_moco_incus_script(),
                    ],
                    cwd: "/var/lib/incus".into(),
                    verdict: Verdict::Ungoverned,
                    phase_s: 0,
                },
                JobSummary {
                    id: "job-edge-3".into(),
                    status: JobStatus::Failed {
                        error: "boom\non\nlines\r\n\"quoted\"\\<<TEXT".into(),
                    },
                    scope: Scope::System,
                    name: String::new(),
                    port: 0,
                    external: false,
                    restarts: 0,
                    argv: vec![
                        "/bin/sh".into(),
                        "-c".into(),
                        "<<TEXT\nfoo\r\nbar\nTEXT".into(),
                    ],
                    cwd: "/tmp".into(),
                    verdict: Verdict::Ungoverned,
                    phase_s: 3,
                },
            ],
        };

        let encoded = encode(&reply).expect("encode ListReply");
        assert!(
            !encoded.contains(&b'\n'),
            "compact wire encoding must not emit inline heredocs: {}",
            String::from_utf8_lossy(&encoded)
        );
        let decoded: ListReply = decode(&encoded).expect("decode ListReply");
        assert_eq!(decoded, reply);
    }
}
