//! What a reader sees and touches on an e-reader. What only one maker's devices know is
//! behind `device::Device`, in a crate of its own.

pub mod action;
pub mod app;
pub mod audio;
mod back;
mod books;
pub mod cable;
pub mod choosing;
pub mod clock;
pub mod device;
mod fetch;
mod finishing;
mod icons;
pub mod last;
pub mod library;
pub mod options;
pub mod pace;
pub mod paint;
pub mod picture;
pub mod pictures;
pub mod player;
pub mod screen;
pub mod status;
pub mod tailscale;
pub mod typing;
pub mod update;
mod vigil;
pub mod words;
pub mod zones;
