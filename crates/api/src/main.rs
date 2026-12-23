use murmur_api::Settings;
use murmur_common::{config, http, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let addr = config::listen_addr("API_ADDR", "127.0.0.1:8080")?;
    let settings = Settings::new(config::signing_secret()?, config::redis()?);
    let db = murmur_db::connect(&config::required("DATABASE_URL")?).await?;
    let background = http::TaskTracker::new();
    let app = murmur_api::app(db, settings, background.clone()).await?;
    http::serve(addr, app, background).await
}
