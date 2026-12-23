//! Byte-dispatch wire surface for `moco-nix`.
//!
//! implements: 5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422@5da5011c4a641588948428b8324df01b955067a49634ee470748222aeb911422
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b
//! implements: d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc@d3b7c5cd439c7e4144a4bd150dbb56fd24993bcbbbd83a7f3ab7fdf4075bb6dc
//! implements: 47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631@47bb6cfaad791a407e8338324d0b3dc2cb9aff30d17e770ced0f08865bb67631
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@83d377332b86047ccc561ec9828ed228e8f8904bcb040872f7c43e07a517e461
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6
//! task: 200c52fd3dfb2652b283566ca7f8710d295b325463314f42fc1fcc2500219ed5@5fcfeafd74b68dfda6b0fe9029f90f6a4372f5e8e1249dbb2519a6d5fd4030b4

use facet::Facet;

use crate::engine::NixEngine;
use crate::error::NixError;
use crate::schema::NixStatus;
pub use crate::schema::{
    ConfirmRequest, PendingRollbackInfo, UpdateReply, UpdateRequest, UpdateScope,
};

/// Methods answered by the `moco-nix` wire surface.
pub const METHODS: &[&str] = &["status", "update", "confirm", "set_auto_update"];

/// Request payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusRequest {}

/// Reply payload for `status`.
pub type StatusReply = NixStatus;

/// Reply payload for `confirm`.
pub type ConfirmReply = NixStatus;

/// Request payload for `set_auto_update`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SetAutoUpdateRequest {
    pub enabled: bool,
}

/// Reply payload for `set_auto_update`.
pub type SetAutoUpdateReply = NixStatus;

/// Why a dispatched `moco-nix` wire call could not be answered.
#[derive(Debug)]
pub enum WireError {
    UnknownMethod(String),
    Request { method: String, detail: String },
    Reply { method: String, detail: String },
    Nix(NixError),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::UnknownMethod(method) => write!(
                f,
                "unknown method `{method}` on the nix connector; known methods are: {}",
                METHODS.join(", ")
            ),
            WireError::Request { method, detail } => {
                write!(f, "could not decode the request for `{method}`: {detail}")
            }
            WireError::Reply { method, detail } => {
                write!(f, "could not encode the reply for `{method}`: {detail}")
            }
            WireError::Nix(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<NixError> for WireError {
    fn from(e: NixError) -> Self {
        WireError::Nix(e)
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

/// Dispatch one call against a [`NixEngine`].
///
/// Unknown methods are refused with [`WireError::UnknownMethod`].
pub fn dispatch(engine: &NixEngine, method: &str, request: &[u8]) -> Result<Vec<u8>, WireError> {
    match method {
        "status" => {
            let _: StatusRequest = read(method, request)?;
            write(method, &engine.status())
        }
        "update" => {
            let req: UpdateRequest = read(method, request)?;
            let reply = engine.update(req)?;
            write(method, &reply)
        }
        "confirm" => {
            let req: ConfirmRequest = read(method, request)?;
            let status = engine.confirm(&req.token)?;
            write(method, &status)
        }
        "set_auto_update" => {
            let req: SetAutoUpdateRequest = read(method, request)?;
            let status = engine.set_auto_update(req.enabled);
            write(method, &status)
        }
        other => Err(WireError::UnknownMethod(other.to_string())),
    }
}
