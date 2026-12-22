//! Byte-dispatch wire surface for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b@3aa206d0a5ecd433ea159c78d3176934e98adef12bcca380b42ccf2b1ced591b

use facet::Facet;

use crate::engine::IncusEngine;
use crate::error::IncusError;
use crate::schema::ContainerStatus;

/// Methods answered by the `moco-incus` wire surface.
pub const METHODS: &[&str] = &["status"];

/// Request payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusRequest {}

/// Reply payload for `status`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct StatusReply {
    pub containers: Vec<ContainerStatus>,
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

/// Dispatch one call against an [`IncusEngine`].
pub fn dispatch(
    _engine: &IncusEngine,
    method: &str,
    _request: &[u8],
) -> Result<Vec<u8>, WireError> {
    Err(WireError::UnknownMethod(method.to_string()))
}
