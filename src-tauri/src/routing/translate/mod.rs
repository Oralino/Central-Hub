//! Pure translation between Chat Completions, which nearly every provider speaks, and the two
//! formats the agent CLIs need (T-193). No I/O; called by `routing::relay`.

mod common;
pub mod messages;
pub mod responses;
