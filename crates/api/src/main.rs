use murmur_common::{config, http, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let addr = config::listen_addr("API_ADDR", "127.0.0.1:8080")?;
    http::serve(addr, murmur_api::router()).await
}
