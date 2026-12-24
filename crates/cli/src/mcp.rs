//! Minimal, dependency-free Model Context Protocol (MCP) server over stdio (JSON-RPC 2.0).
//!
//! Works directly with Claude Desktop, Cursor, Antigravity, OpenCode, Windsurf, etc.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use lan_im_core::CoreEngine;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::resolve_peer;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

pub async fn run_stdio_server(engine: CoreEngine) -> Result<()> {
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                });
                write_json_line(&mut stdout, &resp).await?;
                continue;
            }
        };

        if let Some(resp) = handle_rpc(&engine, &req).await {
            write_json_line(&mut stdout, &resp).await?;
        }
    }
    Ok(())
}

async fn write_json_line<W: AsyncWriteExt + Unpin>(out: &mut W, value: &Value) -> Result<()> {
    let mut s = serde_json::to_string(value)?;
    s.push('\n');
    out.write_all(s.as_bytes()).await?;
    out.flush().await?;
    Ok(())
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "pinedrop_status",
            "description": "Get local PineDrop device profile, EndpointId, fingerprint, download directory, and preferences.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "pinedrop_list_peers",
            "description": "Discover and list online or previously trusted LAN peers.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "wait_seconds": {
                        "type": "integer",
                        "description": "Seconds to wait for LAN discovery beacons (default 2).",
                        "default": 2
                    }
                }
            }
        },
        {
            "name": "pinedrop_request_pair",
            "description": "Send a 6-digit SAS pairing request to a LAN peer.",
            "inputSchema": {
                "type": "object",
                "required": ["peer"],
                "properties": {
                    "peer": {
                        "type": "string",
                        "description": "Peer EndpointId, prefix, fingerprint, or nickname."
                    }
                }
            }
        },
        {
            "name": "pinedrop_send_text",
            "description": "Send an encrypted 1v1 text message to a LAN peer over iroh QUIC.",
            "inputSchema": {
                "type": "object",
                "required": ["peer", "text"],
                "properties": {
                    "peer": { "type": "string" },
                    "text": { "type": "string" }
                }
            }
        },
        {
            "name": "pinedrop_list_messages",
            "description": "Read local chat message history for a peer from SQLite.",
            "inputSchema": {
                "type": "object",
                "required": ["peer"],
                "properties": {
                    "peer": { "type": "string" },
                    "limit": { "type": "integer", "default": 50 }
                }
            }
        },
        {
            "name": "pinedrop_send_files",
            "description": "Offer and send one or more local files to a LAN peer with BLAKE3 integrity verification.",
            "inputSchema": {
                "type": "object",
                "required": ["peer", "paths"],
                "properties": {
                    "peer": { "type": "string" },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Absolute local file paths to send."
                    }
                }
            }
        },
        {
            "name": "pinedrop_accept_transfer",
            "description": "Accept an incoming file transfer offer by task_id.",
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" }
                }
            }
        },
        {
            "name": "pinedrop_reject_transfer",
            "description": "Reject an incoming file transfer offer by task_id.",
            "inputSchema": {
                "type": "object",
                "required": ["task_id"],
                "properties": {
                    "task_id": { "type": "string" }
                }
            }
        },
        {
            "name": "pinedrop_set_download_dir",
            "description": "Update the local download directory and optionally migrate existing received files.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "migrate": { "type": "boolean", "default": true }
                }
            }
        }
    ])
}

async fn handle_rpc(engine: &CoreEngine, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = req.get("id").cloned();

    // JSON-RPC notifications have no `id` and expect no response.
    if id.is_none() {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "pinedrop-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tool_definitions() }
        })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(json!({}));
            let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let result = call_tool(engine, tool_name, &args).await;
            let payload = match result {
                Ok(val) => json!({
                    "content": [{ "type": "text", "text": serde_json::to_string_pretty(&val).unwrap_or_default() }],
                    "isError": false
                }),
                Err(err) => json!({
                    "content": [{ "type": "text", "text": err.to_string() }],
                    "isError": true
                }),
            };
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": payload
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        })),
    }
}

async fn call_tool(engine: &CoreEngine, name: &str, args: &Value) -> Result<Value> {
    match name {
        "pinedrop_status" => Ok(json!({
            "profile": engine.get_profile().await,
            "preferences": engine.get_preferences().await,
        })),
        "pinedrop_list_peers" => {
            let wait = args
                .get("wait_seconds")
                .and_then(|v| v.as_u64())
                .unwrap_or(2)
                .min(15);
            if wait > 0 {
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
            Ok(serde_json::to_value(engine.list_peers().await)?)
        }
        "pinedrop_request_pair" => {
            let peer = required_str(args, "peer")?;
            let target = resolve_peer(engine, &peer, Duration::from_secs(2)).await?;
            Ok(serde_json::to_value(
                engine.request_pair(&target.endpoint_id).await?,
            )?)
        }
        "pinedrop_send_text" => {
            let peer = required_str(args, "peer")?;
            let text = required_str(args, "text")?;
            let target = resolve_peer(engine, &peer, Duration::from_secs(2)).await?;
            Ok(serde_json::to_value(
                engine.send_text(&target.endpoint_id, text).await?,
            )?)
        }
        "pinedrop_list_messages" => {
            let peer = required_str(args, "peer")?;
            let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(50);
            let target = resolve_peer(engine, &peer, Duration::from_secs(1)).await?;
            Ok(serde_json::to_value(
                engine.list_messages(&target.endpoint_id, limit).await?,
            )?)
        }
        "pinedrop_send_files" => {
            let peer = required_str(args, "peer")?;
            let paths: Vec<PathBuf> = args
                .get("paths")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow::anyhow!("missing required array argument: paths"))?
                .iter()
                .filter_map(|v| v.as_str().map(PathBuf::from))
                .collect();
            let target = resolve_peer(engine, &peer, Duration::from_secs(2)).await?;
            Ok(serde_json::to_value(
                engine.send_files(&target.endpoint_id, paths).await?,
            )?)
        }
        "pinedrop_accept_transfer" => {
            let task_id = required_str(args, "task_id")?;
            engine.accept_transfer(&task_id).await?;
            Ok(json!({ "ok": true, "task_id": task_id }))
        }
        "pinedrop_reject_transfer" => {
            let task_id = required_str(args, "task_id")?;
            engine.reject_transfer(&task_id).await?;
            Ok(json!({ "ok": true, "task_id": task_id }))
        }
        "pinedrop_set_download_dir" => {
            let path = PathBuf::from(required_str(args, "path")?);
            let migrate = args
                .get("migrate")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            Ok(serde_json::to_value(
                engine.change_download_dir(path, migrate).await?,
            )?)
        }
        _ => anyhow::bail!("Unknown MCP tool: {name}"),
    }
}

fn required_str(args: &Value, key: &str) -> Result<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| anyhow::anyhow!("missing required string argument: {key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_definitions_are_valid_schemas() {
        let tools = tool_definitions();
        let arr = tools.as_array().expect("tools must be array");
        assert!(arr.len() >= 8);
        for tool in arr {
            assert!(tool.get("name").and_then(|v| v.as_str()).is_some());
            assert_eq!(
                tool.get("inputSchema")
                    .and_then(|s| s.get("type"))
                    .and_then(|v| v.as_str()),
                Some("object")
            );
        }
    }
}
