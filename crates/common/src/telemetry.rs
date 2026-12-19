use std::env;

use tracing_subscriber::EnvFilter;

/// Starts logging. `RUST_LOG` sets the level (default `info`); `LOG_FORMAT=json` switches to JSON.
///
/// Never log tokens, passwords or message bodies.
pub fn init() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    if env::var("LOG_FORMAT").is_ok_and(|format| format == "json") {
        builder.json().init();
    } else {
        builder.init();
    }
}
