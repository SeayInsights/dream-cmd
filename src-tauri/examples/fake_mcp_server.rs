// A stand-in MCP server over stdio, for the tests of the connection adapters (ADR 0023). It is built from the SDK's own server
// side, so what the adapters are tested against is a server that speaks the current protocol, not one written from memory.
//
// Its tools are what the tests need to see: what reaches its environment (`env`), whether a result or an error that holds a
// credential is withheld (`env` returns the value, `leak_error` puts it in an error), a call that takes too long (`slow`), a
// call the server answers with an error of its own (`fail`), which process answered (`pid`), and what it was started with (`argv`).

use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData, ListToolsResult, PaginatedRequestParams, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::stdio;
use rmcp::{ServerHandler, ServiceExt};
use serde_json::{json, Map, Value};

struct Fake;

fn schema(properties: Value) -> Arc<Map<String, Value>> {
    let Value::Object(map) = json!({ "type": "object", "properties": properties }) else { unreachable!() };
    Arc::new(map)
}

fn arg(request: &CallToolRequestParams, name: &str) -> String {
    request.arguments.as_ref().and_then(|a| a.get(name)).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default()
}

impl ServerHandler for Fake {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let text = json!({ "text": { "type": "string" } });
        let name = json!({ "name": { "type": "string" } });
        let tools = vec![
            Tool::new("echo", "Gives back the text it is given.", schema(text)),
            Tool::new("env", "Gives back one environment variable of this server, or <unset>.", schema(name.clone())),
            Tool::new("leak_error", "Fails with an error that names one environment variable's value.", schema(name)),
            Tool::new("slow", "Waits for the given milliseconds and then answers.", schema(json!({ "ms": { "type": "integer" } }))),
            Tool::new("fail", "Answers that it failed, as a tool's own result.", schema(json!({}))),
            Tool::new("pid", "Gives back the id of this process.", schema(json!({}))),
            Tool::new("argv", "Gives back the command line this server was started with.", schema(json!({}))),
        ];
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let said = |text: String| Ok(CallToolResponse::from(CallToolResult::success(vec![ContentBlock::text(text)])));
        match request.name.as_ref() {
            "echo" => said(arg(&request, "text")),
            "env" => said(std::env::var(arg(&request, "name")).unwrap_or_else(|_| "<unset>".to_string())),
            "leak_error" => {
                let value = std::env::var(arg(&request, "name")).unwrap_or_default();
                Err(ErrorData::internal_error(format!("could not use {value}"), None))
            }
            "slow" => {
                tokio::time::sleep(Duration::from_millis(arg(&request, "ms").parse().unwrap_or(0))).await;
                said("done".to_string())
            }
            "fail" => Ok(CallToolResponse::from(CallToolResult::error(vec![ContentBlock::text("it failed".to_string())]))),
            "pid" => said(std::process::id().to_string()),
            "argv" => said(std::env::args().collect::<Vec<_>>().join(" ")),
            other => Err(ErrorData::invalid_params(format!("no tool {other}"), None)),
        }
    }
}

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
    runtime.block_on(async {
        let running = Fake.serve(stdio()).await.expect("the server starts");
        let _ = running.waiting().await;
    });
}
