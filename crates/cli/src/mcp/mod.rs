//! Drafting Desk as MCP tools: JSON-RPC, one message a line, on standard input and output.
//!
//! **What only the developer does is not here and may not be called from here**: confirming,
//! choosing, answering, closing, and letting findings through an export. `tests/mcp.rs` reads this
//! folder for the names of those functions, and calls every tool to see that no confirmation, no
//! answer and no choice comes or changes.
//!
//! **Nothing lives in this process between two calls.** Millryte starts a new one for each
//! request and stops it after the answer, so the store is opened for a call and closed again.

mod call;
mod caller;
mod check;
mod files;
mod read;
mod words;

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

/// Shown to every session that connects, so it is short: under 1,350 characters.
const INTRODUCTION: &str = include_str!("introduction.txt");

/// The tools as a session is shown them, and as [`check`] holds a call to them.
fn tools() -> Vec<Value> {
    serde_json::from_str(include_str!("tools.json")).expect("tools.json is a list")
}

/// Answer until standard input ends. `db`: the store that `--db` names, if any.
pub fn run(db: Option<PathBuf>) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| format!("cannot read standard input: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let Some(answer) = answer(&line, &db) else {
            continue;
        };
        let sent = writeln!(out, "{answer}").and_then(|()| out.flush());
        // Whoever asked is gone.
        if sent.is_err() {
            break;
        }
    }
    Ok(())
}

/// The answer to one message. A message without an id is a notification and gets none.
fn answer(line: &str, db: &Option<PathBuf>) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(json!({
            "jsonrpc": "2.0", "id": null,
            "error": { "code": -32700, "message": "not JSON" },
        }));
    };
    let id = message.get("id").filter(|id| !id.is_null())?;
    let given = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": given["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": { "listChanged": true } },
            "serverInfo": { "name": "drafting-desk", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INTRODUCTION.trim_end(),
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = given["name"].as_str().unwrap_or_default();
            let (text, failed) = match call::call(name, &given["arguments"], db) {
                Ok(text) => (text, false),
                Err(refusal) => (refusal, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        other => {
            return Some(json!({
                "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": format!("no method {other}") },
            }))
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}
