//! Configuration for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Configuration for [`crate::IncusEngine`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncusConfig {
    /// Mapping from Incus container name to fleet `self_node_id`.
    pub self_node_ids: BTreeMap<String, String>,
    /// Optional custom path to the `incus` CLI binary (defaults to `"incus"` on `PATH`).
    pub incus_bin: Option<PathBuf>,
}
