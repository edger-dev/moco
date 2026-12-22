//! Binary entrypoint stub for `moco-node` (TDD pre-implementation scaffold).
//!
//! implements: 62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76@62ea666d62ca2690ff868af250f3e1c11779c075bf7f285a7023226f138cdb76

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    node::install_crypto_provider();
    let cfg = moco_node::DaemonConfig::load_with_env(|k| std::env::var(k).ok())?;
    let _wired = moco_node::build_node(&cfg)?;
    Ok(())
}
