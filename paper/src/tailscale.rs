//! The way to a server that is only reached through Tailscale (<https://tailscale.com>).
//! Its program is that of its makers, fetched when the reader first needs it. It runs
//! without a part in the kernel, and only while a server is asked away from home.

use std::fs::{self, File, Permissions};
use std::io::{self, Read, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_kit::http;
use bathynomos_reader_core::server::{Passage, Tunnel};
use flate2::read::GzDecoder;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tar::Archive;
use tracing::{info, warn};
use ureq::Agent;

/// The version that is fetched, and what its archive for 32-bit ARM adds up to, as
/// `https://pkgs.tailscale.com/stable/` tells.
const VERSION: &str = "1.106.6";
const SUM: &str = "ea9d0c86cc5018233ad4a0669e0ddda5de9b38c97d86782ff59cbfee04d620fc";
const PROGRAM: &str = "tailscaled";
/// Larger than the archive.
const LARGEST: u64 = 128 << 20;
const SILENT_FOR: Duration = Duration::from_secs(30);
/// As its owner sees this device among theirs.
const NAME: &str = "bathynomos-paper";
/// How long it may take to connect a device that was let in, and to let one in.
const CONNECTS_WITHIN: Duration = Duration::from_secs(20);
const LET_IN_WITHIN: Duration = Duration::from_secs(10 * 60);
const LOOK_AGAIN: Duration = Duration::from_millis(300);

/// What the reader waits for the first time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// How much of the program is there, out of a hundred.
    Fetching(u8),
    /// They are to open this page, and to let this device in.
    Asking(String),
    Failed,
}

type Tell = Box<dyn Fn(Stage) + Send + Sync>;

pub struct Tailscale {
    /// Its program, and what it keeps. Programs can run there.
    directory: PathBuf,
    tell: Tell,
    /// Whether the reader is there to let this device in.
    may_ask: AtomicBool,
    /// Held while it opens.
    opening: Mutex<()>,
    open: Mutex<Weak<Open>>,
}

/// It runs until this is gone.
struct Open {
    child: Mutex<Child>,
    proxy: String,
}

impl Passage for Open {
    fn proxy(&self) -> &str {
        &self.proxy
    }
}

impl Open {
    fn is_running(&self) -> bool {
        matches!(lock(&self.child).try_wait(), Ok(None))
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
        let _opening = lock(&self.opening);
        let open = lock(&self.open).upgrade();
        if let Some(open) = open.filter(|open| open.is_running()) {
            return Ok(Some(open));
        }
        let open = self.start().inspect_err(|error| {
            warn!(%error, "no server is reached through Tailscale");
            self.say(Stage::Failed);
        })?;
        *lock(&self.open) = Arc::downgrade(&open);
        Ok(Some(open))
    }
}

impl Tailscale {
    /// Tells what the reader waits for, only while [`Self::allow_asking`] is on.
    pub fn new(directory: PathBuf, tell: impl Fn(Stage) + Send + Sync + 'static) -> Self {
        Self {
            directory,
            tell: Box::new(tell),
            may_ask: AtomicBool::new(false),
            opening: Mutex::default(),
            open: Mutex::default(),
        }
    }

    /// Whether the reader is there to let this device in. What waits for them gives up
    /// when they are not any more.
    pub fn allow_asking(&self, is_there: bool) {
        self.may_ask.store(is_there, Ordering::Relaxed);
    }

    /// Ends it until a server is asked again.
    pub fn rest(&self) {
        let open = lock(&self.open).upgrade();
        if let Some(open) = open {
            open.end();
        }
    }

    /// Leaves nothing of it on the device.
    pub fn remove(&self) -> io::Result<()> {
        self.rest();
        match fs::remove_dir_all(&self.directory) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn may_ask(&self) -> bool {
        self.may_ask.load(Ordering::Relaxed)
    }

    fn say(&self, stage: Stage) {
        if self.may_ask() {
            (self.tell)(stage);
        }
    }

    fn start(&self) -> io::Result<Arc<Open>> {
        let program = self.directory.join(format!("{PROGRAM}-{VERSION}"));
        if !program.exists() {
            self.fetch(&program)?;
        }
        // It is free as long as nobody else asks for one at this very moment.
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let socket = self.directory.join("socket");
        let child = Command::new(&program)
            .arg("--tun=userspace-networking")
            .arg(format!("--statedir={}", self.directory.display()))
            .arg(format!("--socket={}", socket.display()))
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
        });
        // From now on it can be ended.
        *lock(&self.open) = Arc::downgrade(&open);
        self.connect(&open, &Local(socket))?;
        Ok(open)
    }

    /// Waits until this device is among those of the reader.
    fn connect(&self, open: &Open, local: &Local) -> io::Result<()> {
        let started = Instant::now();
        let (mut is_asked, mut last) = (false, None);
        loop {
            if !open.is_running() {
                return Err(io::Error::other("Tailscale has stopped"));
            }
            // It does not answer at once.
            let standing = local.standing().unwrap_or_default();
            match &*standing.state {
                "Running" => return Ok(()),
                "NeedsLogin" if !self.may_ask() => {
                    return Err(io::Error::other("Tailscale does not know this device"));
                }
                "NeedsLogin" if !is_asked => {
                    local.ask_to_enter()?;
                    is_asked = true;
                }
                "Stopped" => local.want()?,
                _ => {}
            }
            if !standing.page.is_empty() && last.as_ref() != Some(&standing.page) {
                self.say(Stage::Asking(standing.page.clone()));
                last = Some(standing.page);
            }
            let within = if is_asked {
                LET_IN_WITHIN
            } else {
                CONNECTS_WITHIN
            };
            if started.elapsed() >= within || is_asked && !self.may_ask() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(LOOK_AGAIN);
        }
    }

    fn fetch(&self, program: &Path) -> io::Result<()> {
        info!(version = VERSION, "fetching Tailscale");
        // What it keeps opens the network of its owner.
        fs::create_dir_all(&self.directory)?;
        fs::set_permissions(&self.directory, Permissions::from_mode(0o700))?;
        let config = http::config()
            .timeout_global(None)
            .timeout_per_read(Some(SILENT_FOR));
        let agent: Agent = config.build().into();
        let url = format!("https://pkgs.tailscale.com/stable/tailscale_{VERSION}_arm.tgz");
        let mut answer = agent.get(url).call().map_err(io::Error::other)?;
        let length = answer.body().content_length().unwrap_or(LARGEST);
        let reader = answer.body_mut().with_config().limit(LARGEST).reader();
        let mut told = None;
        let reader = Summed::new(reader, |read: u64| {
            let share = (100 * read / length.max(1)).min(100) as u8;
            if told.replace(share) != Some(share) {
                self.say(Stage::Fetching(share));
            }
        });
        unpack(reader, SUM, program)?;
        for entry in fs::read_dir(&self.directory)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(PROGRAM) && path != program {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
}

/// Takes the program out of the archive that `reader` gives, if it adds up to `sum`.
fn unpack<R: Read, F: FnMut(u64)>(
    reader: Summed<R, F>,
    sum: &str,
    program: &Path,
) -> io::Result<()> {
    let part = program.with_extension("part");
    let mut archive = Archive::new(GzDecoder::new(reader));
    let mut is_there = false;
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()?.file_name() == Some(PROGRAM.as_ref()) {
            let mut file = File::create(&part)?;
            io::copy(&mut entry, &mut file)?;
            file.set_permissions(Permissions::from_mode(0o700))?;
            file.sync_all()?;
            is_there = true;
        }
    }
    let mut reader = archive.into_inner().into_inner();
    io::copy(&mut reader, &mut io::sink())?;
    if is_there && reader.sum() == sum {
        return fs::rename(&part, program);
    }
    fs::remove_file(&part)?;
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "this is not the Tailscale that is known",
    ))
}

/// Adds up what is read, and tells how much there was.
struct Summed<R, F> {
    reader: R,
    hash: Sha256,
    read: u64,
    tell: F,
}

impl<R, F> Summed<R, F> {
    fn new(reader: R, tell: F) -> Self {
        Self {
            reader,
            hash: Sha256::new(),
            read: 0,
            tell,
        }
    }

    fn sum(self) -> String {
        let bytes = self.hash.finalize();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl<R: Read, F: FnMut(u64)> Read for Summed<R, F> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.reader.read(into)?;
        self.hash.update(&into[..read]);
        self.read += read as u64;
        (self.tell)(self.read);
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

    fn want(&self) -> io::Result<()> {
        let wanted = json!({
            "WantRunning": true,
            "WantRunningSet": true,
            "Hostname": NAME,
            "HostnameSet": true,
        });
        self.ask("PATCH", "prefs", &wanted.to_string())?;
        Ok(())
    }

    fn ask_to_enter(&self) -> io::Result<()> {
        self.want()?;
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
    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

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
        let read = || Summed::new(&*archive, |_| {});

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
