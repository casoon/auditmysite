//! Output formatting module
//!
//! Provides formatters for different output formats: JSON, CLI tables, PDF (Typst).

pub mod ai;
pub mod builder;
pub mod csv;
pub mod explanations;
pub mod gitlab;
mod json;
mod localized;
pub mod module;
#[cfg(feature = "pdf")]
mod pdf;
pub(crate) mod profile;
pub mod renderer;
pub mod report_model;
pub mod sarif;
pub mod search_experience;
pub mod snapshot_export;
pub mod sr_audit_json;
pub mod summary;
pub mod technician;
pub mod terminal;

pub use ai::{format_ai_json, format_ai_json_with_annotations};
pub use csv::format_csv;
pub use gitlab::format_gitlab_code_quality;
pub use json::{
    format_json_batch, format_json_cached, format_json_normalized, format_json_replay,
    UnifiedReport,
};
#[cfg(feature = "pdf")]
#[cfg(feature = "pdf")]
pub(crate) use pdf::generate_profile_pdf;
#[cfg(feature = "pdf")]
pub use pdf::{
    generate_batch_pdf, generate_batch_pdf_with_annotations, generate_batch_typ,
    generate_batch_typ_with_annotations, generate_pdf, generate_pdf_with_annotations, generate_typ,
    generate_typ_with_annotations,
};
pub use renderer::{JsonRenderer, ReportRenderer, SummaryRenderer};
pub use sarif::format_sarif;
pub use snapshot_export::export_snapshot_yaml;
pub use sr_audit_json::export_sr_audit;
pub use summary::format_summary;

#[cfg(test)]
mod tests;
