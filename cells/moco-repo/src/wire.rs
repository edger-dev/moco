//! Byte-dispatch wire surface for `moco-repo`.
//!
//! implements: 0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87@0dd09b0aa525f1467371c56425d95119aa6c23d13aca17d97b24fccac3068f87
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use facet::Facet;

use crate::engine::RepoEngine;
use crate::error::RepoError;
use crate::schema::RepoStatus;

/// Methods answered by the `moco-repo` wire surface.
pub const METHODS: &[&str] = &["status", "fetch"];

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
    #[facet(default)]
    pub name: Option<String>,
}

/// Reply payload for `fetch`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct FetchReply {
    pub repos: Vec<RepoStatus>,
}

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

/// Dispatch one call against a [`RepoEngine`].
pub fn dispatch(
    _engine: &RepoEngine,
    method: &str,
    _request: &[u8],
) -> Result<Vec<u8>, WireError> {
    Err(WireError::UnknownMethod(method.to_string()))
}
