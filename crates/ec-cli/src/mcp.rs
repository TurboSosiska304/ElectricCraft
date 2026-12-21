//! Experimental Model Context Protocol (MCP) server over stdio.
//!
//! The server exposes the stable `ec` command-line operations as MCP tools for
//! agent/workbench integrations. Protocol details and the exact tool surface
//! may change without notice; this is a preview, not a compatibility promise.

use crate::ops;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;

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
        tool("ec_info", "Show .ewb or .ecsch info, CRC state, document roundtrip and schematic summary.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_nets", "List connected nets/pins of an .ewb or .ecsch schematic.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_json", "Return the decoded schematic model as JSON.", json!({ "file": { "type": "string" } }), &["file"]),
        tool("ec_pins", "List resolved pin coordinates for every element (.ewb or .ecsch).", json!({ "file": { "type": "string" } }), &["file"]),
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
    match name {
        "ec_version" => Ok(format!("{SERVER_NAME} {SERVER_VERSION}")),
        "ec_info" => ops::info_text(Path::new(req_str(args, "file")?)).map_err(|e| e.to_string()),
        "ec_nets" => ops::nets_text(Path::new(req_str(args, "file")?)).map_err(|e| e.to_string()),
        "ec_json" => ops::json_text(Path::new(req_str(args, "file")?)).map_err(|e| e.to_string()),
        "ec_pins" => ops::pins_text(Path::new(req_str(args, "file")?)).map_err(|e| e.to_string()),
        "ec_parts" => Ok(ops::parts_text()),
        "ec_check" => {
            let verbose = args.get("verbose").and_then(Value::as_bool) == Some(true);
            ops::check_text(Path::new(req_str(args, "dir")?), verbose).map_err(|e| e.to_string())
        }
        "ec_convert" => {
            let description = opt_str(args, "description").unwrap_or("");
            ops::convert_file(
                Path::new(req_str(args, "input")?),
                Path::new(req_str(args, "output")?),
                description,
            )
            .map_err(|e| e.to_string())
        }
        "ec_sim" => {
            let file = req_str(args, "file")?;
            let mode = opt_str(args, "mode").unwrap_or("dc");
            let dt = args.get("dt").and_then(Value::as_f64).unwrap_or(1e-4);
            let tstop = args.get("tstop").and_then(Value::as_f64).unwrap_or(0.01);
            let uic = args.get("uic").and_then(Value::as_bool) == Some(true);
            let mut close = Vec::new();
            if let Some(list) = args.get("close").and_then(Value::as_array) {
                for item in list {
                    close.push(
                        item.as_str()
                            .ok_or_else(|| "ec_sim.close must be an array of strings".to_string())?
                            .to_string(),
                    );
                }
            }
            let mut inputs = Vec::new();
            if let Some(list) = args.get("input").and_then(Value::as_array) {
                for item in list {
                    inputs.push(
                        item.as_str()
                            .ok_or_else(|| "ec_sim.input must be an array of strings".to_string())?
                            .to_string(),
                    );
                }
            }
            let csv = opt_str(args, "csv");
            let out = ops::sim_text(
                Path::new(file),
                mode,
                dt,
                tstop,
                uic,
                &close,
                &inputs,
                csv.map(Path::new),
            )
            .map_err(|e| e.to_string())?;
            let mut text = out.stdout;
            if !out.stderr.is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&out.stderr);
            }
            Ok(text)
        }
        other => Err(format!("unknown tool: {other}")),
    }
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
    fn sample_path(name: &str) -> String {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples")
            .join(name)
            .display()
            .to_string()
    }

    #[test]
    fn in_process_tools_work_on_ecsch_projects() {
        let file = sample_path("divider.ecsch");
        let call = |id: u64, name: &str, args: Value| {
            handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": args }
                })
                .to_string(),
            )
            .unwrap()
        };
        let info = call(10, "ec_info", json!({ "file": file }));
        assert_eq!(info["result"]["isError"], false, "{info}");
        let text = info["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(".ecsch project"), "{text}");
        assert!(text.contains("Components:      5"), "{text}");

        let nets = call(11, "ec_nets", json!({ "file": file }));
        assert_eq!(nets["result"]["isError"], false);
        assert!(nets["result"]["content"][0]["text"].as_str().unwrap().contains("net  0:"));

        let json = call(12, "ec_json", json!({ "file": file }));
        assert_eq!(json["result"]["isError"], false);
        let parsed: Value =
            serde_json::from_str(json["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(parsed["components"].as_array().unwrap().len(), 5);

        let pins = call(13, "ec_pins", json!({ "file": file }));
        assert_eq!(pins["result"]["isError"], false);
        assert!(pins["result"]["content"][0]["text"].as_str().unwrap().contains("R1"));

        let sim = call(14, "ec_sim", json!({ "file": file, "mode": "dc" }));
        assert_eq!(sim["result"]["isError"], false, "{sim}");
        let sim_text = sim["result"]["content"][0]["text"].as_str().unwrap();
        assert!(sim_text.contains("5.000000 V"), "{sim_text}");

        let parts = call(15, "ec_parts", json!({}));
        assert!(parts["result"]["content"][0]["text"].as_str().unwrap().contains("Resistor"));
    }

    #[test]
    fn in_process_convert_and_check_tools() {
        let dir = std::env::temp_dir().join(format!("ec_mcp_convert_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ewb = dir.join("divider.ewb");
        let ecsch = dir.join("divider_roundtrip.ecsch");
        let call = |name: &str, args: Value| {
            handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": args }
                })
                .to_string(),
            )
            .unwrap()
        };
        let conv = call(
            "ec_convert",
            json!({ "input": sample_path("divider.ecsch"), "output": ewb }),
        );
        assert_eq!(conv["result"]["isError"], false, "{conv}");
        assert!(ewb.is_file());
        let check = call(
            "ec_check",
            json!({ "dir": dir, "verbose": true }),
        );
        assert_eq!(check["result"]["isError"], false, "{check}");
        let text = check["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("1 files: 1 ok, 0 failed"), "{text}");
        let conv_back = call(
            "ec_convert",
            json!({ "input": ewb, "output": ecsch }),
        );
        assert_eq!(conv_back["result"]["isError"], false, "{conv_back}");
        assert!(ecsch.is_file());

        // Missing directory/file becomes a tool error (not a transport panic).
        let missing = call("ec_check", json!({ "dir": dir.join("missing") }));
        assert_eq!(missing["result"]["isError"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

}
