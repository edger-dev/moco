//! Schema types for `moco-incus`.
//!
//! implements: fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa@fed7285e600f2b1f2dc5d3eecc5aed94c2c30271fa59ca0b34232b9081720eaa
//! implements: 11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c@11ddfa047ae1d944bf72e67523b40dfdb3ac815811286415104e3f34124f944c
//! task: b74b56cd5f3847cbdcd74117416e646289c8701a637d55dddd1cc69a89580fb8@fd7e05fe03c56534dc8eb03f566a78bfea766083fbc709d2f3b2c7df978fb1b6

use facet::Facet;

/// Lifecycle state reported by Incus.
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ContainerState {
    Running,
    Stopped,
    Frozen,
    Other,
}

/// Workload kind inferred from container image/config metadata.
#[derive(Facet, Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ContainerKind {
    NixOS,
    OCI,
    Other,
}

/// One container snapshot summary.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub name: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub created_at: Option<String>,
}

/// Optional NixOS generation metadata attached to a container.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ContainerGenInfo {
    pub generation: u64,
    pub label: String,
    pub store_path: String,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub activated_at: Option<u64>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub rev: Option<String>,
}

/// Read-only status snapshot for one Incus container.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct ContainerStatus {
    pub name: String,
    pub state: ContainerState,
    pub ips: Vec<String>,
    pub kind: ContainerKind,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub self_node_id: Option<String>,
    #[facet(default, skip_serializing_if = Option::is_none)]
    pub nixos_gen: Option<ContainerGenInfo>,
    pub snapshots: Vec<SnapshotInfo>,
}

/// Reply returned when an Incus mutation job is accepted and started via `moco-job`.
#[derive(Facet, Debug, Clone, PartialEq, Eq)]
pub struct JobReply {
    pub job_id: String,
}
