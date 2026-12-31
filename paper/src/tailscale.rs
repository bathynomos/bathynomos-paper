//! The way to a server that is only reached through Tailscale (<https://tailscale.com>).
//! Its program is that of its makers, fetched when the reader first needs it. It runs
//! without a part in the kernel, and only while a server is asked away from home.

use std::fs::{self, File, Permissions};
use std::io::{self, Read, Write as _};
use std::mem;
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_reader_core::server::{Account, Hold, Passage, Side, Tunnel};
use flate2::read::GzDecoder;
use rustix::process::{Pid, Signal, kill_process};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tar::Archive;
use tracing::{info, warn};

use crate::fetch::{self, Watched};

/// The version that is fetched, and what its archive for 32-bit ARM adds up to, as
/// `https://pkgs.tailscale.com/stable/` tells.
const VERSION: &str = "1.106.6";
const SUM: &str = "ea9d0c86cc5018233ad4a0669e0ddda5de9b38c97d86782ff59cbfee04d620fc";
const PROGRAM: &str = "tailscaled";
/// Larger than the archive.
const LARGEST: u64 = 128 << 20;
/// As its owner sees this device among theirs, until they name it.
pub const NAME: &str = "bathynomos-paper";
pub const LONGEST_NAME: usize = 63;
/// How long it may take to connect a device that was let in, and to let one in.
const CONNECTS_WITHIN: Duration = Duration::from_secs(20);
const LET_IN_WITHIN: Duration = Duration::from_secs(10 * 60);
/// A name goes to the others after it was taken, which nothing tells.
const NAMED_WITHIN: Duration = Duration::from_secs(5);
const ENDS_WITHIN: Duration = Duration::from_secs(2);
/// How long it stays open for nothing at least: it wakes the processor several times a second,
/// and takes a few seconds to open again.
pub const OPEN_FOR: Duration = Duration::from_secs(2 * 60);
const LOOK_AGAIN: Duration = Duration::from_millis(300);

/// What it is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// The reader gives a server an address: they can let this device in.
    Asked,
    /// A server has such an address. The reader may be away, and is asked nothing.
    Kept,
    /// No server needs it: nothing of it stays on the device.
    Nothing,
    /// Paper ends.
    Over,
}

/// How far it is from leading to a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// How much of the program is there, out of a hundred.
    Fetching(u8),
    /// The reader is to open this page, and to let this device in.
    Asking(String),
    Linked,
    /// This device is not among those of the reader, or no more.
    Unknown,
    Failed,
}

type Tell = Box<dyn Fn(Stage) + Send + Sync>;

pub struct Tailscale {
    /// Its program, and what it keeps. Programs can run there.
    directory: PathBuf,
    tell: Tell,
    /// That of this device among those of the reader.
    name: Mutex<String>,
    /// Held while it is told.
    naming: Mutex<()>,
    need: Mutex<Need>,
    /// Held while it opens, and while it is removed.
    opening: Mutex<()>,
    open: Mutex<Weak<Open>>,
}

/// It runs until this is gone.
struct Open {
    child: Mutex<Child>,
    proxy: String,
    traffic: Arc<Mutex<Traffic>>,
}

/// What comes through it.
struct Traffic {
    holds: usize,
    /// When the last of them ended.
    since: Instant,
    /// Nothing comes through it any more.
    is_closed: bool,
}

struct Held(Arc<Mutex<Traffic>>);

impl Drop for Held {
    fn drop(&mut self) {
        let mut traffic = lock(&self.0);
        traffic.holds -= 1;
        traffic.since = Instant::now();
    }
}

impl Passage for Open {
    fn proxy(&self) -> &str {
        &self.proxy
    }

    fn hold(&self) -> Option<Hold> {
        let mut traffic = lock(&self.traffic);
        if traffic.is_closed || !self.is_running() {
            return None;
        }
        traffic.holds += 1;
        Some(Box::new(Held(Arc::clone(&self.traffic))))
    }
}

impl Open {
    fn is_running(&self) -> bool {
        matches!(lock(&self.child).try_wait(), Ok(None))
    }

    /// Something is about to come through it.
    fn awaits(&self) {
        lock(&self.traffic).since = Instant::now();
    }

    fn end_if_idle(&self, after: Duration) {
        let mut traffic = lock(&self.traffic);
        if traffic.holds == 0 && traffic.since.elapsed() >= after {
            traffic.is_closed = true;
            drop(traffic);
            self.end();
        }
    }

    fn end(&self) {
        let mut child = lock(&self.child);
        if let Err(error) = child.kill().and_then(|()| child.wait()) {
            warn!(%error, "Tailscale may still be running");
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.end();
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tunnel for Tailscale {
    fn open(&self, address: &str) -> io::Result<Option<Arc<dyn Passage>>> {
        if !is_within(address) {
            return Ok(None);
        }
        Ok(Some(self.opened()?))
    }
}

impl Tailscale {
    pub fn new(
        directory: PathBuf,
        name: &str,
        tell: impl Fn(Stage) + Send + Sync + 'static,
    ) -> Self {
        Self {
            directory,
            tell: Box::new(tell),
            name: Mutex::new(name.to_owned()),
            naming: Mutex::default(),
            need: Mutex::new(Need::Kept),
            opening: Mutex::default(),
            open: Mutex::default(),
        }
    }

    fn opened(&self) -> io::Result<Arc<Open>> {
        let _opening = lock(&self.opening);
        self.go_on()?;
        let open = lock(&self.open).upgrade();
        if let Some(open) = open.filter(|open| open.is_running()) {
            open.awaits();
            return Ok(open);
        }
        let open = self.start().inspect_err(|error| {
            warn!(%error, "no server is reached through Tailscale");
            (self.tell)(Stage::Failed);
        })?;
        open.awaits();
        (self.tell)(Stage::Linked);
        Ok(open)
    }

    /// Has the reader see this device under this name. Without a network, they do the next
    /// time that it opens.
    pub fn rename(self: &Arc<Self>, name: &str) {
        name.clone_into(&mut lock(&self.name));
        let tailscale = Arc::clone(self);
        let renaming = thread::Builder::new().name("tailscale".to_owned());
        let renaming = renaming.spawn(move || {
            let named = tailscale.opened().and_then(|open| {
                // It may have been open with the last name.
                tailscale.want()?;
                Ok(open)
            });
            match named {
                Ok(_open) => thread::sleep(NAMED_WITHIN),
                Err(error) => warn!(%error, "the device keeps its name for now"),
            }
        });
        if let Err(error) = renaming {
            warn!(%error, "the device keeps its name for now");
        }
    }

    /// What waits for the reader gives up when they are not there any more.
    pub fn follow(self: &Arc<Self>, need: Need) {
        if mem::replace(&mut *lock(&self.need), need) == need {
            return;
        }
        if matches!(need, Need::Nothing | Need::Over) {
            self.rest();
        }
        if need == Need::Nothing {
            // What opens may take a moment to give up.
            let tailscale = Arc::clone(self);
            let removing = thread::Builder::new().name("tailscale".to_owned());
            let removing = removing.spawn(move || {
                if let Err(error) = tailscale.remove() {
                    warn!(%error, "Tailscale is left on the device");
                }
            });
            if let Err(error) = removing {
                warn!(%error, "Tailscale is left on the device");
            }
        }
    }

    /// Ends it until a server is asked again.
    pub fn rest(&self) {
        let open = lock(&self.open).upgrade();
        if let Some(open) = open {
            open.end();
        }
    }

    /// Ends it if nothing has come through it for a while, unless the reader is giving
    /// the address of a server. To be called now and then.
    pub fn rest_when_idle(&self, after: Duration) {
        if self.need() == Need::Asked {
            return;
        }
        // It may be opening, which waits for the network.
        let Ok(_opening) = self.opening.try_lock() else {
            return;
        };
        let open = lock(&self.open).upgrade();
        if let Some(open) = open {
            open.end_if_idle(after);
        }
    }

    fn remove(&self) -> io::Result<()> {
        let _opening = lock(&self.opening);
        if self.need() != Need::Nothing {
            return Ok(());
        }
        match fs::remove_dir_all(&self.directory) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn need(&self) -> Need {
        *lock(&self.need)
    }

    fn go_on(&self) -> io::Result<()> {
        match self.need() {
            Need::Asked | Need::Kept => Ok(()),
            Need::Nothing | Need::Over => Err(io::Error::other("no server needs it any more")),
        }
    }

    fn start(&self) -> io::Result<Arc<Open>> {
        let program = self.directory.join(format!("{PROGRAM}-{VERSION}"));
        if !program.exists() {
            self.fetch(&program)?;
        }
        // It is free as long as nobody else asks for one at this very moment.
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let local = self.local();
        // Once it is among what can be ended, or not at all.
        let mut last = lock(&self.open);
        self.go_on()?;
        let child = Command::new(&program)
            .arg("--tun=userspace-networking")
            .arg(format!("--statedir={}", self.directory.display()))
            .arg(format!("--socket={}", local.0.display()))
            .arg(format!("--outbound-http-proxy-listen={port}"))
            // Its makers would be told what it does.
            .arg("--no-logs-no-support")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let open = Arc::new(Open {
            child: Mutex::new(child),
            proxy: format!("http://{port}"),
            traffic: Arc::new(Mutex::new(Traffic {
                holds: 0,
                since: Instant::now(),
                is_closed: false,
            })),
        });
        *last = Arc::downgrade(&open);
        drop(last);
        self.connect(&open, &local)?;
        Ok(open)
    }

    fn local(&self) -> Local {
        Local(self.directory.join("socket"))
    }

    fn want(&self) -> io::Result<()> {
        // The last one that is told is the last one that was given.
        let _naming = lock(&self.naming);
        let name = lock(&self.name).clone();
        self.local().want(&name)
    }

    /// One outlives a Paper that was cut short, and holds the socket.
    pub fn end_what_is_left(&self) {
        let started = Instant::now();
        loop {
            let left = self.running();
            if left.is_empty() {
                return;
            }
            if started.elapsed() >= ENDS_WITHIN {
                warn!(?left, "an older Tailscale is still running");
                return;
            }
            for process in left {
                // It may have ended by itself.
                kill_process(process, Signal::KILL).ok();
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// The processes whose program is here.
    fn running(&self) -> Vec<Pid> {
        let (Ok(directory), Ok(processes)) = (self.directory.canonicalize(), fs::read_dir("/proc"))
        else {
            return Vec::new();
        };
        let is_here = |process: &fs::DirEntry| {
            let program = fs::read_link(process.path().join("exe"));
            program.is_ok_and(|program| program.starts_with(&directory))
        };
        let number = |process: fs::DirEntry| process.file_name().to_str()?.parse().ok();
        let processes = processes.flatten().filter(is_here).filter_map(number);
        processes.filter_map(Pid::from_raw).collect()
    }

    /// Waits until this device is among those of the reader.
    fn connect(&self, open: &Open, local: &Local) -> io::Result<()> {
        let started = Instant::now();
        let (mut is_asked, mut last) = (false, None);
        loop {
            self.go_on()?;
            if !open.is_running() {
                return Err(io::Error::other("Tailscale has stopped"));
            }
            // It does not answer at once.
            let standing = local.standing().unwrap_or_default();
            match &*standing.state {
                "Running" => {
                    if let Err(error) = self.want() {
                        warn!(%error, "the device keeps its name for now");
                    }
                    return Ok(());
                }
                "NeedsLogin" if self.need() != Need::Asked => {
                    (self.tell)(Stage::Unknown);
                    return Err(io::Error::other("Tailscale does not know this device"));
                }
                "NeedsLogin" if !is_asked => {
                    self.want()?;
                    local.ask_to_enter()?;
                    is_asked = true;
                }
                "Stopped" => self.want()?,
                _ => {}
            }
            if !standing.page.is_empty() && last.as_ref() != Some(&standing.page) {
                (self.tell)(Stage::Asking(standing.page.clone()));
                last = Some(standing.page);
            }
            let within = if is_asked && self.need() == Need::Asked {
                LET_IN_WITHIN
            } else {
                CONNECTS_WITHIN
            };
            if started.elapsed() >= within {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(LOOK_AGAIN);
        }
    }

    /// The program of another version is of no use. What it kept is.
    fn make_room(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with(&format!("{PROGRAM}-")) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn fetch(&self, program: &Path) -> io::Result<()> {
        info!(version = VERSION, "fetching Tailscale");
        // What it keeps opens the network of its owner.
        fs::create_dir_all(&self.directory)?;
        fs::set_permissions(&self.directory, Permissions::from_mode(0o700))?;
        self.make_room()?;
        let url = format!("https://pkgs.tailscale.com/stable/tailscale_{VERSION}_arm.tgz");
        let archive = fetch::open(&url, LARGEST).map_err(io::Error::other)?;
        let tell = |share| (self.tell)(Stage::Fetching(share));
        let reader = Summed::new(Watched::new(archive, tell, || self.go_on()));
        unpack(reader, SUM, program)
    }
}

/// Takes the program out of the archive that `reader` gives, if it adds up to `sum`.
fn unpack<R: Read>(reader: Summed<R>, sum: &str, program: &Path) -> io::Result<()> {
    let part = program.with_extension("part");
    let unpacked = unpack_part(reader, sum, &part).and_then(|()| fs::rename(&part, program));
    // It would take the room of what the device keeps there.
    if unpacked.is_err() && part.exists() {
        fs::remove_file(&part)?;
    }
    unpacked
}

fn unpack_part<R: Read>(reader: Summed<R>, sum: &str, part: &Path) -> io::Result<()> {
    let mut archive = Archive::new(GzDecoder::new(reader));
    let mut is_there = false;
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.file_name() == Some(PROGRAM.as_ref()) {
            let mut file = File::create(part)?;
            io::copy(&mut entry, &mut file)?;
            file.set_permissions(Permissions::from_mode(0o700))?;
            file.sync_all()?;
            is_there = true;
        }
    }
    let mut reader = archive.into_inner().into_inner();
    io::copy(&mut reader, &mut io::sink())?;
    if is_there && reader.sum() == sum {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "this is not the Tailscale that is known",
    ))
}

/// Adds up what is read.
struct Summed<R> {
    reader: R,
    hash: Sha256,
}

impl<R> Summed<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            hash: Sha256::new(),
        }
    }

    fn sum(self) -> String {
        let bytes = self.hash.finalize();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl<R: Read> Read for Summed<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(into)?;
        self.hash.update(&into[..read]);
        Ok(read)
    }
}

/// How the program is spoken to.
struct Local(PathBuf);

#[derive(Default, Deserialize)]
struct Standing {
    #[serde(rename = "BackendState")]
    state: String,
    /// Where a device is let in.
    #[serde(rename = "AuthURL")]
    page: String,
}

impl Local {
    fn standing(&self) -> io::Result<Standing> {
        let answer = self.ask("GET", "status?peers=false", "")?;
        serde_json::from_str(&answer).map_err(io::Error::other)
    }

    fn want(&self, name: &str) -> io::Result<()> {
        let wanted = json!({
            "WantRunning": true,
            "WantRunningSet": true,
            "Hostname": name,
            "HostnameSet": true,
            // Nothing comes in: what this device keeps to itself would be open to the others.
            "ShieldsUp": true,
            "ShieldsUpSet": true,
        });
        self.ask("PATCH", "prefs", &wanted.to_string())?;
        Ok(())
    }

    fn ask_to_enter(&self) -> io::Result<()> {
        self.ask("POST", "login-interactive", "")?;
        Ok(())
    }

    /// Its answers end with the connection, as they did in HTTP/1.0.
    fn ask(&self, method: &str, path: &str, body: &str) -> io::Result<String> {
        let mut stream = UnixStream::connect(&self.0)?;
        stream.set_read_timeout(Some(CONNECTS_WITHIN))?;
        write!(
            stream,
            "{method} /localapi/v0/{path} HTTP/1.0\r\nHost: local-tailscaled.sock\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        let (head, body) = answer.split_once("\r\n\r\n").unwrap_or_default();
        let status = head.split(' ').nth(1).unwrap_or_default();
        if status.starts_with('2') {
            Ok(body.to_owned())
        } else {
            Err(io::Error::other(format!("Tailscale answers {status}")))
        }
    }
}

/// The name that Tailscale makes of this one, unless nothing is left of it.
pub fn name_of(typed: &str) -> Option<String> {
    let name = typed.chars().filter_map(|c| match c {
        ' ' | '.' | '@' | '_' | '-' => Some('-'),
        _ => c.is_ascii_alphanumeric().then(|| c.to_ascii_lowercase()),
    });
    let name: String = name.take(LONGEST_NAME).collect();
    let name = name.trim_matches('-');
    (!name.is_empty()).then(|| name.to_owned())
}

/// Whether it takes Tailscale to reach the server of this account away from home.
pub fn leads_to(account: &Account) -> bool {
    account.at(Side::Away).is_some_and(is_within)
}

/// Whether this address is one that Tailscale gives.
pub fn is_within(address: &str) -> bool {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or(rest);
    if let Some((host, _)) = host.strip_prefix('[').and_then(|it| it.split_once(']')) {
        let segments = host.parse().map(|host: Ipv6Addr| host.segments());
        return segments.is_ok_and(|it| it[..3] == [0xfd7a, 0x115c, 0xa1e0]);
    }
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    match host.parse().map(|host: Ipv4Addr| host.octets()) {
        Ok([100, second, ..]) => (64..128).contains(&second),
        Ok(_) => false,
        Err(_) => {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            host.ends_with(".ts.net")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader};
    use std::os::unix::net::UnixListener;
    use std::os::unix::process::ExitStatusExt as _;
    use std::sync::mpsc::{self, Receiver};

    use anyhow::Context as _;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(10);

    /// A program that only runs, and what answers in its place.
    struct Fake {
        directory: tempfile::TempDir,
        tailscale: Arc<Tailscale>,
        told: Receiver<Stage>,
        /// What it answers about itself.
        standing: Arc<Mutex<&'static str>>,
        asked: Receiver<String>,
    }

    fn fake(standing: &'static str) -> io::Result<Fake> {
        let directory = tempfile::tempdir()?;
        let kept = directory.path().join("tailscale");
        fs::create_dir(&kept)?;
        let program = kept.join(format!("{PROGRAM}-{VERSION}"));
        fs::write(&program, "#!/bin/sh\nexec sleep 60\n")?;
        fs::set_permissions(&program, Permissions::from_mode(0o700))?;
        let listener = UnixListener::bind(kept.join("socket"))?;
        let standing = Arc::new(Mutex::new(standing));
        let (ask, asked) = mpsc::channel();
        let answer = Arc::clone(&standing);
        thread::spawn(move || -> io::Result<()> {
            loop {
                let (mut stream, _) = listener.accept()?;
                let mut request = String::new();
                let mut lines = BufReader::new(&stream);
                while !request.ends_with("\r\n\r\n") {
                    lines.read_line(&mut request)?;
                }
                let length = request.split("Content-Length: ").nth(1);
                let length = length.and_then(|it| it.lines().next()?.parse().ok());
                lines
                    .take(length.unwrap_or(0))
                    .read_to_string(&mut request)?;
                if !request.starts_with("GET") {
                    ask.send(request).ok();
                }
                let answer = *lock(&answer);
                write!(stream, "HTTP/1.0 200 OK\r\n\r\n{answer}")?;
            }
        });
        let (tell, told) = mpsc::channel();
        let tell = move |stage| {
            tell.send(stage).ok();
        };
        Ok(Fake {
            tailscale: Arc::new(Tailscale::new(kept, "reader", tell)),
            directory,
            told,
            standing,
            asked,
        })
    }

    const UNKNOWN: &str = r#"{"BackendState":"NeedsLogin","AuthURL":""}"#;
    const ASKING: &str = r#"{"BackendState":"NeedsLogin","AuthURL":"https://page"}"#;
    const RUNNING: &str = r#"{"BackendState":"Running","AuthURL":""}"#;

    #[test]
    fn a_reader_lets_the_device_in_and_nothing_stays_when_it_is_of_no_use() -> anyhow::Result<()> {
        let fake = fake(UNKNOWN)?;
        fake.tailscale.follow(Need::Asked);
        let tailscale = Arc::clone(&fake.tailscale);
        let opening = thread::spawn(move || tailscale.open("100.64.0.2"));
        let wanted = fake.asked.recv_timeout(PATIENCE)?;
        assert!(wanted.contains(r#""ShieldsUp":true"#), "{wanted}");
        let entering = fake.asked.recv_timeout(PATIENCE)?;
        assert!(entering.contains("login-interactive"), "{entering}");
        *lock(&fake.standing) = ASKING;
        let page = Stage::Asking("https://page".to_owned());
        assert_eq!(fake.told.recv_timeout(PATIENCE)?, page);
        *lock(&fake.standing) = RUNNING;
        assert_eq!(fake.told.recv_timeout(PATIENCE)?, Stage::Linked);
        let opened = opening.join().map_err(|_| anyhow::anyhow!("it panicked"))?;
        let _passage = opened?.context("no passage")?;

        let running = lock(&fake.tailscale.open).upgrade().context("not open")?;
        fake.tailscale.follow(Need::Kept);
        assert!(running.is_running());
        fake.tailscale.follow(Need::Nothing);
        assert!(!running.is_running());
        let started = Instant::now();
        while fs::read_dir(fake.directory.path())?.next().is_some() {
            anyhow::ensure!(started.elapsed() < PATIENCE, "it is still there");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(fake.tailscale.open("100.64.0.2").is_err());
        Ok(())
    }

    #[test]
    fn a_reader_names_the_device() -> anyhow::Result<()> {
        let fake = fake(RUNNING)?;
        let _passage = fake.tailscale.open("100.64.0.2")?.context("no passage")?;
        let wanted = fake.asked.recv_timeout(PATIENCE)?;
        assert!(wanted.contains(r#""Hostname":"reader""#), "{wanted}");
        fake.tailscale.rename("beside-the-bed");
        let wanted = fake.asked.recv_timeout(PATIENCE)?;
        assert!(
            wanted.contains(r#""Hostname":"beside-the-bed""#),
            "{wanted}"
        );
        Ok(())
    }

    #[test]
    fn a_name_is_one_that_tailscale_takes() {
        assert_eq!(name_of(" My Reader_2! "), Some("my-reader-2".to_owned()));
        assert_eq!(name_of("-é-"), None);
        assert_eq!(name_of(&"a".repeat(80)), Some("a".repeat(63)));
    }

    #[test]
    fn it_ends_once_nothing_comes_through() -> anyhow::Result<()> {
        let fake = fake(RUNNING)?;
        let passage = fake.tailscale.open("100.64.0.2")?.context("no passage")?;
        fake.tailscale.rest_when_idle(OPEN_FOR);
        let hold = passage.hold().context("closed too early")?;
        fake.tailscale.rest_when_idle(Duration::ZERO);
        assert!(passage.hold().is_some());
        drop(hold);
        fake.tailscale.follow(Need::Asked);
        fake.tailscale.rest_when_idle(Duration::ZERO);
        assert!(passage.hold().is_some());
        fake.tailscale.follow(Need::Kept);
        fake.tailscale.rest_when_idle(Duration::ZERO);
        assert!(passage.hold().is_none());
        let again = fake.tailscale.open("100.64.0.2")?.context("no passage")?;
        assert!(again.hold().is_some());
        Ok(())
    }

    #[test]
    fn a_reader_who_is_away_is_asked_nothing() -> anyhow::Result<()> {
        let fake = fake(UNKNOWN)?;
        assert!(fake.tailscale.open("100.64.0.2").is_err());
        assert_eq!(fake.told.recv_timeout(PATIENCE)?, Stage::Unknown);
        assert!(fake.asked.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn what_an_older_paper_left_is_ended() -> anyhow::Result<()> {
        let fake = fake(RUNNING)?;
        let program = fake.directory.path().join("tailscale/tailscaled-0");
        fs::copy("/bin/sleep", &program)?;
        let mut left = Command::new(&program).arg("60").spawn()?;
        fake.tailscale.end_what_is_left();
        assert_eq!(left.wait()?.signal(), Some(Signal::KILL.as_raw()));
        Ok(())
    }

    #[test]
    fn another_version_takes_the_place_of_the_last_one_alone() -> io::Result<()> {
        let fake = fake(RUNNING)?;
        let kept = fake.directory.path().join("tailscale");
        for name in ["tailscaled-1", "tailscaled-2.part", "tailscaled.state"] {
            fs::write(kept.join(name), "")?;
        }
        fake.tailscale.make_room()?;
        let left = fs::read_dir(&kept)?.map(|entry| Ok(entry?.file_name()));
        let mut left = left.collect::<io::Result<Vec<_>>>()?;
        left.sort();
        assert_eq!(left, ["socket", "tailscaled.state"]);
        Ok(())
    }

    #[test]
    fn only_the_addresses_of_tailscale_go_through_it() {
        for address in [
            "100.64.0.2:25600",
            "http://100.127.1.1/komga",
            "nas.tail1234.ts.net",
            "https://NAS.tail1234.ts.net.:443/",
            "http://[fd7a:115c:a1e0::1]:25600",
        ] {
            assert!(is_within(address), "{address}");
        }
        for address in [
            "192.168.1.20:25600",
            "100.128.0.1",
            "http://100.example.org",
            "ts.net.example.org",
            "[fd00::1]",
        ] {
            assert!(!is_within(address), "{address}");
        }
    }

    fn archive() -> io::Result<Vec<u8>> {
        let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for (name, content) in [("tailscale", "other"), ("tailscaled", "program")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            let path = format!("tailscale_1_arm/{name}");
            archive.append_data(&mut header, path, content.as_bytes())?;
        }
        archive.into_inner()?.finish()
    }

    #[test]
    fn only_the_program_that_is_known_is_kept() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let program = directory.path().join("tailscaled-1");
        let archive = archive()?;
        let read = || Summed::new(&*archive);

        assert!(unpack(read(), "another", &program).is_err());
        assert_eq!(fs::read_dir(directory.path())?.count(), 0);

        let mut whole = read();
        io::copy(&mut whole, &mut io::sink())?;
        unpack(read(), &whole.sum(), &program)?;
        assert_eq!(fs::read_to_string(&program)?, "program");
        assert_eq!(fs::metadata(&program)?.permissions().mode() & 0o777, 0o700);
        Ok(())
    }
}
