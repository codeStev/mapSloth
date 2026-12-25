//! The MCP server plugin (ADR-0038): lets AI assistants inspect the open
//! map, search assets, edit (as undoable commands) and take screenshots,
//! over streamable HTTP on `127.0.0.1:<port>/mcp`.
//!
//! The server runs a tokio runtime on a thread of its own; every tool hands
//! its work to the app's main thread through [`Host`].

mod bridge;
mod guidance;
mod lighting;
mod overlay;
mod params;
mod png;
mod snapshot;
mod tools;

use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::Duration,
};

use mapsloth_application::ports::{AssetImages, PrefabStore, SceneRepository};
use mapsloth_plugin_api::{Exporter, Host, PrintWriter, Service, ServiceError, ToolSettings};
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

/// What the server uses besides the open map, wired by the composition
/// root. All of it works off the app's main thread.
pub struct Ports {
    /// Decodes asset images (screenshots, previews, exports).
    pub images: Arc<dyn AssetImages>,
    /// Saved prefabs (the Stamp tool's).
    pub prefabs: Box<dyn PrefabStore + Send + Sync>,
    /// Export formats.
    pub exporters: Vec<Arc<dyn Exporter>>,
    /// Writes prints.
    pub printer: Arc<dyn PrintWriter>,
    /// Reads other maps (to link portals to them).
    pub maps: Arc<dyn SceneRepository + Send + Sync>,
}

/// Serves MCP on localhost while switched on.
pub struct McpService {
    port: u16,
    ports: Arc<Ports>,
    running: Option<Running>,
}

impl McpService {
    /// A server on the default port.
    pub fn new(ports: Ports) -> Self {
        Self::with_port(DEFAULT_PORT, ports)
    }

    /// A server on `port` instead of the default one.
    pub fn with_port(port: u16, ports: Ports) -> Self {
        Self {
            port,
            ports: Arc::new(ports),
            running: None,
        }
    }

    /// The address clients connect to.
    pub fn url(&self) -> String {
        url_of(self.port)
    }
}

/// The settings key of the server.
pub const SERVICE_ID: &str = "mapsloth.mcp";

fn url_of(port: u16) -> String {
    format!("http://127.0.0.1:{port}/mcp")
}

fn port_in(settings: &ToolSettings) -> Option<u16> {
    settings
        .get("port")
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != 0)
}

/// The address of the server configured by `settings` (its stored options).
pub fn configured_url(settings: Option<&ToolSettings>) -> String {
    url_of(settings.and_then(port_in).unwrap_or(DEFAULT_PORT))
}

/// How long connected clients get to finish once the server stops.
const GRACE: Duration = Duration::from_millis(500);

/// Serves `host`'s map on `listener` until `stop` fires (then at most
/// [`GRACE`] longer).
async fn serve(host: Host, ports: Arc<Ports>, listener: TcpListener, stop: oneshot::Receiver<()>) {
    // Only localhost hosts are accepted (against DNS rebinding).
    let config = StreamableHttpServerConfig::default();
    let sessions = config.cancellation_token.clone();
    let service = StreamableHttpService::new(
        move || Ok(MapSlothMcp::new(host.clone(), ports.clone())),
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
        SERVICE_ID
    }

    fn name(&self) -> &str {
        "MCP server"
    }

    fn start(&mut self, host: Host) -> Result<String, ServiceError> {
        if self.running.is_some() {
            return Ok(format!("MCP server running on {}", self.url()));
        }
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let ports = self.ports.clone();
        let (stop, stopped) = oneshot::channel();
        // The thread reports whether the port could be bound.
        let (bound, bound_rx) = mpsc::sync_channel::<Result<(), ServiceError>>(1);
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
                        let _ = bound.send(Err(ServiceError::Failed(e.to_string())));
                        return;
                    }
                };
                runtime.block_on(async move {
                    match TcpListener::bind(addr).await {
                        Ok(listener) => {
                            let _ = bound.send(Ok(()));
                            serve(host, ports, listener, stopped).await;
                        }
                        Err(e) => {
                            let port = addr.port();
                            let _ = bound.send(Err(if e.kind() == std::io::ErrorKind::AddrInUse {
                                ServiceError::InUse(format!("port {port}"))
                            } else {
                                ServiceError::Failed(format!("port {port}: {e}"))
                            }));
                        }
                    }
                });
                // Never wait on a call still queued for the main thread.
                runtime.shutdown_timeout(GRACE);
            })
            .map_err(|e| ServiceError::Failed(e.to_string()))?;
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
                Err(ServiceError::Failed("the server thread ended".into()))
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
        if let Some(port) = port_in(settings) {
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
    use crate::tools::tests::test_ports;

    fn service(port: u16) -> McpService {
        McpService::with_port(port, test_ports())
    }

    #[test]
    fn the_server_starts_stops_and_reports_a_busy_port() {
        let host = Host::new(|_| false);
        let mut service = service(47_351);
        let message = service.start(host.clone()).expect("starts");
        assert!(message.contains("127.0.0.1:47351/mcp"), "{message}");
        let mut second = self::service(47_351);
        assert_eq!(
            second.start(host.clone()),
            Err(ServiceError::InUse("port 47351".into())),
            "the port is taken"
        );
        service.stop();
        assert!(second.start(host).is_ok(), "free again");
    }

    #[test]
    fn the_port_is_kept_in_the_settings() {
        let mut service = service(DEFAULT_PORT);
        let options: ToolSettings = [("port".to_string(), "8123".to_string())].into();
        service.restore(&options);
        assert_eq!(
            service.settings().get("port").map(String::as_str),
            Some("8123")
        );
        assert_eq!(configured_url(Some(&options)), "http://127.0.0.1:8123/mcp");
        assert_eq!(configured_url(None), "http://127.0.0.1:7350/mcp");
    }
}
