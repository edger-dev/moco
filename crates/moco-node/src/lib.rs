//! moco-node — standalone fleet node daemon composition root (zero `kudo` dep).
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76
//! task: 5de81807ed449492944380b7075d8b50c8f146235ae42addfa673bbd66a14189@e50aafdc5d0b23830f8aa82cd8ace0d63dca2656c695d82a5d071015fe5be204

pub mod config;
pub mod wiring;

pub use config::{
    ConfigError, DEFAULT_STATUS_INTERVAL_SECS, DaemonConfig, FileConfig, IncusFileConfig,
    JobFileConfig, NixFileConfig, RepoFileConfig,
};
pub use wiring::{WiredNode, WiringError, build_node};
