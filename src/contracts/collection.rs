//! Collection contract (#777): every collector and subcheck reports what it
//! actually measured.
//!
//! Raw data enters the audit from outside the process — JavaScript
//! evaluation, CDP commands, HTTP requests. A failure at that
//! boundary must never turn into a regular domain value: no "missing header"
//! from a request that never completed, no 100 points from a collector that
//! returned nothing. [`Collected`] carries the state through the analysis
//! code; [`CollectionLog`] records it per collector so the report can say
//! which measurements exist ([`CollectionRecord`] in
//! `module_runs[].subchecks[]`).
//!
//! Every collector is declared once in `COLLECTORS` (in `crate::contracts::collection`). The inventory test
//! requires counter-cases for each entry, so a new collector without them
//! fails the build's tests.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Version of the collection contract itself. Bump it when the meaning of a
/// [`CollectionState`] changes.
pub const COLLECTION_CONTRACT_VERSION: u32 = 1;

/// How a collector obtains its raw data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CollectionMethod {
    /// `Runtime.evaluate` of a collection script.
    JavaScript,
    /// A CDP domain command or event (Network, CSS, Profiler, …).
    Cdp,
    /// An HTTP request outside the browser.
    Http,
}

/// Outcome of one collection, as published in the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CollectionState {
    /// The collector ran and returned a valid, non-empty result.
    Measured,
    /// The collector ran and the page validly has nothing to report
    /// (no third-party origins, no images, …).
    Empty,
    /// Part of the collection succeeded; `gaps` names what is missing.
    Partial,
    /// The collector ran and failed technically (transport error, invalid
    /// result, wrong schema). No domain value may be derived from it.
    Failed,
    /// The environment cannot perform this collection (CDP domain missing,
    /// emulation not available).
    Unsupported,
    /// The collection does not apply to this page (e.g. no web manifest is
    /// linked, so there is nothing to fetch).
    NotApplicable,
}

impl CollectionState {
    /// Whether the collection produced a measurement the analysis may use.
    pub fn has_value(self) -> bool {
        matches!(self, Self::Measured | Self::Empty | Self::Partial)
    }

    /// Whether the module lost (part of) a measurement it would otherwise
    /// have: failed, unsupported or partial. `NotApplicable` is no gap.
    pub fn is_gap(self) -> bool {
        matches!(self, Self::Partial | Self::Failed | Self::Unsupported)
    }

    /// The execution status this state projects to in `module_runs`.
    pub fn execution_status(self) -> crate::model::ExecutionStatus {
        use crate::model::ExecutionStatus;
        match self {
            Self::Measured | Self::Empty => ExecutionStatus::Completed,
            Self::Partial => ExecutionStatus::Partial,
            Self::Failed => ExecutionStatus::Failed,
            Self::Unsupported => ExecutionStatus::Skipped,
            Self::NotApplicable => ExecutionStatus::NotApplicable,
        }
    }
}

/// Static description of one collector. Declared once per collection call
/// site and listed in `COLLECTORS` (in `crate::contracts::collection`).
#[derive(Debug)]
pub struct CollectorSpec {
    /// Stable id, `<module>.<collector>`; appears in the report.
    pub id: &'static str,
    /// Module whose run the record belongs to (`module_runs[].module`).
    pub module: &'static str,
    pub method: CollectionMethod,
    /// Version of this collector's method (script, request shape). Bump it
    /// when the collected data changes meaning.
    pub method_version: u32,
    /// Whether the module score uses this collection. A failed scoring
    /// collector makes the module score partial and non-contributing.
    pub scoring: bool,
}

/// Collected value or the reason there is none.
#[derive(Debug, Clone, PartialEq)]
pub enum Collected<T> {
    Measured(T),
    /// A valid, empty measurement; the value is the empty result.
    Empty(T),
    Partial {
        value: T,
        gaps: Vec<&'static str>,
    },
    Failed(&'static str),
    Unsupported(&'static str),
    NotApplicable(&'static str),
}

impl<T> Collected<T> {
    pub fn state(&self) -> CollectionState {
        match self {
            Self::Measured(_) => CollectionState::Measured,
            Self::Empty(_) => CollectionState::Empty,
            Self::Partial { .. } => CollectionState::Partial,
            Self::Failed(_) => CollectionState::Failed,
            Self::Unsupported(_) => CollectionState::Unsupported,
            Self::NotApplicable(_) => CollectionState::NotApplicable,
        }
    }

    /// The measured value, `None` when nothing was measured.
    pub fn value(&self) -> Option<&T> {
        match self {
            Self::Measured(v) | Self::Empty(v) | Self::Partial { value: v, .. } => Some(v),
            Self::Failed(_) | Self::Unsupported(_) | Self::NotApplicable(_) => None,
        }
    }

    pub fn into_value(self) -> Option<T> {
        match self {
            Self::Measured(v) | Self::Empty(v) | Self::Partial { value: v, .. } => Some(v),
            Self::Failed(_) | Self::Unsupported(_) | Self::NotApplicable(_) => None,
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Collected<U> {
        match self {
            Self::Measured(v) => Collected::Measured(f(v)),
            Self::Empty(v) => Collected::Empty(f(v)),
            Self::Partial { value, gaps } => Collected::Partial {
                value: f(value),
                gaps,
            },
            Self::Failed(r) => Collected::Failed(r),
            Self::Unsupported(r) => Collected::Unsupported(r),
            Self::NotApplicable(r) => Collected::NotApplicable(r),
        }
    }

    /// The value, or the state without one retyped — for collectors that
    /// combine several collections and stop at the first without a value.
    pub fn into_measurement<U>(self) -> Result<T, Collected<U>> {
        match self {
            Self::Measured(v) | Self::Empty(v) | Self::Partial { value: v, .. } => Ok(v),
            Self::Failed(r) => Err(Collected::Failed(r)),
            Self::Unsupported(r) => Err(Collected::Unsupported(r)),
            Self::NotApplicable(r) => Err(Collected::NotApplicable(r)),
        }
    }

    /// For collectors whose caller cannot go on without the value: a
    /// missing measurement becomes an error naming the collector.
    pub fn into_result(self, spec: &CollectorSpec) -> crate::error::Result<T> {
        let reason = self.reason_code().unwrap_or("no_value");
        self.into_value()
            .ok_or_else(|| crate::error::AuditError::CdpError(format!("{}: {reason}", spec.id)))
    }

    /// Reclassify a measurement as [`Collected::Empty`] when `is_empty`
    /// holds for it.
    pub fn empty_if(self, is_empty: impl FnOnce(&T) -> bool) -> Self {
        match self {
            Self::Measured(v) if is_empty(&v) => Self::Empty(v),
            other => other,
        }
    }

    pub(crate) fn reason_code(&self) -> Option<&'static str> {
        match self {
            Self::Failed(r) | Self::Unsupported(r) | Self::NotApplicable(r) => Some(r),
            Self::Measured(_) | Self::Empty(_) | Self::Partial { .. } => None,
        }
    }

    pub(crate) fn gaps(&self) -> &[&'static str] {
        match self {
            Self::Partial { gaps, .. } => gaps,
            _ => &[],
        }
    }
}

/// Reason codes shared by the adapters. Collectors may use their own codes
/// for domain-specific failures; all codes are stable and safe for JSON.
pub mod reason {
    pub const NO_RESULT: &str = "collector_returned_no_result";
    pub const INVALID_JSON: &str = "collector_returned_invalid_json";
    pub const NOT_STRUCTURED: &str = "collector_returned_no_structured_result";
    pub const SCHEMA_MISMATCH: &str = "collector_result_schema_mismatch";
    pub const EVALUATION_FAILED: &str = "evaluation_failed";
    pub const CDP_COMMAND_FAILED: &str = "cdp_command_failed";
    pub const HTTP_REQUEST_FAILED: &str = "http_request_failed";
    /// The other host variant (www / apex) did not answer: the page itself
    /// was measured, the side check has nothing to compare.
    pub const ALTERNATE_HOST_UNREACHABLE: &str = "alternate_host_unreachable";
}

/// Side checks: optional probes about the *site* around the audited page,
/// not about the page's own content — the other host variant (apex / www)
/// and the TLS certificate details of the connection. Their loss is a gap of
/// that single check, recorded as a failed subcheck with its reason and
/// listed as an audit caveat. It does not make the module `Partial` and does
/// not qualify the audit (`audit_quality`, decision, batch counts): the page
/// was measured in full. A lost *page* measurement (headers, links, scripts)
/// is no side check. See `docs/OUTPUT_CONTRACT.md`.
pub const SIDE_CHECKS: &[&str] = &["seo.www_redirect", "security.certificate"];

/// Whether `collector` is a side check (see [`SIDE_CHECKS`]).
pub fn is_side_check(collector: &str) -> bool {
    SIDE_CHECKS.contains(&collector)
}

/// Decode a collection script's result: the script returns a JSON string.
/// Missing, malformed, scalar or schema-violating results are failures,
/// never an empty measurement.
pub fn decode_js<T: serde::de::DeserializeOwned>(
    value: Option<&serde_json::Value>,
) -> Collected<T> {
    let Some(text) = value.and_then(serde_json::Value::as_str) else {
        return Collected::Failed(reason::NO_RESULT);
    };
    let Ok(decoded) = serde_json::from_str::<serde_json::Value>(text) else {
        return Collected::Failed(reason::INVALID_JSON);
    };
    if !decoded.is_object() && !decoded.is_array() {
        return Collected::Failed(reason::NOT_STRUCTURED);
    }
    match serde_json::from_value(decoded) {
        Ok(v) => Collected::Measured(v),
        Err(_) => Collected::Failed(reason::SCHEMA_MISMATCH),
    }
}

/// Evaluate a collection script that returns a JSON string and decode it
/// (see [`decode_js`]). An evaluation error is a failure, not an empty page.
pub async fn evaluate_js<T: serde::de::DeserializeOwned>(
    page: &chromiumoxide::Page,
    script: &str,
) -> Collected<T> {
    match page.evaluate(script).await {
        Ok(result) => decode_js(result.value()),
        Err(_) => Collected::Failed(reason::EVALUATION_FAILED),
    }
}

/// Evaluate a script that returns a plain value (a boolean, a count). A
/// missing, `null` or differently typed value is a failure — never `false`
/// or `0`.
pub async fn evaluate_js_value<T: serde::de::DeserializeOwned>(
    page: &chromiumoxide::Page,
    script: &str,
) -> Collected<T> {
    let Ok(result) = page.evaluate(script).await else {
        return Collected::Failed(reason::EVALUATION_FAILED);
    };
    decode_js_value(result.value())
}

/// See [`evaluate_js_value`].
pub fn decode_js_value<T: serde::de::DeserializeOwned>(
    value: Option<&serde_json::Value>,
) -> Collected<T> {
    match value {
        None | Some(serde_json::Value::Null) => Collected::Failed(reason::NO_RESULT),
        Some(value) => match serde_json::from_value(value.clone()) {
            Ok(v) => Collected::Measured(v),
            Err(_) => Collected::Failed(reason::SCHEMA_MISMATCH),
        },
    }
}

/// An object-shaped collection result, for scripts whose fields are read
/// one by one. An array or scalar is a schema mismatch.
pub type JsObject = serde_json::Map<String, serde_json::Value>;

/// One collector's outcome in the report (`module_runs[].subchecks[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionRecord {
    pub collector: String,
    pub module: String,
    pub state: CollectionState,
    pub method: CollectionMethod,
    pub method_version: u32,
    pub scoring: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<String>,
}

/// Records every collection of one page in one viewport. Handed to the
/// modules through `ModuleContext`; the pipeline folds the records
/// into the module runs afterwards.
#[derive(Debug, Default)]
pub struct CollectionLog {
    records: Mutex<Vec<CollectionRecord>>,
}

impl CollectionLog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record `collected` for `spec` and hand it back.
    pub fn record<T>(&self, spec: &'static CollectorSpec, collected: Collected<T>) -> Collected<T> {
        let record = CollectionRecord {
            collector: spec.id.to_string(),
            module: spec.module.to_string(),
            state: collected.state(),
            method: spec.method,
            method_version: spec.method_version,
            scoring: spec.scoring,
            reason_code: collected.reason_code().map(str::to_string),
            gaps: collected.gaps().iter().map(|g| g.to_string()).collect(),
        };
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(record);
        collected
    }

    /// Add a record that was built from an existing ledger (rule outcomes)
    /// rather than from one collection call.
    pub(crate) fn push(&self, record: CollectionRecord) {
        self.records
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(record);
    }

    pub fn into_records(self) -> Vec<CollectionRecord> {
        self.records
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Test support: [`assert_js_contract`] for scripts that return a plain
/// value instead of a JSON string.
#[cfg(test)]
pub(crate) fn assert_js_value_contract<T: serde::de::DeserializeOwned>(valid: serde_json::Value) {
    for input in [
        None,
        Some(serde_json::Value::Null),
        Some(serde_json::json!("text")),
    ] {
        assert!(
            decode_js_value::<T>(input.as_ref()).value().is_none(),
            "{input:?} must fail"
        );
    }
    assert!(
        decode_js_value::<T>(Some(&valid)).value().is_some(),
        "valid result must decode"
    );
}

/// Test support: the generic counter-cases of a JavaScript collector. The
/// script result missing, invalid, scalar or of the wrong shape is a
/// failure; `valid` decodes to a measurement.
#[cfg(test)]
pub(crate) fn assert_js_contract<T: serde::de::DeserializeOwned>(valid: serde_json::Value) {
    let as_result = |v: serde_json::Value| serde_json::Value::String(v.to_string());
    let wrong_shape = if valid.is_array() {
        serde_json::json!({"unexpected": true})
    } else {
        serde_json::json!([[true]])
    };
    for (input, expected) in [
        (None, reason::NO_RESULT),
        (Some(serde_json::json!("{not json")), reason::INVALID_JSON),
        (
            Some(as_result(serde_json::json!(42))),
            reason::NOT_STRUCTURED,
        ),
        (Some(as_result(wrong_shape)), reason::SCHEMA_MISMATCH),
    ] {
        let state = decode_js::<T>(input.as_ref());
        assert_eq!(
            state.reason_code(),
            Some(expected),
            "{input:?} must fail with {expected}"
        );
    }
    assert!(
        decode_js::<T>(Some(&as_result(valid))).value().is_some(),
        "valid result must decode"
    );
}
