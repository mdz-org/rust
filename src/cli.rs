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
pub fn run(cli: Cli) -> ExitCode {
    match cli.command {
        Command::Pack(args) => run_pack(args),
        Command::Check(args) => run_check(args),
        Command::Unpack(args) => run_unpack(args),
    }
}

fn run_pack(args: PackArgs) -> ExitCode {
    let out = match args.output {
        Some(out) => out,
        None => match default_output(&args.dir) {
            Ok(out) => out,
            Err(message) => return usage_error(args.json, &message),
        },
    };

    let (root, out) = match pack::resolve_pack_paths(&args.dir, &out) {
        Ok(paths) => paths,
        Err(pack::PathError::Usage(message)) => return usage_error(args.json, &message),
        Err(pack::PathError::Io(message)) => return io_error(args.json, &message),
    };

    match pack::pack_to(&root, &out, args.seal) {
        Ok(report) => {
            if args.json {
                println!("{}", to_json(&report));
            }
            ExitCode::SUCCESS
        }
        Err(report) if is_io_error(&report) => {
            print_human(&report);
            if args.json {
                println!("{}", empty_json());
            }
            ExitCode::from(3)
        }
        Err(report) => {
            if args.json {
                println!("{}", to_json(&report));
            } else {
                print_human(&report);
            }
            ExitCode::from(1)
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
        Err(message) => return io_error(args.json, &message),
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
        Err(message) => io_error(args.json, &message),
    }
}

/// Default output path.
///
/// For a normal directory path, `<directory-name>.mdz` in the current
/// directory. For `.`, `..`, or another path without a final normal component,
/// the input directory is resolved and the archive is placed beside it as
/// `<input-name>.mdz`, so the archive never lands inside the input directory.
/// Returns an error when no name can be derived.
fn default_output(dir: &Path) -> Result<PathBuf, String> {
    if let Some(name) = dir.file_name() {
        return Ok(PathBuf::from(format!("{}.mdz", name.to_string_lossy())));
    }

    let cwd = std::env::current_dir()
        .map_err(|err| format!("cannot determine the current directory: {err}"))?;
    let root = dir
        .canonicalize()
        .map_err(|err| format!("cannot resolve `{}`: {err}", dir.display()))?;
    let name = if root == cwd {
        cwd.file_name()
    } else {
        root.file_name()
    }
    .ok_or_else(|| format!("cannot derive an output name for `{}`", dir.display()))?;
    let parent = root
        .parent()
        .ok_or_else(|| format!("cannot derive an output directory for `{}`", dir.display()))?;
    Ok(parent.join(format!("{}.mdz", name.to_string_lossy())))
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

/// Report a usage error: message on stderr, exit code 2.
fn usage_error(json: bool, message: &str) -> ExitCode {
    eprintln!("{message}");
    if json {
        println!("{}", empty_json());
    }
    ExitCode::from(2)
}

/// Report an I/O error: message on stderr, exit code 3.
///
/// With `--json`, the standard envelope is still printed to stdout, but with
/// empty `errors` and `warnings` because the failure happened before or outside
/// validation.
fn io_error(json: bool, message: &str) -> ExitCode {
    eprintln!("{message}");
    if json {
        println!("{}", empty_json());
    }
    ExitCode::from(3)
}

fn empty_json() -> String {
    json!({
        "ok": false,
        "specVersion": "0.1",
        "errors": [],
        "warnings": [],
    })
    .to_string()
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
