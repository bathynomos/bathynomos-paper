//! Gives samples to the system, which mixes them with its own sounds and sends them to
//! what is connected.

use std::io::{self, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

use bathynomos_paper::player::Output;

use crate::lipc;

/// The system's own, which takes samples as they come, where its simple player only reads
/// files. Unverified: later firmwares, which have another version of it.
const PIPE: &str = "gst-launch-0.10";

/// Where the player of the system tells what it does. The Bluetooth service listens there:
/// without a word of it, it lets the headphones go after twenty minutes. The name belongs
/// to that player, so its own tools do not speak for it: the bus does.
const PLAYER: &str = "com.lab126.playermgr";

pub struct System;

impl Output for System {
    fn open(&self, rate: u32) -> io::Result<Box<dyn Write + Send>> {
        let samples = format!(
            "audio/x-raw-int,rate={rate},channels=2,width=16,depth=16,endianness=1234,signed=true"
        );
        let mut player = Command::new(PIPE)
            .args(["fdsrc", "fd=0", "!", &samples, "!", "mixersink"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // The log tells why it fails.
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = player.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        tell("playermgrPlaybackStarted");
        Ok(Box::new(Sound { player, input }))
    }
}

struct Sound {
    player: Child,
    input: ChildStdin,
}

impl Write for Sound {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.input.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.input.flush()
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        // One that has ended cannot be stopped, and that is well.
        self.player.kill().and_then(|()| self.player.wait()).ok();
        tell("playermgrPlaybackStopped");
    }
}

fn tell(what: &str) {
    let signal = format!("{PLAYER}.{what}");
    lipc::run("dbus-send", &["--system", "/default", &signal]);
}
