//! Running an external tool, and saying what it was when it goes wrong.

use std::process::{Command, Output};

use crate::{Error, Result};

/// The command as you would type it, for `-v` and for the error message. The
/// quoting is deliberately naive -- an argument with a space gets quotes, and
/// nothing here ever has a quote in it.
pub fn pretty(cmd: &Command) -> String {
    let quote = |s: &str| {
        if s.contains(' ') { format!("\"{s}\"") } else { s.to_string() }
    };
    let mut out = quote(&cmd.get_program().to_string_lossy());
    for arg in cmd.get_args() {
        out.push(' ');
        out.push_str(&quote(&arg.to_string_lossy()));
    }
    out
}

/// Run to completion, capturing everything it said. A tool that will not start
/// is an error; one that starts and refuses is the caller's business.
pub fn output(cmd: &mut Command, verbose: bool) -> Result<Output> {
    if verbose {
        eprintln!("+ {}", pretty(cmd));
    }
    cmd.output().map_err(|source| Error::Spawn {
        tool: cmd.get_program().to_string_lossy().into_owned(),
        source,
    })
}

/// The same, where anything but success is a failure and its output is why.
pub fn run(cmd: &mut Command, verbose: bool) -> Result<()> {
    let out = output(cmd, verbose)?;
    if out.status.success() {
        return Ok(());
    }
    Err(Error::Failed {
        command: pretty(cmd),
        output: format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    })
}
