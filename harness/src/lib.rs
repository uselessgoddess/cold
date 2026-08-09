pub mod config;
pub mod doctor;
pub mod report;
pub mod sim;
pub mod sw;
pub mod synth;
#[cfg(test)]
mod testutil;
pub mod toolchain;

pub use config::Config;
pub use toolchain::Toolchain;

pub type Result<T, E = anyhow::Error> = anyhow::Result<T, E>;

pub mod prelude {
    pub use super::*;
}
