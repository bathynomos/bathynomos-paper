//! Stands in for the interface of the maker where it does not run: the system only sleeps
//! by its power button, and wakes, once that interface says that it has started.

use std::os::fd::AsRawFd as _;
use std::thread;

use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use nix::sys::socket::UnixAddr;
use rustbus::connection::{Error, Timeout};
use rustbus::message_builder::MarshalledMessage;
use rustbus::{DuplexConn, MessageType, RpcConn, standard_messages};
use tracing::warn;

/// Of the bus of the system, through which lipc speaks.
const BUS: &str = "/var/run/dbus/system_bus_socket";
/// The interface, and its windows: powerd offers to turn the device off through these
/// before it tells that its button is held.
const NAMES: [&str; 2] = ["com.lab126.kaf", "com.lab126.pillow"];
/// As lipc asks for the number `frameworkStarted`.
const HAS_STARTED: &str = "getframeworkStartedInt";
/// What lipc answers first: the number that is asked for comes next, or there is none. An
/// error of the bus would have it wait for ten seconds.
const DONE: u32 = 0;
const NO_SUCH_PROPERTY: u32 = 8;
/// A name goes to the interface of the maker if it runs, and nobody waits for it.
const DO_NOT_QUEUE: u32 = 4;
/// What the bus answers to who has the name.
const OWNER: u32 = 1;

/// Answers in its place on a thread of its own, unless it runs.
pub fn stand_in() -> Result<(), Error> {
    let bus = UnixAddr::new(BUS)?;
    // The bus of a Kindle is older than the passing of files, and refuses who asks for it.
    let bus = DuplexConn::connect_to_bus(bus, false)?;
    // The commands that Paper runs would have the names after it, and nobody would answer.
    fcntl(bus.as_raw_fd(), FcntlArg::F_SETFD(FdFlag::FD_CLOEXEC))?;
    thread::Builder::new()
        .name("framework".to_owned())
        .spawn(|| {
            if let Err(error) = answer(RpcConn::new(bus)) {
                warn!(%error, "the interface of the maker has no stand-in any more");
            }
        })?;
    Ok(())
}

fn answer(mut bus: RpcConn) -> Result<(), Error> {
    ask(&mut bus, standard_messages::hello())?;
    let mut is_needed = false;
    for name in NAMES {
        let named = ask(
            &mut bus,
            standard_messages::request_name(name, DO_NOT_QUEUE),
        )?;
        is_needed |= named.typ == MessageType::Reply && named.body.parser().get::<u32>()? == OWNER;
    }
    if !is_needed {
        return Ok(());
    }
    loop {
        let call = bus.wait_call(Timeout::Infinite)?;
        let mut answer = call.dynheader.make_response();
        if call.dynheader.member.as_deref() == Some(HAS_STARTED) {
            answer.body.push_param2(DONE, 1_i32)?;
        } else {
            answer.body.push_param(NO_SUCH_PROPERTY)?;
        }
        send(&mut bus, &mut answer)?;
    }
}

fn ask(bus: &mut RpcConn, mut question: MarshalledMessage) -> Result<MarshalledMessage, Error> {
    let number = send(bus, &mut question)?;
    bus.wait_response(number, Timeout::Infinite)
}

fn send(bus: &mut RpcConn, message: &mut MarshalledMessage) -> Result<u32, Error> {
    bus.send_message(message)?
        .write_all()
        .map_err(|(_, error)| error)
}
