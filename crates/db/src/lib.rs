//! Database queries, models and the migrations runner.

use std::time::Duration;

use anyhow::Context;
use sqlx::{
    Connection,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tokio::time::timeout;

pub mod channels;
pub mod invites;
pub mod messages;
pub mod page;
pub mod permissions;
pub mod servers;
pub mod sessions;
pub mod users;

pub use sqlx::{Error, PgConnection, PgPool, Result};

/// How long Postgres may take to accept the first connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Connects to Postgres, or says why it cannot.
pub async fn connect(url: &str) -> anyhow::Result<PgPool> {
    let options: PgConnectOptions = url
        .parse()
        .context("DATABASE_URL must look like postgres://user:password@host:port/database")?;

    // A pool keeps retrying a refused connection and then only reports a timeout, so connect once
    // without it to get the real reason.
    let first_connection = async {
        let connection = timeout(CONNECT_TIMEOUT, PgConnection::connect_with(&options))
            .await
            .context("it did not answer in time")??;
        anyhow::Ok(connection.close().await?)
    };
    first_connection.await.with_context(|| {
        // Never print the whole URL: it holds the password.
        format!(
            "cannot connect to Postgres at {}:{}",
            options.get_host(),
            options.get_port()
        )
    })?;

    Ok(PgPoolOptions::new().connect_lazy_with(options))
}

/// Applies pending migrations. Only the API calls this. sqlx takes a lock, so two API instances
/// cannot clash.
pub async fn migrate(db: &PgPool) -> anyhow::Result<()> {
    sqlx::migrate!("../../migrations")
        .run(db)
        .await
        .context("cannot apply the database migrations")
}
