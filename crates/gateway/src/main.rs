use murmur_common::{config, http, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let addr = config::listen_addr("GATEWAY_ADDR", "127.0.0.1:8081")?;
    http::serve(addr, murmur_gateway::router()).await
}
