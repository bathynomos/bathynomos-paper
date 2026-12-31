//! Which way up the Kindle is held. Its window manager turns the picture upside down with
//! it, where it has what feels that, but not what the finger and the buttons tell.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::lipc::Property;

/// Told by the window manager, which has to run to answer.
const ORIENTATION: Property = Property::new("com.lab126.winmgr", "orientation");
/// As it calls upside down.
pub const DOWN: &str = "D";

#[derive(Debug, Clone)]
pub struct Hold(Arc<AtomicBool>);

impl Hold {
    pub fn new(is_upside_down: bool) -> Self {
        Self(Arc::new(AtomicBool::new(is_upside_down)))
    }

    pub fn is_upside_down(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Asks again. Without an answer, it stays as it was.
    pub fn look(&self) {
        if let Some(told) = ORIENTATION.text() {
            self.0.store(told == DOWN, Ordering::Relaxed);
        }
    }
}
