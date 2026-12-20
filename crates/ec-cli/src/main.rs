use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use ec_core::Schematic;
use ec_ewb::{decode, encode_document, export_schematic_ewb, import_bytes, import_file, Header};
use ec_sim::{build_circuit, simulate_digital, solve_dc, solve_transient, SimOptions};
use std::path::{Path, PathBuf};

mod mcp;

#[derive(Parser)]
#[command(name = "ec", version, about = "ElectricCraft command line tools")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show container info, checksum state and schematic summary
    Info { file: PathBuf },
    /// Print the decoded Project_5_1 document
    Dump { file: PathBuf },
    /// Decode an .ewb file into a Project_5_1 text document
    Decode {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Encode a Project_5_1 text document into an .ewb file (EncryptionType 2)
    Encode {
        document: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value_t = 2)]
        encryption_type: u8,
    },
    /// List connected nets of an .ewb schematic
    Nets { file: PathBuf },
    /// Recursively verify all .ewb files in a directory
    Check {
        dir: PathBuf,
        #[arg(long)]
        verbose: bool,
    },
    /// Dump the schematic model as JSON
    Json { file: PathBuf },
    /// Convert between .ewb and .ecsch (also re-exports .ewb from either format)
    Convert {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// List resolved pin positions of every element
    Pins { file: PathBuf },
    /// Run a simulation (dc, tran or digital)
    Sim {
        file: PathBuf,
        #[arg(long, default_value = "dc")]
        mode: String,
        #[arg(long, default_value_t = 1e-4)]
        dt: f64,
        #[arg(long, default_value_t = 0.01)]
        tstop: f64,
        #[arg(long)]
        uic: bool,
        /// Close switch by refid (e.g. S1) or element id; repeatable
        #[arg(long = "close")]
        close: Vec<String>,
        /// Digital input as element.pin=0|1 (e.g. 0.0=1); repeatable
        #[arg(long = "input")]
        inputs: Vec<String>,
        /// Write transient waveforms to CSV
        #[arg(long)]
        csv: Option<PathBuf>,
    },
    /// List the built-in component catalog
    Parts,
    /// Experimental MCP server over stdio (agent mode; unstable preview)
    Mcp,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Info { file } => cmd_info(&file),
        Cmd::Dump { file } => {
            let raw = std::fs::read(&file)?;
            let dec = decode(&raw)?;
            print!("{}", dec.text());
            Ok(())
        }
        Cmd::Decode { file, output } => {
            let raw = std::fs::read(&file)?;
            let dec = decode(&raw)?;
            std::fs::write(&output, &dec.document)?;
            eprintln!("wrote {} bytes to {}", dec.document.len(), output.display());
            Ok(())
        }
        Cmd::Encode {
            document,
            output,
            description,
            encryption_type,
        } => {
            let doc = std::fs::read(&document)?;
            let header = Header::canonical(&description, encryption_type);
            let bytes = encode_document(&doc, &header, encryption_type)?;
            std::fs::write(&output, &bytes)?;
            eprintln!(
                "wrote {} bytes ({}) to {}",
                bytes.len(),
                match encryption_type {
                    0 => "plaintext",
                    2 => "PKWARE DCL literal",
                    _ => "?",
                },
                output.display()
            );
            Ok(())
        }
        Cmd::Nets { file } => cmd_nets(&file),
        Cmd::Check { dir, verbose } => cmd_check(&dir, verbose),
        Cmd::Json { file } => {
            let raw = std::fs::read(&file)?;
            let imported = import_bytes(&raw, &file_stem(&file))?;
            println!("{}", serde_json::to_string_pretty(&imported.schematic)?);
            Ok(())
        }
        Cmd::Convert {
            input,
            output,
            description,
        } => cmd_convert(&input, &output, &description),
        Cmd::Pins { file } => {
            let raw = std::fs::read(&file)?;
            let imported = import_bytes(&raw, &file_stem(&file))?;
            let sch = &imported.schematic;
            for c in &sch.components {
                let pins = sch.component_pins(c.id);
                let pstr: Vec<String> = pins
                    .iter()
                    .map(|(pin, p)| format!("{pin}=({},{})", p.x, p.y))
                    .collect();
                println!(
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
            Ok(())
        }
        Cmd::Sim {
            file,
            mode,
            dt,
            tstop,
            uic,
            close,
            inputs,
            csv,
        } => cmd_sim(&file, &mode, dt, tstop, uic, &close, &inputs, csv.as_deref()),
        Cmd::Parts => {
            for p in ec_core::catalog::PARTS {
                println!(
                    "{:>2}  {:<38} {:<5} {:<12} {}",
                    p.partnum,
                    p.name,
                    p.ref_prefix,
                    format!("{:?}", p.group),
                    p.description
                );
            }
            Ok(())
        }
        Cmd::Mcp => mcp::serve_stdio().context("MCP stdio loop"),
    }
}

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn cmd_info(file: &Path) -> Result<()> {
    let raw = std::fs::read(file)?;
    let imported = import_bytes(&raw, &file_stem(file))?;
    let dec = &imported.decoded;
    let sch = &imported.schematic;
    println!("File:            {}", file.display());
    println!("Size:            {} bytes", raw.len());
    println!("Version:         {}", dec.header.version);
    println!("Charset:         {}", dec.header.charset);
    println!("EncryptionType:  {}", dec.header.encryption_type);
    println!("VectorGraphics:  {}", dec.header.vector_graphics);
    println!(
        "Description:     {}",
        if dec.header.description.is_empty() {
            "(empty)".to_string()
        } else {
            format!("{:?}", dec.header.description)
        }
    );
    println!("Document:        {} bytes", dec.document.len());
    if let (Some(c), Some(calc), Some(ok)) =
        (dec.checksum, dec.computed_checksum, dec.checksum_valid)
    {
        println!(
            "CRC-32 (XOR):    file={c:08x} computed={calc:08x} {}",
            if ok { "OK" } else { "MISMATCH" }
        );
    }
    println!(
        "Doc roundtrip:   {}",
        if imported.document_roundtrip_exact {
            "exact"
        } else {
            "DIFFERS"
        }
    );
    println!("Components:      {}", sch.components.len());
    println!("Wires:           {}", sch.wires.len());
    let nets = sch.nets();
    println!("Nets:            {}", nets.len());
    if let Some((min, max)) = sch.bounds() {
        println!("Bounds:          ({}, {}) .. ({}, {})", min.x, min.y, max.x, max.y);
    }
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for c in &sch.components {
        *kinds.entry(c.type_name()).or_default() += 1;
    }
    if !kinds.is_empty() {
        println!("Element kinds:");
        for (k, n) in kinds {
            println!("  {n:>4}  {k}");
        }
    }
    Ok(())
}

fn load_any_schematic(path: &Path) -> Result<ec_core::Schematic> {
    let is_ecsch = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false);
    if is_ecsch {
        let (sch, _) = ec_core::project::load_project(path).map_err(|e| anyhow::anyhow!(e))?;
        Ok(sch)
    } else {
        Ok(import_file(path)?.schematic)
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_sim(
    file: &Path,
    mode: &str,
    dt: f64,
    tstop: f64,
    uic: bool,
    close: &[String],
    inputs: &[String],
    csv: Option<&Path>,
) -> Result<()> {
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
                .ok_or_else(|| anyhow::anyhow!("switch {tok:?} not found"))?
        };
        opts.closed_switches.insert(id);
    }
    for tok in inputs {
        let (key, val) = tok
            .split_once('=')
            .ok_or_else(|| anyhow::anyhow!("bad --input {tok:?}, expected el.pin=0|1"))?;
        let (el, pin) = key
            .split_once('.')
            .ok_or_else(|| anyhow::anyhow!("bad --input {tok:?}, expected el.pin=0|1"))?;
        let el: usize = el.parse()?;
        let pin: u32 = pin.parse()?;
        let v = matches!(val.trim(), "1" | "true" | "high" | "on");
        opts.digital_inputs.insert((el, pin), v);
    }
    match mode.to_ascii_lowercase().as_str() {
        "dc" => {
            let circuit = build_circuit(&sch, &opts);
            let res = solve_dc(&circuit, &opts)?;
            for w in &res.warnings {
                eprintln!("warning: {w}");
            }
            println!("DC operating point ({} iterations)", res.iterations);
            for (n, v) in res.node_voltages.iter().enumerate() {
                println!("  {:>14}: {:>12.6} V", circuit.node_names[n], v);
            }
            for m in &res.meters {
                let unit = match m.kind {
                    ec_sim::MeterKind::Voltage => "V",
                    ec_sim::MeterKind::Current => "A",
                };
                println!("  meter {:<6}: {:>12.6} {unit}", m.ref_id, m.value);
            }
        }
        "tran" => {
            let circuit = build_circuit(&sch, &opts);
            let res = solve_transient(&circuit, &opts)?;
            for w in &res.warnings {
                eprintln!("warning: {w}");
            }
            println!(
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
                println!(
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
                println!("  meter {:<6}: min {:>11.5}  max {:>11.5} {unit}", m.ref_id, min, max);
            }
            if let Some(path) = csv {
                let mut out = String::from("time");
                for name in &circuit.node_names {
                    out.push(',');
                    out.push_str(name);
                }
                out.push('\n');
                for (i, t) in res.time.iter().enumerate() {
                    out.push_str(&format!("{t:.9}"));
                    for trace in &res.node_voltages {
                        out.push_str(&format!(",{:.9}", trace[i]));
                    }
                    out.push('\n');
                }
                std::fs::write(path, out)?;
                eprintln!("wrote {}", path.display());
            }
        }
        "digital" => {
            let res = simulate_digital(&sch, &opts)?;
            for w in &res.warnings {
                eprintln!("warning: {w}");
            }
            println!(
                "Digital: {} iteration(s), settled={}",
                res.iterations, res.settled
            );
            for s in &res.inputs {
                println!("  input  {:<28}: {}", s.label, if s.value { 1 } else { 0 });
            }
            for s in &res.probes {
                println!("  probe  {:<28}: {}", s.label, if s.value { 1 } else { 0 });
            }
        }
        other => anyhow::bail!("unknown simulation mode {other:?} (use dc, tran or digital)"),
    }
    Ok(())
}

fn cmd_convert(input: &Path, output: &Path, description: &str) -> Result<()> {
    let is_ecsch = input
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ecsch"))
        .unwrap_or(false);
    let (mut sch, desc, header): (Schematic, String, Header) = if is_ecsch {
        let (sch, desc) = ec_core::project::load_project(input).map_err(|e| anyhow::anyhow!(e))?;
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
            ec_core::project::save_project(output, &sch, &desc).map_err(|e| anyhow::anyhow!(e))?;
        }
        "ewb" => {
            let header = if is_ecsch {
                Header::canonical(&desc, 2)
            } else {
                header.with_encryption_type(2)
            };
            let bytes = export_schematic_ewb(&sch, &header)?;
            std::fs::write(output, &bytes)?;
        }
        other => anyhow::bail!("unsupported output extension {other:?} (use .ewb or .ecsch)"),
    }
    let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    eprintln!(
        "converted {} -> {} ({} components, {} wires, {} bytes)",
        input.display(),
        output.display(),
        sch.components.len(),
        sch.wires.len(),
        size
    );
    Ok(())
}

fn cmd_nets(file: &Path) -> Result<()> {
    let raw = std::fs::read(file).context("read file")?;
    let imported = import_bytes(&raw, &file_stem(file))?;
    let sch = &imported.schematic;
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
        println!("net {i:>2}: {}", pins.join("  "));
    }
    Ok(())
}

fn cmd_check(dir: &Path, verbose: bool) -> Result<()> {
    let mut files = Vec::new();
    collect_ewb(dir, &mut files)?;
    files.sort();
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
                println!("READFAIL {}: {e}", f.display());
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
                    println!(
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
                println!("FAIL {}: {e}", f.strip_prefix(dir).unwrap_or(f).display());
            }
        }
    }
    println!(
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
    Ok(())
}

fn collect_ewb(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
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
