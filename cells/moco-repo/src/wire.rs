//! Byte-dispatch wire surface for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b
//! implements: d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132@d8c719b012145b9b307e8d027ee7dd62c47adcbf2160d6c2cca6691e5bee5132
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use facet::Facet;

use crate::engine::RepoEngine;
use crate::error::RepoError;
use crate::schema::RepoStatus;
pub use crate::schema::SyncReply;

/// Methods answered by the `moco-repo` wire surface.
pub const METHODS: &[&str] = &["status", "fetch", "sync", "set_auto_sync"];

/// Request payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusRequest {}

/// Reply payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusReply {
    pub repos: Vec<RepoStatus>,
}

/// Request payload for `fetch`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub name: Option<String>,
}

/// Reply payload for `fetch`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct FetchReply {
    pub repos: Vec<RepoStatus>,
}

/// Request payload for `sync`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SyncRequest {
    pub name: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub target_sha: Option<String>,
}

/// Request payload for `set_auto_sync`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SetAutoSyncRequest {
    pub name: String,
    pub enabled: bool,
}

/// Reply payload for `set_auto_sync`.
pub type SetAutoSyncReply = RepoStatus;

/// Why a dispatched `moco-repo` wire call could not be answered.
#[derive(Debug)]
pub enum WireError {
    UnknownMethod(String),
    Request { method: String, detail: String },
    Reply { method: String, detail: String },
    Repo(RepoError),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::UnknownMethod(method) => write!(
                f,
                "unknown method `{method}` on the repo connector; known methods are: {}",
                METHODS.join(", ")
            ),
            WireError::Request { method, detail } => {
                write!(f, "could not decode the request for `{method}`: {detail}")
            }
            WireError::Reply { method, detail } => {
                write!(f, "could not encode the reply for `{method}`: {detail}")
            }
            WireError::Repo(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<RepoError> for WireError {
    fn from(e: RepoError) -> Self {
        WireError::Repo(e)
    }
}

/// Encode a wire value to Styx compact bytes.
pub fn encode<T: Facet<'static>>(value: &T) -> Result<Vec<u8>, String> {
    facet_styx::to_string_compact(value)
        .map(String::into_bytes)
        .map_err(|e| e.to_string())
}

/// Decode a wire value from Styx expression bytes.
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

/// Dispatch one call against a [`RepoEngine`].
///
/// Unknown methods are refused with [`WireError::UnknownMethod`].
pub fn dispatch(engine: &RepoEngine, method: &str, request: &[u8]) -> Result<Vec<u8>, WireError> {
    match method {
        "status" => {
            let _: StatusRequest = read(method, request)?;
            write(
                method,
                &StatusReply {
                    repos: engine.status(),
                },
            )
        }
        "fetch" => {
            let req: FetchRequest = read(method, request)?;
            let repos = engine.fetch(req.name.as_deref())?;
            write(method, &FetchReply { repos })
        }
        "sync" => {
            let req: SyncRequest = read(method, request)?;
            let reply = engine.sync(&req.name, req.target_sha.as_deref())?;
            write(method, &reply)
        }
        "set_auto_sync" => {
            let req: SetAutoSyncRequest = read(method, request)?;
            let status = engine.set_auto_sync(&req.name, req.enabled)?;
            write(method, &status)
        }
        other => Err(WireError::UnknownMethod(other.to_string())),
    }
}
