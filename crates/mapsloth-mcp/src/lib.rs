//! The MCP server plugin (ADR-0038): lets AI assistants inspect the open
//! map, search assets, edit (as undoable commands) and take screenshots,
//! over streamable HTTP on `127.0.0.1:<port>/mcp`.
//!
//! The server runs a tokio runtime on a thread of its own; every tool hands
//! its work to the app's main thread through [`Host`].

mod bridge;
mod overlay;
mod params;
mod png;
mod tools;

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::Duration,
};

use mapsloth_plugin_api::{Host, Service, ToolSettings};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use tokio::{net::TcpListener, runtime, sync::oneshot, time};

pub use bridge::run_stdio_bridge;
pub use tools::MapSlothMcp;

/// The port used unless the settings say otherwise.
pub const DEFAULT_PORT: u16 = 7350;

/// A running server: how to stop it and the thread to wait for.
struct Running {
    stop: oneshot::Sender<()>,
    thread: JoinHandle<()>,
}

/// Serves MCP on localhost while switched on.
pub struct McpService {
    port: u16,
    running: Option<Running>,
}

impl Default for McpService {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            running: None,
        }
    }
}

impl McpService {
    /// A server on `port` instead of the default one.
    pub fn with_port(port: u16) -> Self {
        Self {
            port,
            running: None,
        }
    }

    /// The address clients connect to.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }
}

/// How long connected clients get to finish once the server stops.
const GRACE: Duration = Duration::from_millis(500);

/// Serves `host`'s map on `listener` until `stop` fires (then at most
/// [`GRACE`] longer).
async fn serve(host: Host, listener: TcpListener, stop: oneshot::Receiver<()>) {
    // Only localhost hosts are accepted (against DNS rebinding).
    let config = StreamableHttpServerConfig::default();
    let sessions = config.cancellation_token.clone();
    let service = StreamableHttpService::new(
        move || Ok(MapSlothMcp::new(host.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let router = axum::Router::new().nest_service("/mcp", service);
    let stopping = sessions.clone();
    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        let _ = stop.await;
        // Connected clients' streams end too.
        sessions.cancel();
    });
    tokio::select! {
        _ = server => {}
        () = async {
            stopping.cancelled().await;
            time::sleep(GRACE).await;
        } => {}
    }
}

impl Service for McpService {
    fn id(&self) -> &str {
        "mapsloth.mcp"
    }

    fn name(&self) -> &str {
        "MCP server"
    }

    fn start(&mut self, host: Host) -> Result<String, String> {
        if self.running.is_some() {
            return Ok(format!("MCP server running on {}", self.url()));
        }
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let (stop, stopped) = oneshot::channel();
        // The thread reports whether the port could be bound.
        let (bound, bound_rx) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("mcp-server".into())
            .spawn(move || {
                let runtime = match runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = bound.send(Err(e.to_string()));
                        return;
                    }
                };
                runtime.block_on(async move {
                    match TcpListener::bind(addr).await {
                        Ok(listener) => {
                            let _ = bound.send(Ok(()));
                            serve(host, listener, stopped).await;
                        }
                        Err(e) => {
                            let _ = bound.send(Err(format!("port {}: {e}", addr.port())));
                        }
                    }
                });
                // Never wait on a call still queued for the main thread.
                runtime.shutdown_timeout(GRACE);
            })
            .map_err(|e| e.to_string())?;
        match bound_rx.recv() {
            Ok(Ok(())) => {
                self.running = Some(Running { stop, thread });
                Ok(format!("MCP server running on {}", self.url()))
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err("the server thread ended".into())
            }
        }
    }

    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            let _ = running.stop.send(());
            let _ = running.thread.join();
        }
    }

    fn settings(&self) -> ToolSettings {
        [("port".to_string(), self.port.to_string())].into()
    }

    fn restore(&mut self, settings: &ToolSettings) {
        if let Some(port) = settings
            .get("port")
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            self.port = port;
        }
    }
}

impl Drop for McpService {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_starts_stops_and_reports_a_busy_port() {
        let host = Host::new(|_| false);
        let mut service = McpService {
            port: 47_351,
            running: None,
        };
        let message = service.start(host.clone()).expect("starts");
        assert!(message.contains("127.0.0.1:47351/mcp"), "{message}");
        let mut second = McpService {
            port: 47_351,
            running: None,
        };
        assert!(second.start(host.clone()).is_err(), "the port is taken");
        service.stop();
        assert!(second.start(host).is_ok(), "free again");
    }

    #[test]
    fn the_port_is_kept_in_the_settings() {
        let mut service = McpService::default();
        service.restore(&[("port".to_string(), "8123".to_string())].into());
        assert_eq!(
            service.settings().get("port").map(String::as_str),
            Some("8123")
        );
    }
}
