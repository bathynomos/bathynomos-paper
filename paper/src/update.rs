//! A newer version of Paper, fetched when the reader asks for it. It is put beside the one
//! that runs, which comes back if it is no good: what starts Paper sees to that.

use std::fs::{self, File, Permissions};
use std::io::{self, Cursor, Read};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

use anyhow::{Context as _, ensure};
use bathynomos_kit::copying::free_space;
use bathynomos_kit::news;
use bathynomos_kit::releases::{self, Release, Version};
use ring::signature::{ED25519, UnparsedPublicKey};
use tracing::warn;
use zip::ZipArchive;

use crate::app::Happening;
use crate::fetch::{self, Watched};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The same as the reader sees it, in all the languages.
pub const THIS_VERSION: &str = concat!("Version ", env!("CARGO_PKG_VERSION"));
/// As the changelogs name it.
const NAME: &str = "Paper";
/// The directory of a version that has something until it answers the reader.
const TRIAL: &str = "trial";
/// The number of the repository of Paper, which stays when it is renamed.
const REPOSITORY: u64 = 1_516_579_629;
/// Larger than any package.
const LARGEST: u64 = 64 << 20;
const SIGNATURE: u64 = 64;
/// What is left to the system of the device, in bytes.
const SPARE: u64 = 32 << 20;

/// How the package of a maker is made, and where its versions go.
#[derive(Debug, Clone)]
pub struct Package {
    /// The name of its file among those of the release of a version.
    pub file: fn(Version) -> String,
    /// What signs it.
    pub key: &'static [u8],
    /// What is taken out of it, from this directory in it.
    pub root: &'static str,
    pub parts: &'static [&'static str],
    /// The one that was copied to the device.
    pub copied: PathBuf,
    /// Where those that are fetched go.
    pub fetched: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub release: Release,
    /// What is new, one sentence each.
    pub news: Vec<String>,
}

/// What a version brought, as it is told in it and in those that came after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past<'a> {
    pub version: &'a str,
    /// When it came out, as it is told to the reader.
    pub date: &'a str,
    pub news: Vec<&'a str>,
}

/// All the versions up to this one, which comes first, in this language.
pub fn history(language: &str) -> Vec<Past<'static>> {
    past(match language {
        "fr" => include_str!("../../changelog/fr.md"),
        _ => include_str!("../../changelog/en.md"),
    })
}

fn past(changelog: &str) -> Vec<Past<'_>> {
    let mut all = Vec::<Past<'_>>::new();
    for line in changelog.lines() {
        if let Some(version) = line.strip_prefix("## ") {
            all.push(Past {
                version,
                date: "",
                news: Vec::new(),
            });
        } else if let Some(last) = all.last_mut() {
            match line.strip_prefix("- ") {
                Some(sentence) => last.news.push(sentence),
                None if line.is_empty() || line.starts_with('#') => {}
                None => last.date = line,
            }
        }
    }
    all
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Nothing was looked for yet.
    Unknown,
    /// There is none that is newer.
    Newest,
    Looking,
    Found(Found),
    /// How much of it is there, out of a hundred.
    Fetching(Found, u8),
    NotFound,
    /// It did not come whole, or is not one of ours.
    NotFetched(Found),
    /// It is there, and is the next to start.
    Ready(Found),
    /// This version never answered the reader, and the one before came back.
    Failed(String),
}

pub struct Updates {
    package: Package,
    standing: Standing,
    /// The version that opens if the reader goes back.
    before: Option<String>,
    is_given_up: Arc<AtomicBool>,
    /// What was asked last, which may still be under way once it is given up.
    work: Option<JoinHandle<()>>,
    happen: Sender<Happening>,
}

impl Updates {
    pub fn new(package: Package, happen: Sender<Happening>) -> Self {
        let failed = fs::read_to_string(package.fetched.join("failed")).ok();
        let failed = failed.map(|version| version.trim().to_owned());
        // A computer may have brought it, or a newer one, since then.
        let failed = failed.filter(|version| is_newer(version));
        Self {
            before: before(&package),
            package,
            standing: failed.map_or(Standing::Unknown, Standing::Failed),
            is_given_up: Arc::default(),
            work: None,
            happen,
        }
    }

    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// The version that ran before this one, if it is still there.
    pub fn before(&self) -> Option<&str> {
        self.before.as_deref()
    }

    /// Has the version before be the next to start.
    pub fn go_back(&mut self) -> io::Result<()> {
        let fetched = &self.package.fetched;
        drop_at_once(fetched, &fetched.join("paper"))?;
        self.before = None;
        File::open(fetched)?.sync_all()
    }

    /// The reader wants to know. What a new version brings is told in this language.
    pub fn show(&mut self, language: &'static str) {
        match self.standing {
            Standing::Looking
            | Standing::Fetching(..)
            | Standing::Ready(_)
            | Standing::Failed(_) => {}
            Standing::Unknown
            | Standing::Newest
            | Standing::Found(_)
            | Standing::NotFound
            | Standing::NotFetched(_) => self.look(language),
        }
    }

    /// Fetches the version that was found, or else looks for one.
    pub fn go_on(&mut self, language: &'static str) {
        match &self.standing {
            Standing::Looking | Standing::Fetching(..) | Standing::Ready(_) => {}
            Standing::Found(found) | Standing::NotFetched(found) => self.fetch(found.clone()),
            Standing::Unknown | Standing::Newest | Standing::NotFound | Standing::Failed(_) => {
                self.look(language);
            }
        }
    }

    fn look(&mut self, language: &'static str) {
        self.standing = Standing::Looking;
        let (happen, file) = (self.happen.clone(), self.package.file);
        self.work(move || {
            let standing = match newer(file, language) {
                Ok(Some(found)) => Standing::Found(found),
                Ok(None) => Standing::Newest,
                Err(error) => {
                    warn!("no version is looked for: {error:#}");
                    Standing::NotFound
                }
            };
            happen.send(Happening::Update(standing)).ok();
        });
    }

    fn fetch(&mut self, found: Found) {
        self.standing = Standing::Fetching(found.clone(), 0);
        self.is_given_up = Arc::default();
        let is_given_up = Arc::clone(&self.is_given_up);
        let (happen, package) = (self.happen.clone(), self.package.clone());
        self.work(move || {
            let tell = |share| {
                let standing = Standing::Fetching(found.clone(), share);
                happen.send(Happening::Update(standing)).ok();
            };
            let fetched = fetch(&package, &found.release, tell, &is_given_up);
            let standing = match fetched {
                Ok(()) => Standing::Ready(found),
                Err(_) if is_given_up.load(Ordering::Relaxed) => return,
                Err(error) => {
                    warn!("the version is not fetched: {error:#}");
                    Standing::NotFetched(found)
                }
            };
            happen.send(Happening::Update(standing)).ok();
        });
    }

    pub fn give_up(&mut self) {
        if let Standing::Fetching(found, _) = &self.standing {
            self.is_given_up.store(true, Ordering::Relaxed);
            self.standing = Standing::Found(found.clone());
        }
    }

    /// What comes of the work. Most of it is no news once the reader gave it up.
    pub fn learn(&mut self, standing: Standing) {
        let is_awaited = match (&self.standing, &standing) {
            // It was put before the reader gave it up, or asked for another.
            (Standing::Ready(_), _) => false,
            (now, Standing::Fetching(..) | Standing::NotFetched(_)) => {
                matches!(now, Standing::Fetching(..))
            }
            _ => true,
        };
        if is_awaited {
            self.standing = standing;
        }
    }

    fn work(&mut self, work: impl FnOnce() + Send + 'static) {
        let before = self.work.take();
        self.work = Some(thread::spawn(move || {
            // Both would write at the same place.
            if before.is_some_and(|before| before.join().is_err()) {
                warn!("the last search or download failed");
            }
            work();
        }));
    }
}

/// What runs once the version that was fetched last is gone. That one is this version, or
/// there is nothing to go back from.
fn before(package: &Package) -> Option<String> {
    let version = |directory: &Path, file| {
        let told = fs::read_to_string(directory.join(file)).ok()?;
        Some(told.trim().to_owned())
    };
    let [newest, before] = ["paper", "paper-before"].map(|name| package.fetched.join(name));
    let copied = version(&package.copied, "version")?;
    let runs = |directory: &Path| version(directory, "over").as_ref() == Some(&copied);
    if !runs(&newest) || version(&newest, "version")? != VERSION {
        return None;
    }
    let is_kept = runs(&before);
    let before = version(&before, "version").filter(|_| is_kept);
    Some(before.unwrap_or(copied))
}

/// Than this one.
fn is_newer(version: &str) -> bool {
    let version = version.parse::<Version>().ok();
    version > VERSION.parse().ok()
}

fn newer(file: fn(Version) -> String, language: &str) -> anyhow::Result<Option<Found>> {
    let current: Version = VERSION.parse()?;
    let newest = releases::newest_in(REPOSITORY, file)?;
    let Some(release) = newest.filter(|release| release.version > current) else {
        return Ok(None);
    };
    let changelog = release.changelog(language)?;
    let news = news::read(&changelog, NAME, |version| version > current);
    Ok(Some(Found { release, news }))
}

fn fetch(
    package: &Package,
    release: &Release,
    tell: impl FnMut(u8),
    is_given_up: &AtomicBool,
) -> anyhow::Result<()> {
    let go_on = || match is_given_up.load(Ordering::Relaxed) {
        true => Err(io::Error::other("the reader gave it up")),
        false => Ok(()),
    };
    let mut signature = Vec::new();
    let (mut reader, _) = fetch::open(&format!("{}.sig", release.address), SIGNATURE)?;
    reader.read_to_end(&mut signature)?;
    let mut archive = Vec::new();
    let reader = fetch::open(&release.address, LARGEST)?;
    Watched::new(reader, tell, go_on).read_to_end(&mut archive)?;
    install(package, release.version, &archive, &signature, go_on)
}

/// Has the version of this archive be the next to run, if it is the one that is wanted.
fn install(
    package: &Package,
    version: Version,
    archive: &[u8],
    signature: &[u8],
    go_on: impl FnOnce() -> io::Result<()>,
) -> anyhow::Result<()> {
    UnparsedPublicKey::new(&ED25519, package.key)
        .verify(archive, signature)
        .ok()
        .context("it is not signed by us")?;
    let new = package.fetched.join("paper.new");
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    fs::create_dir_all(&new)?;
    let unpacked = unpack(package, archive, &new, version).and_then(|()| Ok(go_on()?));
    if unpacked.is_err() {
        fs::remove_dir_all(&new)?;
    }
    unpacked?;
    Ok(put(&package.fetched, &new)?)
}

/// Takes the version out of its package, if it is the one that the release tells.
fn unpack(package: &Package, archive: &[u8], new: &Path, version: Version) -> anyhow::Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(archive))?;
    let mut needed = SPARE;
    for part in package.parts {
        needed += archive.by_name(&format!("{}/{part}", package.root))?.size();
    }
    ensure!(free_space(new)? >= needed, "there is no room for it");
    for part in package.parts {
        let mut entry = archive.by_name(&format!("{}/{part}", package.root))?;
        let mut file = File::create(new.join(part))?;
        io::copy(&mut entry, &mut file)?;
        file.set_permissions(Permissions::from_mode(0o755))?;
        file.sync_all()?;
    }
    let told = fs::read_to_string(new.join("version"))?;
    // An older one, signed too, could be given in its place.
    ensure!(told.trim().parse::<Version>()? == version, "it is {told}");
    // It is left when a computer brings another package than this one.
    let over = package.copied.join("version");
    fs::copy(&over, new.join("over")).context("the package of this device has no version")?;
    File::open(new.join("over"))?.sync_all()?;
    let trial = new.join(TRIAL);
    fs::create_dir(&trial)?;
    File::create(trial.join("new"))?.sync_all()?;
    File::open(trial)?.sync_all()?;
    Ok(File::open(new)?.sync_all()?)
}

fn has_any(directory: &Path) -> io::Result<bool> {
    Ok(directory.exists() && fs::read_dir(directory)?.next().is_some())
}

/// With a part of it only, it would still be run.
fn drop_at_once(fetched: &Path, version: &Path) -> io::Result<()> {
    let gone = fetched.join("gone");
    if gone.exists() {
        fs::remove_dir_all(&gone)?;
    }
    if version.exists() {
        fs::rename(version, &gone)?;
        fs::remove_dir_all(&gone)?;
    }
    Ok(())
}

/// Has the new version be the next to run, on trial. The power may go at any moment.
fn put(fetched: &Path, new: &Path) -> io::Result<()> {
    let [newest, before] = ["paper", "paper-before"].map(|name| fetched.join(name));
    let failed = fetched.join("failed");
    if failed.exists() {
        fs::remove_file(failed)?;
    }
    if newest.exists() {
        // The one to come back to has answered the reader.
        let is_proven = !has_any(&newest.join(TRIAL))?;
        let gone = if is_proven { &before } else { &newest };
        drop_at_once(fetched, gone)?;
        if is_proven {
            fs::rename(&newest, &before)?;
        }
    }
    fs::rename(new, &newest)?;
    File::open(fetched)?.sync_all()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use ring::signature::{Ed25519KeyPair, KeyPair as _};
    use tempfile::TempDir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    const PARTS: &[&str] = &["program", "version"];

    fn key() -> anyhow::Result<Ed25519KeyPair> {
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]);
        key.ok().context("the key is no good")
    }

    fn archive(version: &str) -> anyhow::Result<Vec<u8>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [("program", version), ("version", version), ("other", "")] {
            archive.start_file(format!("paper/{name}"), SimpleFileOptions::default())?;
            archive.write_all(content.as_bytes())?;
        }
        Ok(archive.finish()?.into_inner())
    }

    /// A device whose computer brought it the version 1.0.0.
    struct Device {
        root: TempDir,
        package: Package,
    }

    impl Device {
        fn new() -> anyhow::Result<Self> {
            let root = tempfile::tempdir()?;
            let copied = root.path().join("copied");
            fs::create_dir(&copied)?;
            fs::write(copied.join("version"), "1.0.0")?;
            let package = Package {
                file: |version| format!("paper-{version}.zip"),
                key: Box::leak(key()?.public_key().as_ref().into()),
                root: "paper",
                parts: PARTS,
                copied,
                fetched: root.path().join("fetched"),
            };
            Ok(Self { root, package })
        }

        fn install(&self, version: &str, archive: &[u8]) -> anyhow::Result<()> {
            let signature = key()?.sign(archive);
            let version = version.parse()?;
            install(&self.package, version, archive, signature.as_ref(), || {
                Ok(())
            })
        }

        fn read(&self, file: &str) -> Option<String> {
            fs::read_to_string(self.root.path().join("fetched").join(file)).ok()
        }
    }

    #[test]
    fn a_version_is_on_trial_and_the_one_before_is_kept() -> anyhow::Result<()> {
        let device = Device::new()?;
        device.install("1.1.0", &archive("1.1.0")?)?;
        assert_eq!(device.read("paper/program").as_deref(), Some("1.1.0"));
        assert_eq!(device.read("paper/over").as_deref(), Some("1.0.0"));
        assert_eq!(device.read("paper/other"), None);
        assert!(device.read("paper/trial/new").is_some());

        fs::write(device.package.fetched.join("failed"), "1.2.0")?;
        fs::remove_file(device.package.fetched.join("paper/trial/new"))?;
        // The second never answered the reader: it is not one to come back to.
        for version in ["1.2.0", "1.3.0"] {
            device.install(version, &archive(version)?)?;
        }
        assert_eq!(device.read("paper/program").as_deref(), Some("1.3.0"));
        assert_eq!(
            device.read("paper-before/program").as_deref(),
            Some("1.1.0")
        );
        assert_eq!(device.read("failed"), None);
        let mode = fs::metadata(device.package.fetched.join("paper/program"))?;
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        Ok(())
    }

    #[test]
    fn the_reader_goes_back_to_what_ran_before() -> anyhow::Result<()> {
        let device = Device::new()?;
        let updates = || {
            let (happen, _) = std::sync::mpsc::channel();
            Updates::new(device.package.clone(), happen)
        };
        assert_eq!(updates().before(), None);
        // This version runs from the package itself.
        device.install("999.0.0", &archive("999.0.0")?)?;
        assert_eq!(updates().before(), None);

        fs::remove_dir_all(&device.package.fetched)?;
        device.install(VERSION, &archive(VERSION)?)?;
        assert_eq!(updates().before(), Some("1.0.0"));

        fs::remove_dir_all(&device.package.fetched)?;
        device.install("0.1.0", &archive("0.1.0")?)?;
        fs::remove_file(device.package.fetched.join("paper/trial/new"))?;
        device.install(VERSION, &archive(VERSION)?)?;
        let mut updates = updates();
        assert_eq!(updates.before(), Some("0.1.0"));
        updates.go_back()?;
        assert_eq!(updates.before(), None);
        assert_eq!(device.read("paper/version"), None);
        assert_eq!(
            device.read("paper-before/version").as_deref(),
            Some("0.1.0")
        );
        Ok(())
    }

    #[test]
    fn what_is_not_the_version_that_was_found_changes_nothing() -> anyhow::Result<()> {
        let device = Device::new()?;
        device.install("1.1.0", &archive("1.1.0")?)?;
        // Someone else signed it, it is an older one, or the reader gave it up.
        let archive = archive("1.0.1")?;
        let version = "1.2.0".parse()?;
        assert!(install(&device.package, version, &archive, &[0; 64], || Ok(())).is_err());
        assert!(device.install("1.2.0", &archive).is_err());
        let signature = key()?.sign(&archive);
        let given_up = || Err(io::Error::other("given up"));
        let version = "1.0.1".parse()?;
        let installed = install(
            &device.package,
            version,
            &archive,
            signature.as_ref(),
            given_up,
        );
        assert!(installed.is_err());

        assert_eq!(device.read("paper/program").as_deref(), Some("1.1.0"));
        assert!(!device.package.fetched.join("paper.new").exists());
        assert!(!device.package.fetched.join("paper-before").exists());
        Ok(())
    }

    #[test]
    fn each_language_tells_what_this_version_brings() -> anyhow::Result<()> {
        let this: Version = VERSION.parse()?;
        let [english, french] = ["en", "fr"].map(history);
        for all in [&english, &french] {
            let first = all.first().context("there is no version")?;
            assert_eq!(first.version.parse::<Version>()?, this);
            assert!(
                all.iter()
                    .all(|it| !it.date.is_empty() && !it.news.is_empty())
            );
        }
        let counts = |all: &[Past<'_>]| {
            let counts = all.iter().map(|it| (it.version, it.news.len()));
            counts
                .map(|(version, count)| (version.to_owned(), count))
                .collect::<Vec<_>>()
        };
        assert_eq!(counts(&english), counts(&french));
        Ok(())
    }

    #[test]
    fn a_version_that_failed_is_told_until_a_newer_one_runs() -> anyhow::Result<()> {
        let device = Device::new()?;
        fs::create_dir(&device.package.fetched)?;
        for (failed, expected) in [
            ("999.0.0\n", Standing::Failed("999.0.0".to_owned())),
            (VERSION, Standing::Unknown),
            ("", Standing::Unknown),
        ] {
            fs::write(device.package.fetched.join("failed"), failed)?;
            let (happen, _) = std::sync::mpsc::channel();
            let updates = Updates::new(device.package.clone(), happen);
            assert_eq!(*updates.standing(), expected);
        }
        Ok(())
    }
}
