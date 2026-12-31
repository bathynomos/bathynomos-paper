//! The remotes, whose buttons the system can hear but never listens to: that part of it
//! sleeps. A small library wakes it, loaded in the program that holds the radio, which has
//! to be started again for it. Nothing of the system is changed, and the program as its
//! maker has it comes back at the first fault, or as the Kindle restarts.

use std::fs;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::mem;
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tracing::{info, warn};

use super::STATE;
use super::worker::Order;
use crate::lipc;
use bathynomos_paper::device::Address;

const LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/remotes.so"));
/// As the library names it.
const SOCKET: &str = "bathynomos-paper-remotes";
/// The firmwares whose programs were tried with it.
const TRIED: [&str; 1] = ["Kindle 5.14.2 "];
const FIRMWARE: &str = "/etc/prettyversion.txt";
/// Where the system takes the buttons from.
const BUTTONS: &str = "/dev/uhid";
/// The service starts once the program that holds the radio has. Both are started again in one go, with what the first is given.
const RESTART: &str = r#"
initctl stop acsbtfd
initctl stop btmanagerd
exec initctl start btmanagerd "$@"
"#;
/// How long both have to answer.
const STARTING: Duration = Duration::from_secs(15);
const LOOKED_AGAIN: Duration = Duration::from_millis(250);
/// In seconds, about as long as a search of the service.
const SEARCHING: u8 = 9;

/// What the library tells, by the number of the link with it.
#[derive(Debug)]
pub enum Said {
    Order(Order),
    Lost(u32),
}

pub type Hear = Arc<dyn Fn(Said) + Send + Sync>;

enum State {
    /// This firmware was not tried, or it failed.
    Never,
    Asleep,
    Awake(UnixStream),
}

pub struct Remotes {
    library: PathBuf,
    hear: Hear,
    state: State,
    /// Of the last link.
    number: u32,
}

fn read(line: &str) -> Option<Order> {
    let (what, about) = line.split_once(' ')?;
    let (address, name) = about.split_once(' ')?;
    let address = Address(address.to_owned());
    match what {
        "found" => Some(Order::Found(address, name.trim_end().to_owned())),
        "apart" => Some(Order::Apart(address)),
        _ => None,
    }
}

fn link() -> io::Result<UnixStream> {
    UnixStream::connect_addr(&SocketAddr::from_abstract_name(SOCKET)?)
}

/// Starts both again, with this in the first. It goes on to its end without Paper, which
/// would leave them stopped.
fn restart(library: Option<&Path>) {
    let library = library.map(|it| format!("LD_PRELOAD={}", it.display()));
    let done = Command::new("sh")
        .args(["-c", RESTART, "sh"])
        .args(library)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .status();
    if !done.as_ref().is_ok_and(ExitStatus::success) {
        warn!(?done, "Bluetooth: the system did not start again");
    }
}

/// Waits until both answer.
fn wait<T>(answer: impl Fn() -> Option<T>) -> Option<T> {
    let end = Instant::now() + STARTING;
    while Instant::now() < end {
        if let Some(answer) = answer() {
            return Some(answer);
        }
        thread::sleep(LOOKED_AGAIN);
    }
    None
}

impl Remotes {
    /// The library goes in this directory, from which programs can run.
    pub fn new(programs: Option<&Path>, hear: Hear) -> Self {
        let firmware = fs::read_to_string(FIRMWARE).unwrap_or_default();
        let is_tried = TRIED.iter().any(|it| firmware.starts_with(it));
        let programs = programs.filter(|_| is_tried);
        let mut remotes = Self {
            library: programs.unwrap_or(Path::new("")).join("remotes.so"),
            hear,
            state: State::Never,
            number: 0,
        };
        if programs.is_some() {
            remotes.state = State::Asleep;
            // An earlier run of Paper may have woken them.
            if let Ok(link) = link() {
                remotes.follow(link);
            }
        }
        remotes
    }

    pub const fn are_possible(&self) -> bool {
        !matches!(self.state, State::Never)
    }

    pub const fn are_asleep(&self) -> bool {
        matches!(self.state, State::Asleep)
    }

    pub const fn are_awake(&self) -> bool {
        matches!(self.state, State::Awake(_))
    }

    /// Whether this is the link that is followed.
    pub const fn is_current(&self, number: u32) -> bool {
        self.are_awake() && self.number == number
    }

    /// Bluetooth is off meanwhile, and stays so. After a failure, it is as its maker has it.
    pub fn wake(&mut self) {
        info!("Bluetooth: the remotes are woken");
        if let Err(error) = self.put_library() {
            warn!(%error, "Bluetooth: the remotes cannot be woken");
            self.state = State::Never;
            return;
        }
        // The program that holds the radio does not run as root.
        lipc::run("chown", &["bluetooth", BUTTONS]);
        restart(Some(&self.library));
        match wait(|| link().ok().filter(|_| STATE.number().is_some())) {
            Some(link) => self.follow(link),
            None => {
                self.give_up();
                Self::restore();
            }
        }
    }

    /// Has Bluetooth as its maker has it, for as long as Paper runs. Tells whether the
    /// remotes were awake.
    pub fn give_up(&mut self) -> bool {
        warn!("Bluetooth: it goes on without the remotes");
        let were_awake = matches!(mem::replace(&mut self.state, State::Never), State::Awake(_));
        if were_awake {
            Self::restore();
        }
        were_awake
    }

    fn restore() {
        restart(None);
        if wait(|| STATE.number()).is_none() {
            warn!("Bluetooth: the service does not answer");
        }
    }

    fn put_library(&self) -> io::Result<()> {
        if fs::read(&self.library).is_ok_and(|it| it == LIBRARY) {
            return Ok(());
        }
        if let Some(programs) = self.library.parent() {
            fs::create_dir_all(programs)?;
        }
        // The one that runs keeps its own.
        let new = self.library.with_extension("new");
        fs::write(&new, LIBRARY)?;
        fs::rename(new, &self.library)
    }

    fn follow(&mut self, link: UnixStream) {
        self.number += 1;
        let (number, hear) = (self.number, Arc::clone(&self.hear));
        let follow = |link: UnixStream| {
            thread::Builder::new()
                .name("remotes".to_owned())
                .spawn(move || {
                    let mut lines = BufReader::new(link);
                    let mut line = Vec::new();
                    // Names may hold anything.
                    while lines.read_until(b'\n', &mut line).is_ok_and(|it| it > 0) {
                        if let Some(order) = read(&String::from_utf8_lossy(&line)) {
                            hear(Said::Order(order));
                        }
                        line.clear();
                    }
                    hear(Said::Lost(number));
                })
        };
        self.state = match link.try_clone().and_then(follow) {
            Ok(_) => State::Awake(link),
            Err(error) => {
                warn!(%error, "Bluetooth: the remotes are not followed");
                State::Never
            }
        };
    }

    fn say(&mut self, what: &str) {
        if let State::Awake(link) = &mut self.state
            && let Err(error) = link.write_all(format!("{what}\n").as_bytes())
        {
            warn!(%error, "Bluetooth: the remotes are not told");
        }
    }

    pub fn search(&mut self, is_on: bool) {
        if is_on {
            self.say(&format!("search {SEARCHING}"));
        } else {
            self.say("stop");
        }
    }

    pub fn connect(&mut self, address: &Address) {
        self.say(&format!("connect {}", address.0));
    }

    pub fn disconnect(&mut self, address: &Address) {
        self.say(&format!("disconnect {}", address.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_library_tells_is_read() {
        let found = read("found 11:22:33:44:55:66 A remote \n");
        assert!(matches!(found, Some(Order::Found(at, name))
            if at.0 == "11:22:33:44:55:66" && name == "A remote"));
        assert!(matches!(
            read("apart 11:22:33:44:55:66 \n"),
            Some(Order::Apart(_))
        ));
        assert!(read("searched\n").is_none());
    }
}
