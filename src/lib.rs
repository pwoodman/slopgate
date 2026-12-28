#![cfg_attr(not(test), deny(clippy::unwrap_used))]
pub mod adapters;
mod artifacts;
mod assist;
pub mod baseline;
pub mod benchmark;
pub mod cache;
mod challenge;
pub mod cli;
mod config;
mod contracts;
mod dependencies;
pub mod diagnosis;
pub mod docs;
pub mod engine;
pub mod error;
pub mod evidence;
pub mod exec;
pub mod grammar;
pub mod graph;
pub mod hooks;
pub mod index;
pub mod logs;
pub mod loopbreak;
pub mod mcp;
mod mutation;
mod native;
pub mod parse;
pub mod patch;
pub mod policy;
pub mod profiles;
mod project;
mod replay;
mod review;
pub mod risk;
pub mod rules;
pub mod syntax;
pub mod util;

pub use error::{ExitClass, Result, SgError};
pub use evidence::Status;

mod context;
mod watch;
mod worker;

mod workflow;

mod repair;
mod repair_guidance;
