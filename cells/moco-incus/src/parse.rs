//! Pure JSON parser stub for `incus list --format json` (TDD pre-implementation scaffold).
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa

use std::collections::BTreeMap;

use crate::error::IncusError;
use crate::schema::ContainerStatus;

/// Parse the JSON array emitted by `incus list --format json`.
pub fn parse_incus_list_json(
    _json: &str,
    _self_node_ids: &BTreeMap<String, String>,
) -> Result<Vec<ContainerStatus>, IncusError> {
    Err(IncusError::Parse {
        detail: "not yet implemented".to_string(),
    })
}
