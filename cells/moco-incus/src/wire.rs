//! Byte-dispatch wire surface for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use facet::Facet;

use crate::engine::IncusEngine;
use crate::error::IncusError;
use crate::schema::ContainerStatus;
pub use crate::schema::JobReply;

/// Methods answered by the `moco-incus` wire surface.
pub const METHODS: &[&str] = &["status", "snapshot", "restore", "update"];

/// Request payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusRequest {}

/// Reply payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusReply {
    pub containers: Vec<ContainerStatus>,
}

/// Request payload for `snapshot`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRequest {
    pub name: String,
    pub label: String,
}

/// Request payload for `restore`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct RestoreRequest {
    pub name: String,
    pub snapshot: String,
}

/// Request payload for `update`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct UpdateRequest {
    pub name: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub target_sha: Option<String>,
}

/// Why a dispatched `moco-incus` wire call could not be answered.
#[derive(Debug)]
pub enum WireError {
    UnknownMethod(String),
    Request { method: String, detail: String },
    Reply { method: String, detail: String },
    Incus(IncusError),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::UnknownMethod(method) => write!(
                f,
                "unknown method `{method}` on the incus connector; known methods are: {}",
                METHODS.join(", ")
            ),
            WireError::Request { method, detail } => {
                write!(f, "could not decode the request for `{method}`: {detail}")
            }
            WireError::Reply { method, detail } => {
                write!(f, "could not encode the reply for `{method}`: {detail}")
            }
            WireError::Incus(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<IncusError> for WireError {
    fn from(e: IncusError) -> Self {
        WireError::Incus(e)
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

/// Dispatch one call against an [`IncusEngine`].
///
/// Unknown methods are refused with [`WireError::UnknownMethod`].
pub fn dispatch(engine: &IncusEngine, method: &str, request: &[u8]) -> Result<Vec<u8>, WireError> {
    match method {
        "status" => {
            let _: StatusRequest = read(method, request)?;
            let containers = engine.status()?;
            write(method, &StatusReply { containers })
        }
        "snapshot" => {
            let req: SnapshotRequest = read(method, request)?;
            let reply = engine.snapshot(&req.name, &req.label)?;
            write(method, &reply)
        }
        "restore" => {
            let req: RestoreRequest = read(method, request)?;
            let reply = engine.restore(&req.name, &req.snapshot)?;
            write(method, &reply)
        }
        "update" => {
            let req: UpdateRequest = read(method, request)?;
            let reply = engine.update(&req.name, req.target_sha.as_deref())?;
            write(method, &reply)
        }
        other => Err(WireError::UnknownMethod(other.to_string())),
    }
}
