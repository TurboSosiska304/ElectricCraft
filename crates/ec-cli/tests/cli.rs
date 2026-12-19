use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn ec() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ec"))
}

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples")
        .join(name)
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "electriccraft_cli_{}_{}_{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_help_version_parts_and_sim() {
    let version = ec().arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        concat!("ec ", env!("CARGO_PKG_VERSION"))
    );

    let help = ec().arg("--help").output().unwrap();
    assert!(help.status.success());
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("info") && help.contains("sim") && help.contains("mcp"));

    let parts = ec().arg("parts").output().unwrap();
    assert!(parts.status.success());
    assert!(String::from_utf8_lossy(&parts.stdout).contains("Resistor"));

    let sim = ec()
        .arg("sim")
        .arg(sample("divider.ecsch"))
        .args(["--mode", "dc"])
        .output()
        .unwrap();
    assert!(sim.status.success(), "stderr: {}", String::from_utf8_lossy(&sim.stderr));
    let out = String::from_utf8_lossy(&sim.stdout);
    assert!(out.contains("DC operating point"));
    assert!(out.contains("5.000000 V"), "divider midpoint should be 5 V: {out}");
    assert!(out.contains("meter M1"));
}

#[test]
fn cli_convert_ewb_roundtrip_and_info() {
    let dir = temp_dir("convert");
    let ewb = dir.join("divider.ewb");
    let back = dir.join("divider_back.ecsch");

    let conv = ec()
        .arg("convert")
        .arg(sample("divider.ecsch"))
        .arg("-o")
        .arg(&ewb)
        .output()
        .unwrap();
    assert!(conv.status.success(), "stderr: {}", String::from_utf8_lossy(&conv.stderr));
    assert!(ewb.is_file());

    let info = ec().arg("info").arg(&ewb).output().unwrap();
    assert!(info.status.success(), "stderr: {}", String::from_utf8_lossy(&info.stderr));
    let text = String::from_utf8_lossy(&info.stdout);
    assert!(text.contains("EncryptionType:  2"), "{text}");
    assert!(text.contains("CRC-32 (XOR)"), "{text}");
    assert!(text.contains("OK"), "{text}");
    assert!(text.contains("Doc roundtrip:   exact"), "{text}");

    let nets = ec().arg("nets").arg(&ewb).output().unwrap();
    assert!(nets.status.success());
    assert!(String::from_utf8_lossy(&nets.stdout).contains("net"));

    let back_conv = ec()
        .arg("convert")
        .arg(&ewb)
        .arg("-o")
        .arg(&back)
        .output()
        .unwrap();
    assert!(back_conv.status.success());
    let sim = ec()
        .arg("sim")
        .arg(&back)
        .args(["--mode", "dc"])
        .output()
        .unwrap();
    assert!(sim.status.success(), "stderr: {}", String::from_utf8_lossy(&sim.stderr));
    assert!(String::from_utf8_lossy(&sim.stdout).contains("5.000000 V"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_mcp_stdio_handshake_and_tool_call() {
    let mut child = ec()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05"}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list"}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"ec_version","arguments":{{}}}}}}"#
        )
        .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let lines: Vec<&str> = std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines.len(), 3, "notification must not produce a response: {lines:?}");
    assert!(lines[0].contains(r#""protocolVersion":"2024-11-05""#));
    assert!(lines[0].contains(r#""name":"electriccraft""#));
    assert!(lines[1].contains(r#""tools""#) && lines[1].contains(r#""ec_info""#));
    assert!(lines[2].contains(r#""isError":false"#));
    assert!(lines[2].contains("electriccraft "));
}

#[test]
fn cli_errors_are_reported_without_panic() {
    let out = ec()
        .arg("info")
        .arg("/definitely/not/a/schematic.ewb")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("Error:"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}
