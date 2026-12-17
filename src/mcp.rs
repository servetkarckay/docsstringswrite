//! MCP stdio server (newline-delimited JSON-RPC 2.0): generate, check and
//! apply Rust doc comments. Apply writes only on explicit request.

use crate::{config, docgen, inserter, parse};
use crate::util::log_error;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const PROTOCOL_VERSION: &str = "2024-11-05";

fn tool_defs() -> Vec<Value> {
    vec![
        json!({
            "name": "docsstringswrite_generate",
            "description": "Generate structured Rust doc comments (///) for functions, structs and enums in a .rs file. Preview by default; pass apply=true to insert into the file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": {"type": "string", "description": "Path to the .rs file"},
                    "item": {"type": "string", "description": "Only generate for one item by name"},
                    "apply": {"type": "boolean", "description": "Write the doc comments into the file; default false (preview)"}
                },
                "required": ["file"]
            }
        }),
        json!({
            "name": "docsstringswrite_check",
            "description": "List the Rust items in a file or directory that are missing doc comments. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "A .rs file or a directory to scan recursively"}
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "docsstringswrite_config_show",
            "description": "Show the generator configuration (include_examples, examples_only_public_or_extern, include_safety_details). Read-only.",
            "inputSchema": {"type": "object", "properties": {}}
        }),
    ]
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error
    })
}

fn gather_files(path: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if path.is_file() {
        out.push(path.to_path_buf());
        return out;
    }
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if p.is_dir() {
                    if !matches!(
                        name.as_str(),
                        "target" | ".git" | "node_modules" | "__pycache__" | ".docsstringswrite"
                    ) {
                        stack.push(p);
                    }
                } else if name.ends_with(".rs") {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

fn call_tool(name: &str, args: &Value, base: &Path) -> Value {
    let result = std::panic::catch_unwind(|| -> anyhow::Result<String> {
        match name {
            "docsstringswrite_generate" => {
                let file = args.get("file").and_then(Value::as_str).unwrap_or("");
                let only = args.get("item").and_then(Value::as_str);
                let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
                if file.trim().is_empty() {
                    anyhow::bail!("file is required");
                }
                let full = if Path::new(file).is_absolute() {
                    PathBuf::from(file)
                } else {
                    base.join(file)
                };
                let content = std::fs::read_to_string(&full)
                    .map_err(|e| anyhow::anyhow!("read {}: {}", full.display(), e))?;
                let cfg = config::load();
                let items = parse::parse(&content);
                let docs: Vec<String> = items
                    .iter()
                    .map(|i| docgen::generate(i, &cfg))
                    .collect();
                if apply {
                    let skipped = items
                        .iter()
                        .filter(|i| i.documented && only.map(|o| i.name == o).unwrap_or(true))
                        .count();
                    let updated = inserter::insert_into(&full, &content, &items, &docs, only)?;
                    crate::util::atomic_write(&full, updated.as_bytes())?;
                    let n = items
                        .iter()
                        .filter(|i| !i.documented && only.map(|o| i.name == o).unwrap_or(true))
                        .count();
                    return Ok(serde_json::to_string_pretty(&json!({
                        "applied": n,
                        "skipped_already_documented": skipped,
                        "file": full.display().to_string(),
                        "note": "doc comments written; run docsstringswrite check to verify",
                    }))?);
                }
                let mut text = String::new();
                for (item, doc) in items.iter().zip(docs.iter()) {
                    if item.documented {
                        continue;
                    }
                    if let Some(o) = only {
                        if item.name != o {
                            continue;
                        }
                    }
                    text.push_str(&format!("# {} {} (line {})\n{}\n\n", item.kind, item.name, item.line, doc));
                }
                if text.is_empty() {
                    return Ok("DocsStringsWrite: nothing to document (all items have doc comments or nothing matched).".to_string());
                }
                Ok(text)
            }
            "docsstringswrite_check" => {
                let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
                let full = if Path::new(path).is_absolute() {
                    PathBuf::from(path)
                } else {
                    base.join(path)
                };
                let mut missing = Vec::new();
                for file in gather_files(&full) {
                    let Ok(content) = std::fs::read_to_string(&file) else {
                        continue;
                    };
                    for item in parse::parse(&content) {
                        if !item.documented {
                            missing.push(json!({
                                "file": file.display().to_string(),
                                "kind": item.kind,
                                "name": item.name,
                                "line": item.line,
                            }));
                        }
                    }
                }
                Ok(serde_json::to_string_pretty(&json!({
                    "missing": missing.len(),
                    "items": missing,
                }))?)
            }
            "docsstringswrite_config_show" => {
                Ok(serde_json::to_string_pretty(&config::to_json(&config::load()))?)
            }
            other => anyhow::bail!("unknown tool '{}'", other),
        }
    });
    match result {
        Ok(Ok(text)) => text_result(text, false),
        Ok(Err(e)) => text_result(format!("DocsStringsWrite: {:#}", e), true),
        Err(_) => {
            log_error("mcp tool panicked");
            text_result("DocsStringsWrite error: internal panic; failing closed.".to_string(), true)
        }
    }
}

fn handle(request: &Value, base: &Path) -> Option<Value> {
    let method = request.get("method").and_then(Value::as_str)?;
    let id = request.get("id").cloned();
    let response = match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "docsstringswrite", "version": env!("CARGO_PKG_VERSION")}
            }
        }),
        "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"tools": tool_defs()}
        }),
        "tools/call" => {
            let name = request
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args = request.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            json!({"jsonrpc": "2.0", "id": id, "result": call_tool(&name, &args, base)})
        }
        m if m.starts_with("notifications/") => return None,
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": -32601, "message": format!("Method not found: {}", other)}
        }),
    };
    Some(response)
}

pub fn run() -> i32 {
    let base = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(msg) => handle(&msg, &base),
            Err(_) => Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32700, "message": "Parse error"}
            })),
        };
        if let Some(resp) = response {
            if let Ok(text) = serde_json::to_string(&resp) {
                let _ = writeln!(out, "{}", text);
                let _ = out.flush();
            }
        }
    }
    0
}
