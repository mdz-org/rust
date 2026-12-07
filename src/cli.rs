use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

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
/// Subcommand behavior is implemented in later tasks; for now every command
/// reports that it is not implemented and exits with the usage code.
pub fn run(cli: Cli) -> ExitCode {
    match cli.command {
        Command::Pack(_) | Command::Unpack(_) | Command::Check(_) => {
            eprintln!("not implemented");
            ExitCode::from(2)
        }
    }
}
