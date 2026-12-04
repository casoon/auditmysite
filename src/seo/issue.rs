//! The one SEO issue type (#939): technical, page-health, heading,
//! structured-data and HTML validation issues.

use fluent_bundle::FluentValue;
use serde::{Deserialize, Serialize};

use crate::taxonomy::Severity;

/// An SEO issue: stable `issue_type` id, message text and severity. The
/// optional fields carry the raw values of the structured-data and HTML
/// validation issues; every other issue leaves them empty and serializes
/// without them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeoIssue {
    pub issue_type: String,
    pub message: String,
    pub severity: Severity,
    /// The JSON-LD `@type` a structured-data issue belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_type: Option<String>,
    /// Number of affected elements of an HTML validation issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Example values behind `message`, such as duplicate ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<String>,
    /// Raw values of a structured-data plausibility issue (#1271), named as
    /// the arguments of its `seo-schema-*` message, to re-derive `message` in
    /// the run language (#406). In-memory only.
    #[serde(skip)]
    pub values: Vec<(&'static str, String)>,
}

impl SeoIssue {
    pub fn new(issue_type: String, message: String, severity: Severity) -> Self {
        Self {
            issue_type,
            message,
            severity,
            schema_type: None,
            count: None,
            samples: Vec::new(),
            values: Vec::new(),
        }
    }

    /// The issue `issue_type`: its message is the Fluent message `key` with
    /// `args`, in the requested language (#406).
    pub(crate) fn localized(
        issue_type: &str,
        severity: Severity,
        key: &str,
        args: &[(&str, FluentValue)],
        en: bool,
    ) -> Self {
        Self::new(
            issue_type.to_string(),
            crate::i18n::text_args(key, args, en),
            severity,
        )
    }
}

/// A count as a Fluent argument (plural selectors need a number).
pub(crate) fn num<T: TryInto<i64>>(n: T) -> FluentValue<'static> {
    FluentValue::from(n.try_into().unwrap_or(i64::MAX))
}

/// Text as a Fluent argument.
pub(crate) fn txt(s: &str) -> FluentValue<'static> {
    FluentValue::from(s.to_string())
}
