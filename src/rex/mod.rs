//! Rex backend, backed by the `rex` command-line tool.

mod agent_snapshot;
mod client;
mod history;
mod runner;
mod snapshot;

#[cfg(test)]
mod tests;

pub use agent_snapshot::{
    AgentBlock, AgentLayer, AgentSession, AgentSnapshot, AgentWindow, ProcessInfo, ProgramStatus,
    ProgramStatusOwner, ProgramStatusRecord, TerminalProcess,
};
pub use client::{Jump, RexCli, WorkerConfig};
pub use runner::{ProcessRunner, Runner, RunnerError};

#[cfg(test)]
pub(crate) use agent_snapshot::AGENT_SCRIPT;
#[cfg(test)]
pub use runner::{FixtureCall, FixtureRunner};
