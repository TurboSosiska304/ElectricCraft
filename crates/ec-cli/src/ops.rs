//! Shared command implementations used by both the `ec` CLI and the in-process
//! MCP server. Keeping them in one place guarantees identical behavior and
//! avoids spawning a child process for every MCP tool call.

use anyhow::{anyhow, Result};
use ec_core::Schematic;
use ec_ewb::{decode, encode_document, export_schematic_ewb, import_bytes, import_file, Header};
use ec_sim::{build_circuit, simulate_digital, solve_dc, solve_transient, SimOptions};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub struct SimText {
    pub stdout: String,
    pub stderr: String,
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

pub fn load_any_schematic(path: &Path) -> Result<Schematic> {
    let is_ecsch = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false);
    if is_ecsch {
        let (sch, _) = ec_core::project::load_project(path).map_err(|e| anyhow!(e))?;
        Ok(sch)
    } else {
        Ok(import_file(path)?.schematic)
    }
}

fn push_element_kinds(out: &mut String, sch: &Schematic) {
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for c in &sch.components {
        *kinds.entry(c.type_name()).or_default() += 1;
    }
    if !kinds.is_empty() {
        let _ = writeln!(out, "Element kinds:");
        for (k, n) in kinds {
            let _ = writeln!(out, "  {n:>4}  {k}");
        }
    }
}

pub fn info_text(file: &Path) -> Result<String> {
    let is_ecsch = file
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false);
    let raw = std::fs::read(file)?;
    let mut out = String::new();
    if is_ecsch {
        let (sch, description) = ec_core::project::load_project(file).map_err(|e| anyhow!(e))?;
        let _ = writeln!(out, "File:            {}", file.display());
        let _ = writeln!(out, "Size:            {} bytes", raw.len());
        let _ = writeln!(out, "Format:          .ecsch project (electriccraft-schematic v1)");
        let _ = writeln!(
            out,
            "Description:     {}",
            if description.is_empty() {
                "(empty)".to_string()
            } else {
                format!("{description:?}")
            }
        );
        let _ = writeln!(out, "Components:      {}", sch.components.len());
        let _ = writeln!(out, "Wires:           {}", sch.wires.len());
        let _ = writeln!(out, "Nets:            {}", sch.nets().len());
        if let Some((min, max)) = sch.bounds() {
            let _ = writeln!(
                out,
                "Bounds:          ({}, {}) .. ({}, {})",
                min.x, min.y, max.x, max.y
            );
        }
        push_element_kinds(&mut out, &sch);
        return Ok(out);
    }

    let imported = import_bytes(&raw, &file_stem(file))?;
    let dec = &imported.decoded;
    let sch = &imported.schematic;
    let _ = writeln!(out, "File:            {}", file.display());
    let _ = writeln!(out, "Size:            {} bytes", raw.len());
    let _ = writeln!(out, "Version:         {}", dec.header.version);
    let _ = writeln!(out, "Charset:         {}", dec.header.charset);
    let _ = writeln!(out, "EncryptionType:  {}", dec.header.encryption_type);
    let _ = writeln!(out, "VectorGraphics:  {}", dec.header.vector_graphics);
    let _ = writeln!(
        out,
        "Description:     {}",
        if dec.header.description.is_empty() {
            "(empty)".to_string()
        } else {
            format!("{:?}", dec.header.description)
        }
    );
    let _ = writeln!(out, "Document:        {} bytes", dec.document.len());
    if let (Some(c), Some(calc), Some(ok)) =
        (dec.checksum, dec.computed_checksum, dec.checksum_valid)
    {
        let _ = writeln!(
            out,
            "CRC-32 (XOR):    file={c:08x} computed={calc:08x} {}",
            if ok { "OK" } else { "MISMATCH" }
        );
    }
    let _ = writeln!(
        out,
        "Doc roundtrip:   {}",
        if imported.document_roundtrip_exact {
            "exact"
        } else {
            "DIFFERS"
        }
    );
    let _ = writeln!(out, "Components:      {}", sch.components.len());
    let _ = writeln!(out, "Wires:           {}", sch.wires.len());
    let _ = writeln!(out, "Nets:            {}", sch.nets().len());
    if let Some((min, max)) = sch.bounds() {
        let _ = writeln!(
            out,
            "Bounds:          ({}, {}) .. ({}, {})",
            min.x, min.y, max.x, max.y
        );
    }
    push_element_kinds(&mut out, sch);
    Ok(out)
}

pub fn nets_text(file: &Path) -> Result<String> {
    let sch = load_any_schematic(file)?;
    let mut out = String::new();
    for (i, net) in sch.nets().iter().enumerate() {
        let pins: Vec<String> = net
            .pins
            .iter()
            .map(|ep| {
                let c = sch.element(ep.element);
                let r = c.map(|c| c.ref_id.as_str()).unwrap_or("?");
                format!("{}[{}].{}", r, ep.element, ep.pin)
            })
            .collect();
        let _ = writeln!(out, "net {i:>2}: {}", pins.join("  "));
    }
    Ok(out)
}

pub fn json_text(file: &Path) -> Result<String> {
    let sch = load_any_schematic(file)?;
    Ok(serde_json::to_string_pretty(&sch)?)
}

pub fn pins_text(file: &Path) -> Result<String> {
    let sch = load_any_schematic(file)?;
    let mut out = String::new();
    for c in &sch.components {
        let pins = sch.component_pins(c.id);
        let pstr: Vec<String> = pins
            .iter()
            .map(|(pin, p)| format!("{pin}=({},{})", p.x, p.y))
            .collect();
        let _ = writeln!(
            out,
            "{:>3} {:<10} {:<12} pos=({},{:>5}) rot={} pins: {}",
            c.id,
            if c.ref_id.is_empty() { "-" } else { &c.ref_id },
            c.type_name(),
            c.position.x,
            c.position.y,
            c.rotation,
            pstr.join(" ")
        );
    }
    Ok(out)
}

pub fn parts_text() -> String {
    let mut out = String::new();
    for p in ec_core::catalog::PARTS {
        let _ = writeln!(
            out,
            "{:>2}  {:<38} {:<5} {:<12} {}",
            p.partnum,
            p.name,
            p.ref_prefix,
            format!("{:?}", p.group),
            p.description
        );
    }
    out
}

pub fn check_text(dir: &Path, verbose: bool) -> Result<String> {
    let mut files = Vec::new();
    collect_ewb(dir, &mut files)?;
    files.sort();
    let mut out = String::new();
    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut exact = 0usize;
    let mut checksum_ok = 0usize;
    let mut checksum_n = 0usize;
    let mut components = 0usize;
    let mut wires = 0usize;
    for f in &files {
        let raw = match std::fs::read(f) {
            Ok(r) => r,
            Err(e) => {
                let _ = writeln!(out, "READFAIL {}: {e}", f.display());
                failed += 1;
                continue;
            }
        };
        match import_bytes(&raw, &file_stem(f)) {
            Ok(imp) => {
                ok += 1;
                if imp.document_roundtrip_exact {
                    exact += 1;
                }
                if let Some(v) = imp.decoded.checksum_valid {
                    checksum_n += 1;
                    if v {
                        checksum_ok += 1;
                    }
                }
                components += imp.schematic.components.len();
                wires += imp.schematic.wires.len();
                if verbose {
                    let sch: &Schematic = &imp.schematic;
                    let _ = writeln!(
                        out,
                        "OK   {}  enc={} comps={} wires={} exact={} crc={:?}",
                        f.strip_prefix(dir).unwrap_or(f).display(),
                        imp.decoded.header.encryption_type,
                        sch.components.len(),
                        sch.wires.len(),
                        imp.document_roundtrip_exact,
                        imp.decoded.checksum_valid
                    );
                }
            }
            Err(e) => {
                failed += 1;
                let _ = writeln!(
                    out,
                    "FAIL {}: {e}",
                    f.strip_prefix(dir).unwrap_or(f).display()
                );
            }
        }
    }
    let _ = writeln!(
        out,
        "{} files: {} ok, {} failed; doc roundtrip exact {}/{}; checksum ok {}/{}; components {}, wires {}",
        files.len(),
        ok,
        failed,
        exact,
        ok,
        checksum_ok,
        checksum_n,
        components,
        wires
    );
    Ok(out)
}

fn collect_ewb(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // Never follow symlinks: prevents directory cycles and escaping the
        // requested corpus tree while scanning large folders.
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_ewb(&path, out)?;
        } else if path
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ewb"))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
    Ok(())
}

pub fn encode_document_file(
    document: &Path,
    output: &Path,
    description: &str,
    encryption_type: u8,
) -> Result<String> {
    let doc = std::fs::read(document)?;
    let header = Header::canonical(description, encryption_type);
    let bytes = encode_document(&doc, &header, encryption_type)?;
    ec_core::project::write_atomic(output, &bytes).map_err(|e| anyhow!(e))?;
    Ok(format!(
        "wrote {} bytes ({}) to {}",
        bytes.len(),
        match encryption_type {
            0 => "plaintext",
            2 => "PKWARE DCL literal",
            _ => "?",
        },
        output.display()
    ))
}

pub fn decode_file(file: &Path, output: &Path) -> Result<String> {
    let raw = std::fs::read(file)?;
    let dec = decode(&raw)?;
    ec_core::project::write_atomic(output, &dec.document).map_err(|e| anyhow!(e))?;
    Ok(format!(
        "wrote {} bytes to {}",
        dec.document.len(),
        output.display()
    ))
}

pub fn convert_file(input: &Path, output: &Path, description: &str) -> Result<String> {
    let is_ecsch = input
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false);
    let (mut sch, desc, header): (Schematic, String, Header) = if is_ecsch {
        let (sch, desc) = ec_core::project::load_project(input).map_err(|e| anyhow!(e))?;
        let header = Header::canonical(&desc, 2);
        (sch, desc, header)
    } else {
        let imp = import_file(input)?;
        let header = imp.decoded.header.clone();
        let desc = imp.decoded.header.description.clone();
        (imp.schematic, desc, header)
    };
    sch.name = output
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let desc = if description.is_empty() {
        desc
    } else {
        description.to_string()
    };
    let out_ext = output
        .extension()
        .map(|e| e.to_ascii_lowercase().to_string_lossy().to_string())
        .unwrap_or_default();
    match out_ext.as_str() {
        "ecsch" => {
            ec_core::project::save_project(output, &sch, &desc).map_err(|e| anyhow!(e))?;
        }
        "ewb" => {
            let header = if is_ecsch {
                Header::canonical(&desc, 2)
            } else {
                header.with_encryption_type(2)
            };
            let bytes = export_schematic_ewb(&sch, &header)?;
            ec_core::project::write_atomic(output, &bytes).map_err(|e| anyhow!(e))?;
        }
        other => return Err(anyhow!("unsupported output extension {other:?} (use .ewb or .ecsch)")),
    }
    let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    Ok(format!(
        "converted {} -> {} ({} components, {} wires, {} bytes)",
        input.display(),
        output.display(),
        sch.components.len(),
        sch.wires.len(),
        size
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn sim_text(
    file: &Path,
    mode: &str,
    dt: f64,
    tstop: f64,
    uic: bool,
    close: &[String],
    inputs: &[String],
    csv: Option<&Path>,
) -> Result<SimText> {
    let sch = load_any_schematic(file)?;
    let mut opts = SimOptions {
        dt,
        tstop,
        uic,
        ..SimOptions::default()
    };
    // EWB SPDT switches store the connected throw in status: 1 = pin 1 (closed in
    // SimOptions), 2 = pin 2 (default open mapping). Match the desktop app.
    for c in &sch.components {
        if matches!(c.kind, ec_core::ElementKind::Builtin(38)) && c.status == 1 {
            opts.closed_switches.insert(c.id);
        }
    }
    for tok in close {
        let id = if let Ok(n) = tok.parse::<usize>() {
            n
        } else {
            sch.components
                .iter()
                .find(|c| c.ref_id.eq_ignore_ascii_case(tok))
                .map(|c| c.id)
                .ok_or_else(|| anyhow!("switch {tok:?} not found"))?
        };
        opts.closed_switches.insert(id);
    }
    for tok in inputs {
        let (key, val) = tok
            .split_once('=')
            .ok_or_else(|| anyhow!("bad --input {tok:?}, expected el.pin=0|1"))?;
        let (el, pin) = key
            .split_once('.')
            .ok_or_else(|| anyhow!("bad --input {tok:?}, expected el.pin=0|1"))?;
        let el: usize = el.parse()?;
        let pin: u32 = pin.parse()?;
        let v = match val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "high" | "on" => true,
            "0" | "false" | "low" | "off" => false,
            _ => {
                return Err(anyhow!(
                    "bad --input {tok:?}, expected el.pin=0|1 (or true/false)"
                ))
            }
        };
        opts.digital_inputs.insert((el, pin), v);
    }
    let mut stdout = String::new();
    let mut stderr = String::new();
    match mode.to_ascii_lowercase().as_str() {
        "dc" => {
            let circuit = build_circuit(&sch, &opts);
            let res = solve_dc(&circuit, &opts)?;
            for w in &res.warnings {
                let _ = writeln!(stderr, "warning: {w}");
            }
            let _ = writeln!(stdout, "DC operating point ({} iterations)", res.iterations);
            for (n, v) in res.node_voltages.iter().enumerate() {
                let _ = writeln!(stdout, "  {:>14}: {:>12.6} V", circuit.node_names[n], v);
            }
            for m in &res.meters {
                let unit = match m.kind {
                    ec_sim::MeterKind::Voltage => "V",
                    ec_sim::MeterKind::Current => "A",
                };
                let _ = writeln!(stdout, "  meter {:<6}: {:>12.6} {unit}", m.ref_id, m.value);
            }
        }
        "tran" => {
            let circuit = build_circuit(&sch, &opts);
            let res = solve_transient(&circuit, &opts)?;
            for w in &res.warnings {
                let _ = writeln!(stderr, "warning: {w}");
            }
            let _ = writeln!(
                stdout,
                "Transient: {} steps, dt={:.3e} s, tstop={:.3e} s, max Newton iterations {}",
                res.steps,
                if res.steps > 0 { opts.tstop / res.steps as f64 } else { opts.dt },
                opts.tstop,
                res.iterations
            );
            for (n, trace) in res.node_voltages.iter().enumerate() {
                let min = trace.iter().cloned().fold(f64::INFINITY, f64::min);
                let max = trace.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let last = *trace.last().unwrap_or(&0.0);
                let _ = writeln!(
                    stdout,
                    "  {:>14}: min {:>11.5}  max {:>11.5}  final {:>11.5} V",
                    circuit.node_names[n], min, max, last
                );
            }
            for m in &res.meters {
                let min = m.values.iter().cloned().fold(f64::INFINITY, f64::min);
                let max = m.values.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                let unit = match m.kind {
                    ec_sim::MeterKind::Voltage => "V",
                    ec_sim::MeterKind::Current => "A",
                };
                let _ = writeln!(
                    stdout,
                    "  meter {:<6}: min {:>11.5}  max {:>11.5} {unit}",
                    m.ref_id, min, max
                );
            }
            if let Some(path) = csv {
                let mut out = String::from("time");
                for name in &circuit.node_names {
                    out.push(',');
                    out.push_str(name);
                }
                out.push('\n');
                for (i, t) in res.time.iter().enumerate() {
                    let _ = write!(out, "{t:.9}");
                    for trace in &res.node_voltages {
                        let _ = write!(out, ",{:.9}", trace[i]);
                    }
                    out.push('\n');
                }
                ec_core::project::write_atomic(path, out.as_bytes()).map_err(|e| anyhow!(e))?;
                let _ = writeln!(stderr, "wrote {}", path.display());
            }
        }
        "digital" => {
            let res = simulate_digital(&sch, &opts)?;
            for w in &res.warnings {
                let _ = writeln!(stderr, "warning: {w}");
            }
            let _ = writeln!(
                stdout,
                "Digital: {} iteration(s), settled={}",
                res.iterations, res.settled
            );
            for s in &res.inputs {
                let _ = writeln!(
                    stdout,
                    "  input  {:<28}: {}",
                    s.label,
                    if s.value { 1 } else { 0 }
                );
            }
            for s in &res.probes {
                let _ = writeln!(
                    stdout,
                    "  probe  {:<28}: {}",
                    s.label,
                    if s.value { 1 } else { 0 }
                );
            }
        }
        other => return Err(anyhow!("unknown simulation mode {other:?} (use dc, tran or digital)")),
    }
    Ok(SimText { stdout, stderr })
}
