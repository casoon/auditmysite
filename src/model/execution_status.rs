use serde::{Deserialize, Serialize};

/// Execution state shared by modules, subchecks and the overall audit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ExecutionStatus {
    Completed,
    Partial,
    Failed,
    Skipped,
    NotApplicable,
    #[default]
    NotRequested,
}
