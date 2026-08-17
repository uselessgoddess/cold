mod args;
mod compare;
mod events;
mod harness;

use anyhow::Result;
pub use args::Cli;
use args::Command;
use harness::Harness;

pub fn run(cli: Cli) -> Result<bool> {
    let cold = Harness::load(cli.options)?;
    match cli.command {
        Command::Doctor => Ok(cold.doctor()),
        Command::List => {
            cold.list();
            Ok(true)
        }
        Command::Clean => cold.clean(),
        Command::Build { programs } => cold.build(&programs),
        Command::Test { programs } => cold.test(&programs),
        Command::Bench { programs } => cold.bench(&programs),
        Command::Synth => cold.synth(),
        Command::Compare { variants } => cold.compare(&variants),
        Command::Run { program, vcd, commit_log } => cold.run_one(&program, vcd, commit_log),
        Command::Dis { program } => cold.dis(&program),
    }
}
