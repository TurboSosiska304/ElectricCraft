use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use ec_ewb::decode;
use std::path::PathBuf;

mod mcp;
mod ops;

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
    /// List connected nets of a schematic (.ewb or .ecsch)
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
        Cmd::Info { file } => {
            print!("{}", ops::info_text(&file)?);
            Ok(())
        }
        Cmd::Dump { file } => {
            let raw = std::fs::read(&file)?;
            let dec = decode(&raw)?;
            print!("{}", dec.text());
            Ok(())
        }
        Cmd::Decode { file, output } => {
            eprintln!("{}", ops::decode_file(&file, &output)?);
            Ok(())
        }
        Cmd::Encode {
            document,
            output,
            description,
            encryption_type,
        } => {
            eprintln!(
                "{}",
                ops::encode_document_file(&document, &output, &description, encryption_type)?
            );
            Ok(())
        }
        Cmd::Nets { file } => {
            print!("{}", ops::nets_text(&file)?);
            Ok(())
        }
        Cmd::Check { dir, verbose } => {
            print!("{}", ops::check_text(&dir, verbose)?);
            Ok(())
        }
        Cmd::Json { file } => {
            println!("{}", ops::json_text(&file)?);
            Ok(())
        }
        Cmd::Convert {
            input,
            output,
            description,
        } => {
            eprintln!("{}", ops::convert_file(&input, &output, &description)?);
            Ok(())
        }
        Cmd::Pins { file } => {
            print!("{}", ops::pins_text(&file)?);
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
        } => {
            let out = ops::sim_text(
                &file,
                &mode,
                dt,
                tstop,
                uic,
                &close,
                &inputs,
                csv.as_deref(),
            )?;
            print!("{}", out.stdout);
            eprint!("{}", out.stderr);
            Ok(())
        }
        Cmd::Parts => {
            print!("{}", ops::parts_text());
            Ok(())
        }
        Cmd::Mcp => mcp::serve_stdio().context("MCP stdio loop"),
    }
}
