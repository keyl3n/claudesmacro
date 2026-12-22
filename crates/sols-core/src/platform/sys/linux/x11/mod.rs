//! X11 backend. Coordinates are root-window pixels.

pub mod capture;
pub mod input;
pub mod listener;
#[cfg(test)]
mod tests;
pub mod window;
mod x;
