use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};

use crate::error::{Diagnostic, Options, Report};
use crate::pack;
use crate::unpack;
use crate::validate;

/// Deterministic Markdown archive tool.
#[derive(Debug, Parser)]
#[command(name = "mdz", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create an archive from a directory.
    Pack(PackArgs),
    /// Extract an archive into a directory.
    Unpack(UnpackArgs),
    /// Validate a directory or archive.
    Check(CheckArgs),
}

#[derive(Debug, Args)]
pub struct PackArgs {
    /// Directory containing mdz.json.
    pub dir: PathBuf,

    /// Output archive path.
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Add a seal to the manifest.
    #[arg(long)]
    pub seal: bool,

    /// Emit machine-readable JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UnpackArgs {
    /// Archive to extract.
    pub archive: PathBuf,

    /// Destination directory.
    #[arg(short, long)]
    pub dir: Option<PathBuf>,

    /// Emit machine-readable JSON.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Directory or archive to validate.
    pub path: PathBuf,

    /// Require canonical archive layout.
    #[arg(long)]
    pub canonical: bool,

    /// Require a seal in the manifest.
    #[arg(long)]
    pub require_seal: bool,

    /// Emit machine-readable JSON.
    #[arg(long)]
    pub json: bool,
}

/// Execute the requested command.
///
/// Commands not yet implemented report that fact and exit with the usage code.
pub fn run(cli: Cli) -> ExitCode {
    match cli.command {
        Command::Pack(args) => run_pack(args),
        Command::Check(args) => run_check(args),
        Command::Unpack(args) => run_unpack(args),
    }
}

fn run_pack(args: PackArgs) -> ExitCode {
    let out = args.output.unwrap_or_else(|| default_output(&args.dir));

    match pack::pack_to(&args.dir, &out, args.seal) {
        Ok(report) => {
            if args.json {
                println!("{}", to_json(&report));
            }
            ExitCode::SUCCESS
        }
        Err(report) => {
            let code: u8 = if is_io_error(&report) { 3 } else { 1 };
            if args.json {
                println!("{}", to_json(&report));
            } else {
                print_human(&report);
            }
            ExitCode::from(code)
        }
    }
}

fn run_check(args: CheckArgs) -> ExitCode {
    let opts = Options {
        canonical: args.canonical,
        require_seal: args.require_seal,
        skip_seal_check: false,
    };

    let report = match validate::validate_target(&args.path, &opts) {
        Ok(report) => report,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(3);
        }
    };

    if args.json {
        println!("{}", to_json(&report));
    } else {
        print_human(&report);
    }

    let code: u8 = if report.ok() {
        0
    } else if is_io_error(&report) {
        3
    } else {
        1
    };
    ExitCode::from(code)
}

fn run_unpack(args: UnpackArgs) -> ExitCode {
    let target = args.dir.unwrap_or_else(|| default_target(&args.archive));

    match unpack::unpack_file(&args.archive, &target) {
        Ok(report) => {
            let code: u8 = if report.ok() { 0 } else { 1 };
            if args.json {
                println!("{}", to_json(&report));
            } else {
                print_human(&report);
            }
            ExitCode::from(code)
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(3)
        }
    }
}

/// Default output path: `<directory-file-name>.mdz` in the current directory.
fn default_output(dir: &Path) -> PathBuf {
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "package".to_string());
    PathBuf::from(format!("{name}.mdz"))
}

/// Default extraction target: the archive file stem in the current directory.
fn default_target(archive: &Path) -> PathBuf {
    archive
        .file_stem()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("package"))
}

/// `E206` is the package reader's I/O diagnostic; it maps to exit code 3.
fn is_io_error(report: &Report) -> bool {
    report
        .errors
        .iter()
        .any(|diagnostic| diagnostic.code == "E206")
}

fn print_human(report: &Report) {
    for diagnostic in report.errors.iter().chain(&report.warnings) {
        match &diagnostic.path {
            Some(path) => eprintln!("{} {}: {}", diagnostic.code, path, diagnostic.message),
            None => eprintln!("{}: {}", diagnostic.code, diagnostic.message),
        }
    }
}

fn to_json(report: &Report) -> String {
    let errors: Vec<Value> = report.errors.iter().map(diagnostic_json).collect();
    let warnings: Vec<Value> = report.warnings.iter().map(diagnostic_json).collect();
    json!({
        "ok": report.ok(),
        "specVersion": "0.1",
        "errors": errors,
        "warnings": warnings,
    })
    .to_string()
}

fn diagnostic_json(diagnostic: &Diagnostic) -> Value {
    json!({
        "code": diagnostic.code,
        "path": diagnostic.path,
        "message": diagnostic.message,
    })
}
