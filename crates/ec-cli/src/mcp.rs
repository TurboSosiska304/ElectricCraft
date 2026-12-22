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
/// MCP protocol revisions understood by this preview server (newest first).
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
pub const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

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
    let Some(obj) = msg.as_object() else {
        return Some(error_response(
            Value::Null,
            -32600,
            "invalid request: expected a JSON object",
        ));
    };
    let id = obj.get("id").cloned();
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(error_response(
            id.unwrap_or(Value::Null),
            -32600,
            "invalid request: jsonrpc must be \"2.0\"",
        ));
    }
    // Notifications carry no id and must not receive a response.
    let Some(id) = id else {
        return None;
    };
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Some(error_response(
            id,
            -32600,
            "invalid request: missing string method",
        ));
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    match handle_request(method, params) {
        Ok(result) => Some(json!({ "jsonrpc": "2.0", "id": id, "result": result })),
        Err((code, message)) => Some(error_response(id, code, &message)),
    }
}

fn handle_request(method: &str, params: Value) -> Result<Value, (i32, String)> {
    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            let protocol = if PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                PROTOCOL_VERSIONS[0]
            };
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

const TOOL_NAMES: &[&str] = &[
    "ec_info",
    "ec_nets",
    "ec_json",
    "ec_pins",
    "ec_parts",
    "ec_check",
    "ec_convert",
    "ec_sim",
    "ec_version",
];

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
    let args = match params.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(v) if v.is_object() => v.clone(),
        Some(_) => {
            return Err((-32602, "tools/call 'arguments' must be an object".to_string()));
        }
    };
    if !TOOL_NAMES.contains(&name) {
        return Err((-32602, format!("unknown tool: {name}")));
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
            let verbose = opt_bool(args, "verbose", false)?;
            ops::check_text(Path::new(req_str(args, "dir")?), verbose).map_err(|e| e.to_string())
        }
        "ec_convert" => {
            let description = opt_string(args, "description")?.unwrap_or_default();
            ops::convert_file(
                Path::new(req_str(args, "input")?),
                Path::new(req_str(args, "output")?),
                &description,
            )
            .map_err(|e| e.to_string())
        }
        "ec_sim" => {
            let file = req_str(args, "file")?;
            let mode = opt_string(args, "mode")?.unwrap_or_else(|| "dc".to_string());
            let dt = opt_f64(args, "dt", 1e-4)?;
            let tstop = opt_f64(args, "tstop", 0.01)?;
            if !(dt > 0.0 && dt.is_finite()) {
                return Err("ec_sim.dt must be a positive finite number".to_string());
            }
            if !(tstop >= 0.0 && tstop.is_finite()) {
                return Err("ec_sim.tstop must be a non-negative finite number".to_string());
            }
            let uic = opt_bool(args, "uic", false)?;
            let close = opt_string_array(args, "close")?;
            let inputs = opt_string_array(args, "input")?;
            let csv = opt_string(args, "csv")?;
            let out = ops::sim_text(
                Path::new(file),
                &mode,
                dt,
                tstop,
                uic,
                &close,
                &inputs,
                csv.as_deref().map(Path::new),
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

fn opt_string(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("argument '{key}' must be a string")),
    }
}

fn opt_bool(args: &Value, key: &str, default: bool) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(v)) => Ok(*v),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

fn opt_f64(args: &Value, key: &str, default: f64) -> Result<f64, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("argument '{key}' must be a finite number")),
    }
}

fn opt_string_array(args: &Value, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(
                    item.as_str()
                        .ok_or_else(|| format!("argument '{key}' must be an array of strings"))?
                        .to_string(),
                );
            }
            Ok(out)
        }
        Some(_) => Err(format!("argument '{key}' must be an array of strings")),
    }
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

    #[test]
    fn protocol_validation_and_strict_arguments() {
        // Invalid JSON-RPC envelopes return -32600 instead of silence/panic.
        let bad_version = handle_line(r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#).unwrap();
        assert_eq!(bad_version["error"]["code"], -32600);
        let array = handle_line("[]").unwrap();
        assert_eq!(array["error"]["code"], -32600);
        let missing_method = handle_line(r#"{"jsonrpc":"2.0","id":2}"#).unwrap();
        assert_eq!(missing_method["error"]["code"], -32600);
        // Unknown protocol revision negotiates down to the newest supported one.
        let init = handle_line(
            r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}"#,
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        // Unknown tool is an invalid-params transport error.
        let unknown = handle_line(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#,
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
        // Wrong argument types become tool errors, not silent defaults.
        let bad_dt = handle_line(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"ec_sim","arguments":{"file":"x.ecsch","dt":"fast"}}}"#,
        )
        .unwrap();
        assert_eq!(bad_dt["result"]["isError"], true);
        let bad_close = handle_line(
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"ec_sim","arguments":{"file":"x.ecsch","close":123}}}"#,
        )
        .unwrap();
        assert_eq!(bad_close["result"]["isError"], true);
        let bad_input = handle_line(
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"ec_sim","arguments":{"file":"x.ecsch","input":["bad"]}}}"#,
        )
        .unwrap();
        assert_eq!(bad_input["result"]["isError"], true);
        let non_object = handle_line(
            r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"ec_sim","arguments":[]}}"#,
        )
        .unwrap();
        assert_eq!(non_object["error"]["code"], -32602);
    }

}
