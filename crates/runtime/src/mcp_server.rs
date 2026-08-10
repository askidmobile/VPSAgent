//! MCP-серверный режим (FR-058): VPSAgent выступает MCP-сервером для внешних агентов.
//!
//! Читает JSON-RPC по stdio (протокол MCP), отдаёт инструменты (fs, shell, grep)
//! и исполняет tools/call. Запускается подкомандой `vpsagent mcp-serve`.

use std::io::{BufRead, Write};

use serde_json::{json, Value};
use vpsagent_storage::Storage;

use crate::pending::{PendingPermissions, PendingRequests};
use crate::subagent::SubagentManager;
use crate::tools::{Registry, ToolContext};
use vpsagent_core::Id;

/// Список инструментов, которые VPSAgent предоставляет наружу как MCP-сервер.
pub const EXPOSED_TOOLS: &[&str] = &[
    "read",
    "write",
    "edit",
    "multi_edit",
    "apply_patch",
    "ls",
    "shell",
    "grep",
    "web_fetch",
];

/// Обработка одного MCP сообщения.
pub async fn handle_mcp_message(req: &Value, tools: &Registry, ctx: &ToolContext) -> Option<Value> {
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    match method {
        "initialize" => Some(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "vpsagent", "version": env!("CARGO_PKG_VERSION") }
        })),
        "tools/list" => {
            let tools_list: Vec<Value> = tools
                .schemas()
                .into_iter()
                .filter_map(|t| {
                    let fn_obj = t.get("function")?;
                    let name = fn_obj.get("name")?.as_str()?;
                    if EXPOSED_TOOLS.contains(&name) {
                        Some(json!({
                            "name": name,
                            "description": fn_obj.get("description").cloned().unwrap_or(json!("")),
                            "inputSchema": fn_obj.get("parameters").cloned().unwrap_or(json!({}))
                        }))
                    } else {
                        None
                    }
                })
                .collect();
            Some(json!({ "tools": tools_list }))
        }
        "tools/call" => {
            let name = req
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = req
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or(json!({}));

            let res = tools.run(name, args, ctx).await;
            match res {
                Ok(output) => Some(json!({
                    "content": [{ "type": "text", "text": output.content }],
                    "isError": output.is_error
                })),
                Err(e) => Some(json!({
                    "content": [{ "type": "text", "text": format!("Ошибка выполнения инструмента: {e}") }],
                    "isError": true
                })),
            }
        }
        "ping" => Some(json!({})),
        _ => None,
    }
}

/// Обработчик MCP-серверного режима (блокирующий по stdio, с async вызовом инструментов).
pub fn serve_mcp(
    cwd: &std::path::Path,
    session_id: Id,
    subagents: SubagentManager,
    storage: Storage,
) -> std::io::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
    let pending = PendingPermissions::new();
    let pending_requests = PendingRequests::new();
    let tools = Registry::phase1(true);

    let ctx = ToolContext {
        cwd: cwd.to_path_buf(),
        session_id,
        agent_id: session_id,
        subagents,
        event_tx,
        storage,
        pending,
        pending_requests,
        todo_state: crate::tools::todo::TodoState::default(),
        allow_paths: vec![],
    };

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut out = stdout.lock();
    let mut buf = String::new();

    loop {
        buf.clear();
        if reader.read_line(&mut buf)? == 0 {
            break;
        }
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = req.get("id").cloned();
        let result = rt.block_on(handle_mcp_message(&req, &tools, &ctx));
        if let Some(id) = id {
            let resp = json!({ "jsonrpc": "2.0", "id": id, "result": result });
            writeln!(out, "{}", serde_json::to_string(&resp)?)?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_handle_mcp_initialize_and_tools_call() {
        let temp_dir = std::env::temp_dir().join(format!("mcp-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let test_file = temp_dir.join("test.txt");
        std::fs::write(&test_file, "hello from mcp test").unwrap();

        let db_path = temp_dir.join("test.db");
        let storage = Storage::open(&db_path).await.unwrap();
        let config = std::sync::Arc::new(vpsagent_core::Config::default());
        let subagents = SubagentManager::new(storage.clone(), config);
        let (event_tx, _event_rx) = tokio::sync::mpsc::unbounded_channel();
        let tools = Registry::phase1(true);

        let ctx = ToolContext {
            cwd: temp_dir.clone(),
            session_id: uuid::Uuid::nil(),
            agent_id: uuid::Uuid::nil(),
            subagents,
            event_tx,
            storage,
            pending: PendingPermissions::new(),
            pending_requests: PendingRequests::new(),
            todo_state: crate::tools::todo::TodoState::default(),
            allow_paths: vec![],
        };

        // 1. initialize
        let init_req = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" });
        let init_res = handle_mcp_message(&init_req, &tools, &ctx).await.unwrap();
        assert_eq!(init_res["protocolVersion"], "2024-11-05");

        // 2. tools/list
        let list_req = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let list_res = handle_mcp_message(&list_req, &tools, &ctx).await.unwrap();
        let exposed_tools = list_res["tools"].as_array().unwrap();
        assert!(!exposed_tools.is_empty());

        // 3. tools/call read
        let call_req = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "read",
                "arguments": { "path": test_file.to_string_lossy() }
            }
        });
        let call_res = handle_mcp_message(&call_req, &tools, &ctx).await.unwrap();
        assert_eq!(call_res["isError"], false);
        let content_text = call_res["content"][0]["text"].as_str().unwrap();
        assert!(content_text.contains("hello from mcp test"));

        std::fs::remove_dir_all(&temp_dir).ok();
    }
}
