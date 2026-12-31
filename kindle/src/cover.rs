//! What the interface of the maker shows is a set of X windows, which go on drawing under
//! Paper. One more window above them keeps the screen for Paper: it draws nothing itself,
//! and the others draw themselves again once it is gone, even if Paper fails.

use std::error::Error;
use std::io;
use std::sync::Arc;
use std::thread;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt, CreateWindowAux, StackMode};
use x11rb::protocol::xproto::{Window, WindowClass};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT};

use crate::lipc;
use bathynomos_paper::device::{Event, Tell};

const DISPLAY: &str = ":0";
/// It would put other windows above the cover.
const MANAGER: &str = "awesome";

/// Above the other windows as long as it lives, unless it is lifted.
pub struct Cover {
    server: Arc<RustConnection>,
    window: Window,
}

/// Lets the windows change again.
pub fn thaw() {
    lipc::run("killall", &["-CONT", MANAGER]);
}

fn failed(error: impl Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

impl Cover {
    /// Has Paper quit if the windows start again, as the cover is then gone.
    pub fn lay(tell: Tell) -> io::Result<Self> {
        // `start.sh` may have frozen it while it had the server for itself, which would answer
        // nobody else.
        thaw();
        let (server, screen) = RustConnection::connect(Some(DISPLAY)).map_err(failed)?;
        let window = server.generate_id().map_err(failed)?;
        let root = &server.setup().roots[screen];
        let (width, height) = (root.width_in_pixels, root.height_in_pixels);
        // The window manager has no say on it. Without a background, it shows nothing.
        let look = CreateWindowAux::new().override_redirect(1);
        server
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                root.root,
                0,
                0,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &look,
            )
            .map_err(failed)?
            .check()
            .map_err(failed)?;
        let server = Arc::new(server);
        let cover = Self {
            server: Arc::clone(&server),
            window,
        };
        cover.freeze()?;
        cover.lay_again()?;
        thread::Builder::new()
            .name("windows".to_owned())
            .spawn(move || {
                while server.wait_for_event().is_ok() {}
                tell(Event::Quit);
            })?;
        Ok(cover)
    }

    /// Has the windows stay as they are, until [`thaw`].
    pub fn freeze(&self) -> io::Result<()> {
        // Only one has the server for itself at a time: the manager does not have it.
        self.server
            .grab_server()
            .map_err(failed)?
            .check()
            .map_err(failed)?;
        lipc::run("killall", &["-STOP", MANAGER]);
        let done = self.server.ungrab_server().map_err(failed)?;
        done.check().map_err(failed)
    }

    /// The windows beneath are seen until it is laid again.
    pub fn lift(&self) -> io::Result<()> {
        let done = self.server.unmap_window(self.window).map_err(failed)?;
        done.check().map_err(failed)
    }

    pub fn lay_again(&self) -> io::Result<()> {
        let first = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        self.server
            .configure_window(self.window, &first)
            .map_err(failed)?;
        let done = self.server.map_window(self.window).map_err(failed)?;
        done.check().map_err(failed)
    }
}
