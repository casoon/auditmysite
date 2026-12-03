//! Format choice and writing of the offline-style subcommands (`compare`,
//! `profile`): `table` (default), `json` or `pdf`, to `-o FILE` or stdout.

use std::path::Path;

use crate::cli::OutputFormat;
use crate::error::{AuditError, Result};

/// A usage error of `command`.
pub(crate) fn usage(command: &str, message: impl std::fmt::Display) -> AuditError {
    AuditError::ConfigError(format!("{command}: {message}"))
}

/// The output format: `--format`, else the extension of `-o`, else a table.
pub(crate) fn resolve_format(
    command: &str,
    format: Option<OutputFormat>,
    output: Option<&Path>,
) -> Result<OutputFormat> {
    let by_extension = || match output
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => OutputFormat::Json,
        Some("pdf") => OutputFormat::Pdf,
        _ => OutputFormat::Table,
    };
    match format.unwrap_or_else(by_extension) {
        f @ (OutputFormat::Table | OutputFormat::Json | OutputFormat::Pdf) => Ok(f),
        _ => Err(usage(command, "--format is table, json or pdf")),
    }
}

/// To the file, or to stdout without one.
pub(crate) fn emit(command: &str, output: Option<&Path>, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    match output {
        Some(path) => std::fs::write(path, bytes).map_err(|e| AuditError::FileError {
            path: path.to_path_buf(),
            reason: e.to_string(),
        }),
        None => std::io::stdout()
            .write_all(bytes)
            .map_err(|e| usage(command, format!("cannot write to stdout: {e}"))),
    }
}
