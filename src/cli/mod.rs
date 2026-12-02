//! CLI module for AuditMySit
//!
//! Command-line interface using clap for argument parsing and config file loading.

mod args;
pub mod compare_command;
pub mod config;
pub mod doctor;
mod from_args;
pub mod profile_command;
pub mod report_lint;
mod subcommand_output;
pub mod url_filter;

pub use args::{
    AnnexKind, Args, BrowserAction, ColorPolicy, Command, DevOptions, DisplaySelection,
    InteractiveMode, ModuleChoice, OutputFormat, ProgressPolicy, ReportLevel, RequestMode,
    SampleStrategy, WcagLevel,
};
pub use config::Config;
// The two helpers the binaries share with the library (`truncate_url`, `build_browser_client`);
// `util` itself is `pub(crate)` (#940).
pub use crate::util::{build_browser_client, truncate_url};
