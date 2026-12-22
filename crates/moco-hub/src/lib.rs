//! moco-hub — thin transport adapter mounting byte-dispatch moco cells onto the
//! hub's `node` SDK and publishing retained fleet status snapshots.
//!
//! implements: 092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b@092da5999ea52111bfd59c17a541748aa3c2b1988960549f25e35c31b950126b
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

pub mod connector;
pub mod publisher;
pub mod session;

pub use connector::{
    ByteDispatchConnector, IncusConnector, JobConnector, NixConnector, RepoConnector,
    SharedConnector,
};
pub use publisher::{
    FleetStatusPublisher, PublishError, PublishOutcome, StatusTrigger, StatusTriggerRx,
    fleet_topic, status_trigger_channel,
};
pub use session::run_connected_session;
