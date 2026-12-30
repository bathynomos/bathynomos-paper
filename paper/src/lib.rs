//! What a reader sees and touches on an e-reader. What only one maker's devices know is
//! behind `device::Device`, in a crate of its own.

pub mod action;
pub mod app;
mod books;
pub mod clock;
pub mod device;
mod finishing;
mod icons;
pub mod library;
pub mod options;
pub mod paint;
pub mod picture;
pub mod pictures;
pub mod screen;
pub mod status;
pub mod tailscale;
pub mod typing;
mod vigil;
pub mod words;
pub mod zones;
