use std::{env, io};

use tracing::{Level, Metadata, Subscriber};
use tracing_subscriber::{
    EnvFilter, Layer, filter::filter_fn, fmt::MakeWriter, layer::SubscriberExt,
    util::SubscriberInitExt,
};

/// Starts logging. `RUST_LOG` adjusts the level (default `info`); `LOG_FORMAT=json` switches to
/// JSON.
///
/// Never log tokens, passwords or message bodies.
pub fn init() {
    let directives = env::var("RUST_LOG").unwrap_or_default();
    let json = env::var("LOG_FORMAT").is_ok_and(|format| format == "json");
    init_with(&directives, json, io::stdout);
}

/// Like [`init`], without reading the environment, so that a test can capture the logs.
pub fn init_with<W>(directives: &str, json: bool, writer: W)
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter(directives))
        .with_writer(writer);
    if json {
        builder.json().finish().with(without_frames()).init();
    } else {
        builder.finish().with(without_frames()).init();
    }
}

/// Hides the debug and trace logs of the WebSocket libraries, which hold whole frames and so
/// tokens and messages.
///
/// It is not part of [`filter`], where a more specific directive could bring them back.
fn without_frames<S: Subscriber>() -> impl Layer<S> {
    filter_fn(|metadata: &Metadata<'_>| {
        let library = metadata.target().split("::").next();
        let logs_frames = matches!(library, Some("tungstenite" | "tokio_tungstenite"));
        !logs_frames || *metadata.level() <= Level::INFO
    })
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
    use tracing::{enabled, subscriber::with_default};
    use tracing_subscriber::registry;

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
