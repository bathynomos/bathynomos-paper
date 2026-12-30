//! BathynomOS Paper on a Kindle, whose system still runs beneath: this crate is the only
//! one that knows it.

#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod cover;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod device;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod finger;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod lipc;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod screen;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod system;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod usb;

#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod run {
    use std::env;
    use std::path::PathBuf;
    use std::sync::{Arc, mpsc};

    use crate::device::Kindle;
    use crate::usb;
    use anyhow::{Context, anyhow};
    use bathynomos_paper::app::{self, App, End, Happening};
    use bathynomos_paper::device::Tell;
    use bathynomos_paper::update::Package;
    use bathynomos_paper::words::Language;
    use clap::Parser;

    #[derive(Debug, Parser)]
    #[command(version, about)]
    struct Cli {
        /// Where the places of the reader, the account and the downloads are kept.
        #[arg(long)]
        kept: PathBuf,
        /// Empties this directory once Paper has answered the reader: it tells the starts
        /// that may have been no good. It can be given again for another.
        #[arg(long)]
        starts: Vec<PathBuf>,
        /// Where programs that are fetched can be put, and run.
        #[arg(long)]
        programs: Option<PathBuf>,
        /// The package that a computer copied, whose newer versions are put with those programs.
        #[arg(long, requires = "programs")]
        package: Option<PathBuf>,
        /// Shows the drive to computers through this directory, which `usb.sh` made.
        #[arg(long, requires = "drive")]
        usb: Option<PathBuf>,
        /// The drive that computers see.
        #[arg(long)]
        drive: Option<PathBuf>,
        /// Shows the books of these directories.
        #[arg(value_name = "DIRECTORY", required = true)]
        directories: Vec<PathBuf>,
    }

    /// What the package of a release is called, and holds of what runs.
    const FILE: &str = "bathynomos-paper-kindle.zip";
    const ROOT: &str = "extensions/bathynomos-paper";
    const PARTS: &[&str] = &[
        "bathynomos-paper-kindle",
        "bathynomos-reader-pdf",
        "certificates.pem",
        "run.sh",
        "version",
    ];

    pub fn run() -> anyhow::Result<End> {
        let cli = Cli::parse();
        let locale = env::var("LANG").unwrap_or_default();
        let (tell, happenings) = mpsc::channel();
        let package = cli.package.zip(cli.programs.clone());
        let package = package.map(|(copied, fetched)| Package {
            file: FILE,
            key: include_bytes!("../package/release.pub"),
            root: ROOT,
            parts: PARTS,
            copied,
            fetched,
        });
        let opened = app::open(&cli.kept, cli.programs.as_deref(), package, &locale, &tell)?;
        let events = tell.clone();
        // Once the application has ended, nobody waits for them any more.
        let hear: Tell = Arc::new(move |event| {
            events.send(Happening::Device(event)).ok();
        });
        let device = Kindle::open(&hear, cli.starts).context("cannot take the screen")?;
        if let Some((usb, drive)) = cli.usb.zip(cli.drive) {
            usb::start(usb, drive, hear)?;
        }
        let words = Language::of_locale(&locale).words();
        App::start(device, words, opened, cli.directories, &tell)?
            .run(&happenings)
            .map_err(|error| anyhow!(error).context("the screen shows nothing any more"))
    }
}

#[cfg(all(target_os = "linux", target_arch = "arm"))]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    use bathynomos_paper::app::End;
    use tracing_subscriber::EnvFilter;

    /// As `start.sh` knows it.
    const START_AGAIN: u8 = 75;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    match run::run() {
        Ok(End::Left) => ExitCode::SUCCESS,
        Ok(End::Updated) => ExitCode::from(START_AGAIN),
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "arm")))]
fn main() {
    eprintln!("bathynomos-paper-kindle only runs on a Kindle");
}
