//! Browser console error and warning collection (#121).
//!
//! **Protocol flow:**
//! 1. Before navigation: call `prepare_console_collection` →
//!    injects a script via `addScriptToEvaluateOnNewDocument` that wraps
//!    console.error/warn and captures window errors.
//! 2. After page load (in `extract_snapshot`): call `take_console_results` →
//!    reads the captured messages from `window.__auditConsoleErrors`.
//!
//! The injected script only sees what page script reports. What the browser
//! logs itself — CSP violations, failed resource loads (403/404), attribute
//! parse errors, storage-access denials — arrives through the CDP `Log`
//! domain (`Log.entryAdded`); `prepare_console_collection` subscribes to it
//! before navigation and `take_console_results` merges those entries in.

use std::collections::HashMap;
use std::sync::OnceLock;

use chromiumoxide::cdp::browser_protocol::log::{
    EnableParams as LogEnableParams, EventEntryAdded, LogEntry, LogEntryLevel, LogEntrySource,
};
use chromiumoxide::cdp::browser_protocol::page::AddScriptToEvaluateOnNewDocumentParams;
use chromiumoxide::cdp::browser_protocol::target::TargetId;
use chromiumoxide::listeners::EventStream;
use chromiumoxide::Page;
use futures::{FutureExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tracing::{info, warn};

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

/// `Log.entryAdded` streams of the pages under collection, keyed by target:
/// the collector is split in a prepare and a take step that share no value,
/// as with the coverage listeners.
static LOG_LISTENERS: OnceLock<Mutex<HashMap<TargetId, EventStream<EventEntryAdded>>>> =
    OnceLock::new();

fn log_listeners() -> &'static Mutex<HashMap<TargetId, EventStream<EventEntryAdded>>> {
    LOG_LISTENERS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Inject a console interceptor script **before** the page navigates and
/// subscribe to the browser's own log.
///
/// Must be called before `browser.navigate()`. Errors are non-fatal; a failed
/// `Log` subscription only costs the browser-generated entries.
pub async fn prepare_console_collection(page: &Page) -> Result<()> {
    let script = include_str!("js/console_errors_install.js");

    page.execute(AddScriptToEvaluateOnNewDocumentParams::new(script))
        .await
        .map_err(|e| AuditError::CdpError(format!("Console collection setup failed: {e}")))?;

    // Listener first, then enable: `Log.enable` replays already stored entries.
    match page.event_listener::<EventEntryAdded>().await {
        Ok(stream) => {
            if let Err(e) = page.execute(LogEnableParams::default()).await {
                warn!("Log.enable failed, browser-generated console errors are not collected: {e}");
            } else {
                log_listeners()
                    .lock()
                    .await
                    .insert(page.target_id().clone(), stream);
            }
        }
        Err(e) => warn!("Log listener setup failed: {e}"),
    }

    Ok(())
}

/// A browser log entry as a console message, or `None` for what the page
/// script already reports (`javascript` entries are uncaught errors, seen by
/// the injected handlers) and for levels below warning.
fn log_entry_message(entry: &LogEntry) -> Option<RawMsg> {
    let level = match entry.level {
        LogEntryLevel::Error => "error",
        LogEntryLevel::Warning => "warn",
        _ => return None,
    };
    if entry.source == LogEntrySource::Javascript {
        return None;
    }
    let source = serde_json::to_value(&entry.source)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "other".to_owned());
    let mut msg = format!("[{source}] {}", entry.text);
    if let Some(url) = entry.url.as_deref().filter(|u| !msg.contains(u)) {
        msg.push_str(" (");
        msg.push_str(url);
        msg.push(')');
    }
    Some(RawMsg {
        level: level.to_owned(),
        msg: msg.chars().take(200).collect(),
    })
}

/// Entries the browser logged since `prepare_console_collection`, drained
/// from the page's stream; the same text twice is one entry per message.
async fn take_browser_log(page: &Page) -> Vec<RawMsg> {
    let Some(mut stream) = log_listeners().lock().await.remove(page.target_id()) else {
        return Vec::new();
    };
    let mut out: Vec<RawMsg> = Vec::new();
    while let Some(Some(event)) = stream.next().now_or_never() {
        if let Some(m) = log_entry_message(&event.entry) {
            if !out.iter().any(|o| o.level == m.level && o.msg == m.msg) {
                out.push(m);
            }
        }
    }
    out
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

    let from_page = crate::contracts::collection::evaluate_js(page, js).await;
    let from_browser = take_browser_log(page).await;
    with_browser_log(from_page, from_browser)
}

/// The page's own messages plus the browser's. A failed page collector stays
/// failed; an empty one with browser entries is a measurement.
pub(crate) fn with_browser_log(
    from_page: crate::contracts::collection::Collected<Vec<RawMsg>>,
    from_browser: Vec<RawMsg>,
) -> crate::contracts::collection::Collected<ConsoleErrorsAnalysis> {
    use crate::contracts::collection::Collected;
    match from_page.map(|mut raw| {
        raw.extend(from_browser);
        console_analysis(raw)
    }) {
        Collected::Empty(a) if a.error_count + a.warning_count > 0 => Collected::Measured(a),
        other => other,
    }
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

    fn entry(source: LogEntrySource, level: LogEntryLevel, text: &str) -> LogEntry {
        serde_json::from_value(serde_json::json!({
            "source": serde_json::to_value(source).unwrap(),
            "level": serde_json::to_value(level).unwrap(),
            "text": text,
            "timestamp": 0.0,
            "url": "https://example.test/a.js",
        }))
        .unwrap()
    }

    #[test]
    fn browser_log_keeps_errors_and_warnings_the_page_cannot_see() {
        let csp = log_entry_message(&entry(
            LogEntrySource::Security,
            LogEntryLevel::Error,
            "Refused to load the script",
        ))
        .unwrap();
        assert_eq!(csp.level, "error");
        assert!(csp.msg.starts_with("[security] Refused to load the script"));
        assert!(csp.msg.contains("https://example.test/a.js"));
        let warn = log_entry_message(&entry(
            LogEntrySource::Deprecation,
            LogEntryLevel::Warning,
            "old api",
        ))
        .unwrap();
        assert_eq!(warn.level, "warn");
    }

    #[test]
    fn browser_log_skips_page_script_and_low_levels() {
        assert!(log_entry_message(&entry(
            LogEntrySource::Javascript,
            LogEntryLevel::Error,
            "Uncaught"
        ))
        .is_none());
        assert!(
            log_entry_message(&entry(LogEntrySource::Network, LogEntryLevel::Info, "fine"))
                .is_none()
        );
    }

    #[test]
    fn browser_entries_make_an_empty_page_collection_a_measurement() {
        use crate::contracts::collection::{Collected, CollectionState};
        let merged = with_browser_log(
            Collected::Empty(vec![]),
            vec![RawMsg {
                level: "error".into(),
                msg: "[network] 403".into(),
            }],
        );
        assert_eq!(merged.state(), CollectionState::Measured);
        assert_eq!(merged.value().map(|a| a.error_count), Some(1));
        let clean = with_browser_log(Collected::Empty(vec![]), vec![]);
        assert_eq!(clean.state(), CollectionState::Empty);
    }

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
