//! Configuration for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Configuration for [`crate::IncusEngine`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IncusConfig {
    /// Mapping from Incus container name to fleet `self_node_id`.
    pub self_node_ids: BTreeMap<String, String>,
    /// Optional custom path to the `incus` CLI binary (defaults to `"incus"` on `PATH`).
    pub incus_bin: Option<PathBuf>,
    /// Optional injectable container rebuild command template for `update`.
    /// Supports `{name}` and `{target_sha}` placeholder substitution.
    pub rebuild_cmd: Option<Vec<String>>,
    /// Optional injectable container health check command template for `update`.
    /// Supports `{name}` and `{target_sha}` placeholder substitution.
    pub health_check_cmd: Option<Vec<String>>,
    /// Optional proxy environment variables forwarded to container mutation jobs.
    pub proxy_env: BTreeMap<String, String>,
}
