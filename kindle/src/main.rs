//! BathynomOS Paper on a Kindle, whose system still runs beneath: this crate is the only
//! one that knows it.

#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod bluetooth;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod buttons;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod chime;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod cover;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod device;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod drive;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod finger;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod framework;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod hold;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod lipc;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod screen;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod sound;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod startup;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod system;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod volume;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
mod run {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use crate::device::Kindle;
    use crate::drive::{self, Drive, PORT};
    use crate::hold::{self, Hold};
    use crate::lipc;
    use anyhow::{Context, anyhow, ensure};
    use bathynomos_paper::app::{self, App, Directories, End, Happening};
    use bathynomos_paper::cable::Waiting;
    use bathynomos_paper::device::{Event, Tell};
    use bathynomos_paper::screen::cable::Cable;
    use bathynomos_paper::update::Package;
    use bathynomos_paper::words::{Language, Words};
    use clap::Parser;
    use tracing::{error, warn};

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
        /// What `start.sh` gave before the version 0.4.0, for the cable. It may be that old.
        #[arg(long, hide = true)]
        usb: Option<PathBuf>,
        #[arg(long, hide = true)]
        drive: Option<PathBuf>,
        /// Shows the books of these directories.
        #[arg(value_name = "DIRECTORY", required = true)]
        directories: Vec<PathBuf>,
    }

    /// What the package of a release holds of what runs.
    const ROOT: &str = "extensions/bathynomos-paper";
    const PARTS: &[&str] = &[
        "bathynomos-paper-kindle",
        "bathynomos-reader-pdf",
        "certificates.pem",
        "run.sh",
        "version",
    ];

    /// What `start.sh` tells of the cable: a computer may ask for the drive, or it is to
    /// have it now. Versions that know nothing of it are not disturbed.
    const CABLE: &str = "PAPER_CABLE";

    /// What the window manager told `start.sh` of the way the Kindle is held.
    const HELD: &str = "PAPER_HELD";

    fn hold() -> Hold {
        Hold::new(env::var(HELD).is_ok_and(|held| held == hold::DOWN))
    }

    pub fn run() -> anyhow::Result<End> {
        let cli = Cli::parse();
        let locale = env::var("LANG").unwrap_or_default();
        let words = Language::of_locale(&locale).words();
        match env::var(CABLE).as_deref() {
            Ok("given") => give(&cli, words),
            Ok("followed") => read(cli, &locale, words, true),
            _ => read(cli, &locale, words, false),
        }
    }

    /// Has a computer use the drive, until it is back.
    fn give(cli: &Cli, words: &'static Words) -> anyhow::Result<End> {
        /// The port is looked at this often: the system may not tell what happens there.
        const EVERY: Duration = Duration::from_secs(1);

        let drive = Drive::find().context("the drive is not known")?;
        let (tell, events) = mpsc::channel();
        let (hear, left) = (tell.clone(), tell);
        let hear: Tell = Arc::new(move |event| {
            hear.send(Some(event)).ok();
        });
        let device = Kindle::open(
            &hear,
            &hold(),
            Vec::new(),
            None,
            None,
            None,
            Some(&cli.kept),
        )
        .context("cannot take the screen")?;
        let mut waiting = Waiting::start(device, words, &cli.kept)?;
        let _watch = lipc::watch(PORT, "usbUnconfigured", move |event| {
            if event.is_some() {
                left.send(None).ok();
            }
        })?;
        if !drive.give()? {
            waiting.end();
            return Ok(End::Left);
        }
        loop {
            match events.recv_timeout(EVERY) {
                Ok(Some(event)) => waiting.hear(event)?,
                Ok(None) => break,
                Err(RecvTimeoutError::Timeout) if drive.is_given() => waiting.keep_time()?,
                Err(_) => break,
            }
        }
        drive.take_back(|| {
            if let Err(error) = waiting.show(Cable::Checked) {
                warn!(%error, "the reader is not told that the drive is checked");
            }
        })?;
        waiting.end();
        Ok(End::Left)
    }

    /// Where the sounds go, beside the books. The reader finds it on their computer.
    fn beside(books: &[PathBuf], name: &str) -> PathBuf {
        let sounds = books.first().map(|it| it.with_file_name(name));
        let sounds = sounds.unwrap_or_default();
        if let Err(error) = fs::create_dir_all(&sounds) {
            warn!(%error, name, "there is no directory for the sounds");
        }
        sounds
    }

    fn read(
        cli: Cli,
        locale: &str,
        words: &'static Words,
        follows_cable: bool,
    ) -> anyhow::Result<End> {
        let (tell, happenings) = mpsc::channel();
        let package = cli.package.clone().zip(cli.programs.clone());
        let package = package.map(|(copied, fetched)| Package {
            file: |version| format!("bathynomos-paper-kindle-{version}.zip"),
            key: include_bytes!("../package/release.pub"),
            root: ROOT,
            parts: PARTS,
            copied,
            fetched,
        });
        let opened = app::open(&cli.kept, cli.programs.as_deref(), package, locale, &tell)?;
        let events = tell.clone();
        // Once the application has ended, nobody waits for them any more.
        let hear: Tell = Arc::new(move |event| {
            events.send(Happening::Device(event)).ok();
        });
        // What is kept is in the extension, wherever the package opens from.
        let extension = cli.package.as_ref().and(cli.kept.parent());
        let device = Kindle::open(
            &hear,
            &hold(),
            cli.starts,
            cli.programs.as_deref(),
            cli.package.as_deref(),
            extension,
            Some(&cli.kept),
        )
        .context("cannot take the screen")?;
        let gives_drive = follows_cable
            && Drive::find()
                .inspect_err(|error| warn!(%error, "a computer cannot have the drive"))
                .is_ok();
        let _watches = gives_drive
            .then(|| drive::watch_cable(move || hear(Event::Computer)))
            .transpose()?;
        let directories = Directories {
            audiobooks: beside(&cli.directories, "audiobooks"),
            music: beside(&cli.directories, "music"),
            books: cli.directories,
        };
        let (end, mut device) = App::start(device, words, opened, directories, &tell)?
            .run(&happenings)
            .map_err(|error| anyhow!(error).context("the screen shows nothing any more"))?;
        device.finish();
        let stopped = match end {
            // It opens again if it is still there.
            End::Removed if !device.uninstall() => return Ok(End::Updated),
            End::Restarted | End::Removed => stop("-r", &happenings),
            End::TurnedOff => stop("-P", &happenings),
            End::Left | End::Updated | End::Wanted => Ok(()),
        };
        if let Err(error) = stopped {
            error!("the device goes on: {error:#}");
        }
        drop(device);
        Ok(end)
    }

    /// The system stops all that runs, then the device, or starts it again. The screen stays
    /// taken until its windows are gone: what is beneath would come back for a moment.
    fn stop(how: &str, happenings: &Receiver<Happening>) -> anyhow::Result<()> {
        /// They are among the first to go.
        const GONE_WITHIN: Duration = Duration::from_secs(60);

        let status = Command::new("/sbin/shutdown").args([how, "now"]).status()?;
        ensure!(status.success(), "{status}");
        let end = Instant::now() + GONE_WITHIN;
        while let Ok(happening) = happenings.recv_timeout(end - Instant::now()) {
            if matches!(happening, Happening::Device(Event::Quit)) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(all(target_os = "linux", target_arch = "arm"))]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    use bathynomos_paper::app::End;
    use tracing_subscriber::EnvFilter;

    /// As `start.sh` knows it.
    const START_AGAIN: u8 = 75;
    const DRIVE_WANTED: u8 = 76;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    match run::run() {
        Ok(End::Left | End::Restarted | End::TurnedOff | End::Removed) => ExitCode::SUCCESS,
        Ok(End::Updated) => ExitCode::from(START_AGAIN),
        Ok(End::Wanted) => ExitCode::from(DRIVE_WANTED),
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
