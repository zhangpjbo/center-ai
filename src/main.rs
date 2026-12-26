use center_ai::{config::Config, state::AppState};
use std::{future::IntoFuture, time::Duration};
use tokio::signal;

/// How long open connections may drain after SIGINT/SIGTERM before the process
/// closes them. Without a bound, a peer that connected and never sent a request
/// keeps a stopped server alive forever with its listener already closed.
fn shutdown_grace() -> Duration {
    let seconds = std::env::var("APP_SHUTDOWN_GRACE_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(30)
        .clamp(1, 600);
    Duration::from_secs(seconds)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "center_ai=info".into()),
        )
        .init();
    let config = Config::from_env()?;
    let bind = config.bind;
    let state = AppState::connect(config).await?;
    center_ai::migrate(&state.pool).await?;
    center_ai::bootstrap(&state).await?;
    center_ai::jobs::seed(&state).await?;
    let recovered = center_ai::jobs::recover(&state).await?;
    tracing::info!(recovered, "startup recovery completed");
    let cancel = tokio_util::sync::CancellationToken::new();
    let jobs = center_ai::jobs::start(state.clone(), cancel.clone());
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(address=%listener.local_addr()?,"relay server ready");
    let grace = shutdown_grace();
    let draining = tokio_util::sync::CancellationToken::new();
    let server = axum::serve(
        listener,
        center_ai::router(state.clone())
            .into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown({
        let draining = draining.clone();
        async move {
            shutdown().await;
            draining.cancel();
        }
    })
    .into_future();
    tokio::select! {
        result = server => result?,
        _ = async {
            draining.cancelled().await;
            tokio::time::sleep(grace).await;
        } => {
            // Requests still admitted at this point stay reserved/streaming and
            // are settled by startup recovery, exactly as after a crash.
            tracing::warn!(
                seconds = grace.as_secs(),
                "connections still open after the shutdown grace period; closing them"
            );
        }
    }
    cancel.cancel();
    state.geo.shutdown();
    // A job in the middle of a run or a connection held by an abandoned request
    // must not turn a bounded drain back into an unbounded wait.
    let cleanup = async {
        let _ = jobs.await;
        state.geo.wait().await;
        state.pool.close().await;
    };
    if tokio::time::timeout(Duration::from_secs(10), cleanup)
        .await
        .is_err()
    {
        tracing::warn!("background jobs or database connections did not close in time");
    }
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! { _=ctrl_c=>{}, _=terminate=>{} }
}
