//! AI and background jobs. It only starts and stops until the AI milestone.

use murmur_common::{http::shutdown_signal, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    tracing::info!("worker started, no jobs are registered yet");
    shutdown_signal().await;
    tracing::info!("stopped");
    Ok(())
}
