//! The stdio bridge (ADR-0040): an MCP server on stdin/stdout for clients
//! that only start servers as processes. It lists the tools itself (they
//! are compiled in) and forwards each call to the app's HTTP server,
//! connecting on first use and again after the app restarted.

use rmcp::{
    ErrorData as McpError, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ClientCapabilities, ClientConfig,
        ContentBlock as Content, GetPromptRequestParams, GetPromptResponse, Implementation,
        ListPromptsResult, ListToolsResult, PaginatedRequestParams, ServerConfig,
    },
    service::{RequestContext, RunningService, ServiceError},
    transport::{StreamableHttpClientTransport, stdio},
};
use tokio::{runtime, sync::Mutex};

use crate::{
    guidance,
    tools::{MapSlothMcp, server_info},
};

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

    /// Calls `request` on the app. Reconnects and sends again only when the
    /// request provably didn't run: the connection was known to be closed,
    /// or sending it failed (e.g. the app restarted and doesn't know the old
    /// session). A call that was sent but got no answer is never repeated: a
    /// second `place_object` would place a second object.
    async fn forward(&self, request: CallToolRequestParams) -> Result<CallToolResult, Forward> {
        let mut client = self.client.lock().await;
        for attempt in 0..2 {
            if client.as_ref().is_none_or(Client::is_closed) {
                *client = Some(self.connect().await.map_err(Forward::Unreachable)?);
            }
            let Some(running) = client.as_ref() else {
                continue;
            };
            match running.call_tool(request.clone()).await {
                Ok(result) => return Ok(result),
                Err(ServiceError::TransportSend(_)) if attempt == 0 => *client = None,
                Err(ServiceError::TransportSend(e)) => {
                    return Err(Forward::Unreachable(e.to_string()));
                }
                Err(ServiceError::McpError(e)) => return Err(Forward::Refused(e)),
                Err(e) => {
                    *client = None;
                    return Err(Forward::Unanswered(e.to_string()));
                }
            }
        }
        Err(Forward::Unreachable("no connection".into()))
    }
}

/// Why a forwarded call has no result.
#[derive(Debug)]
enum Forward {
    /// The app isn't there (not started, MCP server off); the call didn't run.
    Unreachable(String),
    /// The app answered with a protocol error (e.g. an unknown tool).
    Refused(McpError),
    /// The call was sent but no answer came; it may have run.
    Unanswered(String),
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

    // The prompts are compiled in like the tools; they need no app.
    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        Ok(ListPromptsResult::with_all_items(guidance::prompts()))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        guidance::prompt(&request.name, request.arguments.as_ref()).map(GetPromptResponse::Complete)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let message = match self.forward(request).await {
            Ok(result) => return Ok(result.into()),
            Err(Forward::Refused(e)) => return Err(e),
            Err(Forward::Unreachable(reason)) => format!(
                "MapSloth is not reachable at {}. Start MapSloth and switch on \
                 \"MCP server\" in its toolbar, then try again. ({reason})",
                self.url
            ),
            Err(Forward::Unanswered(e)) => format!(
                "MapSloth did not answer ({e}). The call may have run: check \
                 the map (e.g. get_map, list_elements) before trying again."
            ),
        };
        Ok(CallToolResult::error(vec![Content::text(message)]).into())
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
    use crate::{
        McpService,
        tools::tests::{fake_host, test_ports},
    };

    fn bridge(port: u16) -> Bridge {
        Bridge {
            url: format!("http://127.0.0.1:{port}/mcp"),
            client: Mutex::new(None),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn calls_reach_the_app_and_fail_clearly_without_it() {
        let mut app = McpService::with_port(47_352, test_ports());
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
            matches!(
                bridge.forward(CallToolRequestParams::new("get_map")).await,
                Err(Forward::Unreachable(_))
            ),
            "the app is gone"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_restarted_app_is_reached_again_and_protocol_errors_pass_through() {
        let bridge = bridge(47_353);
        for _ in 0..2 {
            let mut app = McpService::with_port(47_353, test_ports());
            app.start(fake_host()).expect("starts");
            let result = bridge
                .forward(CallToolRequestParams::new("get_map"))
                .await
                .expect("forwarded, reconnecting after the restart");
            assert_ne!(result.is_error, Some(true));
            task::spawn_blocking(move || app.stop()).await.unwrap();
        }
        let mut app = McpService::with_port(47_353, test_ports());
        app.start(fake_host()).expect("starts");
        let unknown = bridge
            .forward(CallToolRequestParams::new("no_such_tool"))
            .await;
        assert!(matches!(unknown, Err(Forward::Refused(_))), "{unknown:?}");
        task::spawn_blocking(move || app.stop()).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_app_serves_its_guidance_and_the_bridge_the_same() {
        let mut app = McpService::with_port(47_354, test_ports());
        app.start(fake_host()).expect("starts");
        let client = bridge(47_354).connect().await.expect("connects");
        let info = client.peer_info().expect("server info");
        assert!(info.capabilities.prompts.is_some());
        assert_eq!(info.instructions.as_deref(), Some(guidance::INSTRUCTIONS));
        let listed = client.list_prompts(None).await.expect("listed");
        let names: Vec<&str> = listed.prompts.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"furnish_room"), "{names:?}");
        assert_eq!(
            listed.prompts,
            guidance::prompts(),
            "the bridge lists these"
        );
        let arguments = serde_json::Map::from_iter([("room".into(), "the cellar".into())]);
        let prompt = client
            .get_prompt(GetPromptRequestParams::new("furnish_room").with_arguments(arguments))
            .await
            .expect("filled in");
        let text = &prompt.messages[0].content.as_text().unwrap().text;
        assert!(text.contains("the cellar"), "{text}");
        drop(client);
        task::spawn_blocking(move || app.stop()).await.unwrap();
    }
}
