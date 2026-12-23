use std::{future::Future, net::SocketAddr, time::Duration};

use anyhow::Context;
use axum::Router;
use tokio::{net::TcpListener, sync::oneshot, time::sleep};

pub use tokio_util::task::TaskTracker;

use crate::error::ApiError;

/// How long open requests and background tasks may take to finish once the process is asked to stop.
const DRAIN_LIMIT: Duration = Duration::from_secs(10);

/// Makes unknown paths and unsupported methods answer with the shared error shape.
///
/// Call it after adding the routes: it only covers those already registered.
pub fn with_json_errors(router: Router) -> Router {
    router
        .fallback(async || ApiError::not_found())
        .method_not_allowed_fallback(async || ApiError::method_not_allowed())
}

/// Serves `router` until the process is asked to stop, then gives open requests and the
/// `background` tasks a short time to finish.
pub async fn serve(
    addr: SocketAddr,
    router: Router,
    background: TaskTracker,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("cannot listen on {addr}"))?;
    tracing::info!(%addr, "listening");
    serve_until(listener, router, background, shutdown_signal(), DRAIN_LIMIT).await?;
    tracing::info!("stopped");
    Ok(())
}

/// Serves `router` until `shutdown` resolves, then gives open requests and the `background`
/// tasks `drain_limit` to finish.
///
/// Handlers can read the client's socket address with `ConnectInfo<SocketAddr>`.
pub async fn serve_until(
    listener: TcpListener,
    router: Router,
    background: TaskTracker,
    shutdown: impl Future<Output = ()> + Send + 'static,
    drain_limit: Duration,
) -> anyhow::Result<()> {
    let (stopping, stop_requested) = oneshot::channel();
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown.await;
        let _ = stopping.send(());
    });
    let finished = async {
        server.await?;
        // Only now, because an open request can still start one.
        background.close();
        background.wait().await;
        std::io::Result::Ok(())
    };
    let drain_expired = async {
        let _ = stop_requested.await;
        sleep(drain_limit).await;
    };

    tokio::select! {
        result = finished => result?,
        () = drain_expired => tracing::warn!("stopped before every connection and task was finished"),
    }
    Ok(())
}

/// Resolves on Ctrl+C, or on SIGTERM where it exists.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "cannot listen for Ctrl+C");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::{io::AsyncWriteExt, net::TcpStream, time::timeout};

    use super::*;

    #[tokio::test]
    async fn an_unfinished_request_cannot_block_shutdown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(serve_until(
            listener,
            Router::new(),
            TaskTracker::new(),
            async {
                let _ = stopped.await;
            },
            Duration::from_millis(100),
        ));

        let mut client = TcpStream::connect(addr).await.unwrap();
        client.write_all(b"GET / HTTP/1.1\r\n").await.unwrap();
        // Let the server read the partial request before it is told to stop.
        sleep(Duration::from_millis(200)).await;
        stop.send(()).unwrap();

        timeout(Duration::from_secs(5), server)
            .await
            .expect("the server should stop after the drain limit")
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn keeps_serving_until_told_to_stop() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = serve_until(
            listener,
            Router::new(),
            TaskTracker::new(),
            pending(),
            Duration::ZERO,
        );
        assert!(timeout(Duration::from_millis(200), server).await.is_err());
    }
}
