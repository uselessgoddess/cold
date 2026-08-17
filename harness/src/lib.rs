//! The parts of `cold` that are not the command line.
//!
//! Everything here answers a question about the repository -- which cores it
//! declares, which programs a suite has, what a variant costs in gates -- and
//! returns data or an [`Error`]. Nothing here prints a table or exits; that is
//! the command's job, in `src/cli/`.

mod cmd;
pub mod config;
pub mod doctor;
mod error;
mod fs;
pub mod place;
pub mod report;
pub mod sim;
pub mod sw;
pub mod synth;
pub mod toolchain;

#[cfg(test)]
mod tree;

pub use config::{Config, Core, Variant};
pub use error::{Error, Result};
pub use toolchain::Toolchain;
