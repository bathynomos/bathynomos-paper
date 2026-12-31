//! What the system is told of the sound that Paper plays.

use crate::lipc;

/// Where the player of the system tells what it does. The Bluetooth service listens there:
/// without a word of it, it lets the headphones go after twenty minutes. The name belongs
/// to that player, so its own tools do not speak for it: the bus does.
const PLAYER: &str = "com.lab126.playermgr";

/// A sound that plays, as far as the system knows, until this is dropped.
pub struct Playing(());

impl Playing {
    pub fn start() -> Self {
        tell("playermgrPlaybackStarted");
        Self(())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        tell("playermgrPlaybackStopped");
    }
}

fn tell(what: &str) {
    let signal = format!("{PLAYER}.{what}");
    lipc::run("dbus-send", &["--system", "/default", &signal]);
}
