use murmur_common::{config, http, telemetry};
use murmur_gateway::Settings;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let addr = config::listen_addr("GATEWAY_ADDR", "127.0.0.1:8081")?;
    let settings = Settings::new(config::signing_secret()?, config::redis()?);
    let db = murmur_db::connect(&config::required("DATABASE_URL")?).await?;
    http::serve(
        addr,
        murmur_gateway::app(db, settings)?,
        http::TaskTracker::new(),
    )
    .await
}
