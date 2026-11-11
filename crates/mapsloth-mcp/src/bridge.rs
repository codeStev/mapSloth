//! The stdio bridge (ADR-0040): an MCP server on stdin/stdout for clients
//! that only start servers as processes. It lists the tools itself (they
//! are compiled in) and forwards each call to the app's HTTP server,
//! connecting on first use and again after the app restarted.

use rmcp::{
    ErrorData as McpError, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ClientCapabilities, ClientConfig,
        ContentBlock as Content, Implementation, ListToolsResult, PaginatedRequestParams,
        ServerConfig,
    },
    service::{RequestContext, RunningService},
    transport::{StreamableHttpClientTransport, stdio},
};
use tokio::{runtime, sync::Mutex};

use crate::tools::{MapSlothMcp, server_info};

type Client = RunningService<RoleClient, ClientConfig>;

/// Serves MCP on stdio by forwarding tool calls to `url`.
struct Bridge {
    url: String,
    client: Mutex<Option<Client>>,
}

impl Bridge {
    async fn connect(&self) -> Result<Client, String> {
        let info = ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("mapsloth-bridge", env!("CARGO_PKG_VERSION")),
        );
        info.serve(StreamableHttpClientTransport::from_uri(self.url.as_str()))
            .await
            .map_err(|e| e.to_string())
    }

    /// Calls `request` on the app, reconnecting once if the old
    /// connection broke (e.g. the app was restarted).
    async fn forward(&self, request: CallToolRequestParams) -> Result<CallToolResult, String> {
        let mut client = self.client.lock().await;
        for attempt in 0..2 {
            if client.as_ref().is_none_or(Client::is_closed) {
                *client = Some(self.connect().await?);
            }
            let Some(running) = client.as_ref() else {
                continue;
            };
            match running.call_tool(request.clone()).await {
                Ok(result) => return Ok(result),
                Err(e) if attempt == 1 => return Err(e.to_string()),
                Err(_) => *client = None,
            }
        }
        Err("no connection".into())
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        server_info()
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(
            MapSlothMcp::tool_router().list_all(),
        ))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let result = self.forward(request).await.unwrap_or_else(|_| {
            CallToolResult::error(vec![Content::text(format!(
                "MapSloth is not reachable at {}. Start MapSloth and switch on \
                 \"MCP server\" in its toolbar, then try again.",
                self.url
            ))])
        });
        Ok(result.into())
    }
}

/// Runs the bridge to the app's server at `url` until stdin closes.
pub fn run_stdio_bridge(url: String) -> Result<(), String> {
    let runtime = runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let bridge = Bridge {
            url,
            client: Mutex::new(None),
        };
        let server = bridge.serve(stdio()).await.map_err(|e| e.to_string())?;
        server.waiting().await.map_err(|e| e.to_string())?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use mapsloth_plugin_api::Service;
    use tokio::task;

    use super::*;
    use std::sync::Arc;

    use crate::{
        McpService,
        tools::tests::{Grey, fake_host},
    };

    fn bridge(port: u16) -> Bridge {
        Bridge {
            url: format!("http://127.0.0.1:{port}/mcp"),
            client: Mutex::new(None),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn calls_reach_the_app_and_fail_clearly_without_it() {
        let mut app = McpService::with_port(47_352, Arc::new(Grey));
        app.start(fake_host()).expect("starts");
        let bridge = bridge(47_352);
        let result = bridge
            .forward(CallToolRequestParams::new("get_map"))
            .await
            .expect("forwarded");
        let text = &result.content[0].as_text().unwrap().text;
        assert!(text.contains("size_cells"), "{text}");
        task::spawn_blocking(move || app.stop()).await.unwrap();
        assert!(
            bridge
                .forward(CallToolRequestParams::new("get_map"))
                .await
                .is_err(),
            "the app is gone"
        );
    }
}
