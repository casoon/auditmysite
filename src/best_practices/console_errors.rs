//! Browser console error and warning collection (#121).
//!
//! **Protocol flow:**
//! 1. Before navigation: call `prepare_console_collection` →
//!    injects a script via `addScriptToEvaluateOnNewDocument` that wraps
//!    console.error/warn and captures window errors.
//! 2. After page load (in `extract_snapshot`): call `take_console_results` →
//!    reads the captured messages from `window.__auditConsoleErrors`.

use chromiumoxide::cdp::browser_protocol::page::AddScriptToEvaluateOnNewDocumentParams;
use chromiumoxide::Page;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::error::{AuditError, Result};

/// A single captured console message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsoleMessage {
    /// Severity level: "error" or "warn"
    pub level: String,
    /// The message text (truncated to 200 chars)
    pub message: String,
}

/// Console error and warning analysis (#121).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsoleErrorsAnalysis {
    /// Captured console.error() calls and uncaught exceptions
    pub errors: Vec<ConsoleMessage>,
    /// Captured console.warn() calls
    pub warnings: Vec<ConsoleMessage>,
    /// Total error count
    pub error_count: usize,
    /// Total warning count
    pub warning_count: usize,
    /// Whether the collector ran: installed before navigation and read back
    /// after load. `false` means the empty lists are no measurement.
    /// Older reports carry no field and were always taken as collected.
    #[serde(default = "crate::best_practices::collected_by_default")]
    pub collected: bool,
}

/// Inject a console interceptor script **before** the page navigates.
///
/// Must be called before `browser.navigate()`. Errors are non-fatal.
pub async fn prepare_console_collection(page: &Page) -> Result<()> {
    let script = include_str!("js/console_errors_install.js");

    page.execute(AddScriptToEvaluateOnNewDocumentParams::new(script))
        .await
        .map_err(|e| AuditError::CdpError(format!("Console collection setup failed: {e}")))?;

    Ok(())
}

/// Console errors and warnings captured since navigation; the best-practices
/// score reads them.
pub(crate) static CONSOLE: crate::contracts::collection::CollectorSpec =
    crate::contracts::collection::CollectorSpec {
        id: "best_practices.console",
        module: "best_practices",
        method: crate::contracts::collection::CollectionMethod::JavaScript,
        method_version: 1,
        scoring: true,
    };

#[derive(serde::Deserialize)]
pub(crate) struct RawMsg {
    level: String,
    msg: String,
}

/// Read console errors collected after the page has loaded. A collector that
/// was never installed, or a result that is not the message list, is no
/// measurement — not a clean console (#777).
pub async fn take_console_results(
    page: &Page,
) -> crate::contracts::collection::Collected<ConsoleErrorsAnalysis> {
    info!("Taking console error results...");

    let js = include_str!("js/console_errors_read.js");

    crate::contracts::collection::evaluate_js(page, js)
        .await
        .map(console_analysis)
}

/// The analysis of a collected message list.
pub(crate) fn console_analysis(raw: Vec<RawMsg>) -> ConsoleErrorsAnalysis {
    let mut errors: Vec<ConsoleMessage> = Vec::new();
    let mut warnings: Vec<ConsoleMessage> = Vec::new();

    for item in raw {
        let msg = ConsoleMessage {
            level: item.level.clone(),
            message: item.msg,
        };
        if item.level == "error" {
            errors.push(msg);
        } else {
            warnings.push(msg);
        }
    }

    let error_count = errors.len();
    let warning_count = warnings.len();

    info!(
        "Console: {} errors, {} warnings",
        error_count, warning_count
    );

    ConsoleErrorsAnalysis {
        errors,
        warnings,
        error_count,
        warning_count,
        collected: true,
    }
}

/// Counter-cases of [`CONSOLE`] (#777): no installed collector (`null`) and
/// a malformed list are failures; an empty list is a clean console.
#[cfg(test)]
pub(crate) fn counter_cases() {
    use crate::contracts::collection::{assert_js_contract, decode_js, CollectionState};
    assert_js_contract::<Vec<RawMsg>>(serde_json::json!([{"level": "error", "msg": "x"}]));
    let empty = decode_js::<Vec<RawMsg>>(Some(&serde_json::json!("[]"))).map(console_analysis);
    assert_eq!(empty.state(), CollectionState::Measured);
    assert_eq!(empty.value().map(|c| c.error_count), Some(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_console_errors_analysis_empty() {
        let analysis = ConsoleErrorsAnalysis {
            errors: vec![],
            warnings: vec![],
            error_count: 0,
            warning_count: 0,
            collected: true,
        };
        assert_eq!(analysis.error_count, 0);
        assert_eq!(analysis.warning_count, 0);
    }
}
