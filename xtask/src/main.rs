//! Developer tasks, run as `cargo xtask <command>`.

mod bundle;

use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "BathynomOS Paper developer tasks")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Gather what is copied to the drive of a Kindle, from what `package.sh` built.
    Bundle {
        /// What `kindle/package/dependencies.sh` made.
        #[arg(long)]
        dependencies: PathBuf,
        /// The directory to make.
        directory: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    match Cli::parse().command {
        Task::Bundle {
            dependencies,
            directory,
        } => bundle::make(&root, &dependencies, &directory),
    }
}
