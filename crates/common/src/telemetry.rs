use std::env;

use tracing_subscriber::EnvFilter;

/// Starts logging. `RUST_LOG` adjusts the level (default `info`); `LOG_FORMAT=json` switches to
/// JSON.
///
/// Never log tokens, passwords or message bodies.
pub fn init() {
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter(&env::var("RUST_LOG").unwrap_or_default()));
    if env::var("LOG_FORMAT").is_ok_and(|format| format == "json") {
        builder.json().init();
    } else {
        builder.init();
    }
}

/// Applies `directives` on top of `info`, so an empty or mistyped value cannot silence errors.
fn filter(directives: &str) -> EnvFilter {
    EnvFilter::try_new(format!("info,{directives}")).unwrap_or_else(|error| {
        eprintln!("RUST_LOG is not valid, using info: {error}");
        EnvFilter::new("info")
    })
}

#[cfg(test)]
mod tests {
    use tracing::{Level, enabled, subscriber::with_default};
    use tracing_subscriber::{layer::SubscriberExt, registry};

    use super::*;

    /// Whether info and debug events are logged.
    fn levels(directives: &str) -> (bool, bool) {
        with_default(registry().with(filter(directives)), || {
            (enabled!(Level::INFO), enabled!(Level::DEBUG))
        })
    }

    #[test]
    fn empty_or_mistyped_values_keep_info() {
        for directives in ["", " ", "INF", "murmur_api=lots"] {
            assert_eq!(levels(directives), (true, false), "{directives:?}");
        }
    }

    #[test]
    fn a_valid_level_replaces_info() {
        assert_eq!(levels("debug"), (true, true));
        assert_eq!(levels("warn"), (false, false));
    }
}
