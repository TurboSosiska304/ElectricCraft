//! Experimental Model Context Protocol (MCP) server over stdio.
//!
//! The server exposes the stable `ec` command-line operations as MCP tools for
//! agent/workbench integrations. Protocol details and the exact tool surface
//! may change without notice; this is a preview, not a compatibility promise.

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::process::Command;

pub const SERVER_NAME: &str = "electriccraft";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn serve_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(resp) = handle_line(line) {
            serde_json::to_writer(&mut stdout, &resp)?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// Process one newline-delimited JSON-RPC message. Returns `None` for
/// notifications and requests whose `id` is absent.
pub fn handle_line(line: &str) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(error_response(Value::Null, -32700, &format!("parse error: {e}")));
        }
    };
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    // Notifications carry no id and must not receive a response.
    let Some(id) = id else {
        return None;
    };
    match handle_request(method, params) {
        Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
        Err((code, message)) => Some(error_response(id, code, &message)),
    }
}

fn handle_request(method: &str, params: Value) -> Result<Value, (i32, String)> {
    match method {
        "initialize" => {
            let protocol = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            Ok(json!({
                "protocolVersion": protocol,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION },
                "instructions": "Experimental ElectricCraft tools. Paths refer to files on the machine running ec. The protocol and tool set are unstable previews."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_specs() })),
        "tools/call" => call_tool(params),
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err((-32601, format!("method not found: {other}"))),
    }
}

fn error_response(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn tool_specs() -> Vec<Value> {
    vec![
        tool("ec_info", "Show .ewb container info, CRC state, document roundtrip and schematic summary.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_nets", "List connected nets/pins of an .ewb schematic.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_json", "Return the decoded schematic model as JSON.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_pins", "List resolved pin coordinates for every element.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_parts", "List the built-in ElectricCraft component catalog.", json!({}), &[]),
        tool("ec_check", "Recursively verify all .ewb files in a directory.", json!({ "dir": { "type": "string" }, "verbose": { "type": "boolean" } }), &["dir"]),
        tool("ec_convert", "Convert between .ewb and .ecsch (or re-export .ewb).", json!({ "input": { "type": "string" }, "output": { "type": "string" }, "description": { "type": "string" } }), &["input", "output"]),
        tool(
            "ec_sim",
            "Run an experimental dc, tran or digital simulation of a schematic.",
            json!({
                "file": { "type": "string" },
                "mode": { "type": "string", "enum": ["dc", "tran", "digital"] },
                "dt": { "type": "number" },
                "tstop": { "type": "number" },
                "uic": { "type": "boolean" },
                "close": { "type": "array", "items": { "type": "string" } },
                "input": { "type": "array", "items": { "type": "string" } },
                "csv": { "type": "string" }
            }),
            &["file"],
        ),
        tool("ec_version", "Return the ElectricCraft CLI version.", json!({}), &[]),
    ]
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required
        }
    })
}

fn call_tool(params: Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call requires a string 'name'".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !args.is_object() {
        return Err((-32602, "tools/call 'arguments' must be an object".to_string()));
    }
    let result = dispatch_tool(name, &args);
    Ok(match result {
        Ok(text) => tool_content(text, false),
        Err(text) => tool_content(text, true),
    })
}

fn tool_content(text: String, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn dispatch_tool(name: &str, args: &Value) -> Result<String, String> {
    let mut cmd = match name {
        "ec_version" => {
            return Ok(format!("{SERVER_NAME} {SERVER_VERSION}"));
        }
        "ec_info" => {
            let mut c = self_cmd("info");
            c.arg(req_str(args, "file")?);
            c
        }
        "ec_nets" => {
            let mut c = self_cmd("nets");
            c.arg(req_str(args, "file")?);
            c
        }
        "ec_json" => {
            let mut c = self_cmd("json");
            c.arg(req_str(args, "file")?);
            c
        }
        "ec_pins" => {
            let mut c = self_cmd("pins");
            c.arg(req_str(args, "file")?);
            c
        }
        "ec_parts" => self_cmd("parts"),
        "ec_check" => {
            let mut c = self_cmd("check");
            c.arg(req_str(args, "dir")?);
            if args.get("verbose").and_then(Value::as_bool) == Some(true) {
                c.arg("--verbose");
            }
            c
        }
        "ec_convert" => {
            let mut c = self_cmd("convert");
            c.arg(req_str(args, "input")?);
            c.arg("-o").arg(req_str(args, "output")?);
            if let Some(d) = opt_str(args, "description") {
                c.arg("--description").arg(d);
            }
            c
        }
        "ec_sim" => {
            let mut c = self_cmd("sim");
            c.arg(req_str(args, "file")?);
            if let Some(mode) = opt_str(args, "mode") {
                c.arg("--mode").arg(mode);
            }
            if let Some(dt) = args.get("dt").and_then(Value::as_f64) {
                c.arg("--dt").arg(dt.to_string());
            }
            if let Some(tstop) = args.get("tstop").and_then(Value::as_f64) {
                c.arg("--tstop").arg(tstop.to_string());
            }
            if args.get("uic").and_then(Value::as_bool) == Some(true) {
                c.arg("--uic");
            }
            if let Some(list) = args.get("close").and_then(Value::as_array) {
                for item in list {
                    let s = item
                        .as_str()
                        .ok_or_else(|| "ec_sim.close must be an array of strings".to_string())?;
                    c.arg("--close").arg(s);
                }
            }
            if let Some(list) = args.get("input").and_then(Value::as_array) {
                for item in list {
                    let s = item
                        .as_str()
                        .ok_or_else(|| "ec_sim.input must be an array of strings".to_string())?;
                    c.arg("--input").arg(s);
                }
            }
            if let Some(csv) = opt_str(args, "csv") {
                c.arg("--csv").arg(csv);
            }
            c
        }
        other => return Err(format!("unknown tool: {other}")),
    };
    let out = cmd
        .output()
        .map_err(|e| format!("failed to run ec: {e}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&stderr);
    }
    if out.status.success() {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            format!("ec exited with {}", out.status)
        } else {
            text
        })
    }
}

fn self_cmd(subcommand: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap_or_else(|_| "ec".into()));
    c.arg(subcommand);
    c
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing required string argument '{key}'"))
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_tools_list() {
        let init = handle_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
        )
        .unwrap();
        assert_eq!(init["jsonrpc"], "2.0");
        assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(init["result"]["serverInfo"]["name"], "electriccraft");

        let list = handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"ec_info"));
        assert!(names.contains(&"ec_sim"));
        assert!(names.contains(&"ec_convert"));
    }

    #[test]
    fn notifications_are_silent_and_unknown_methods_error() {
        assert!(handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let resp = handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"no/such/method"}"#).unwrap();
        assert_eq!(resp["error"]["code"], -32601);
        let parse = handle_line("not json").unwrap();
        assert_eq!(parse["error"]["code"], -32700);
    }

    #[test]
    fn version_tool_roundtrip() {
        let resp = handle_line(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"ec_version","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], false);
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("electriccraft "));
    }

    #[test]
    fn missing_file_is_tool_error() {
        let resp = handle_line(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"ec_info","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], true);
    }
}
