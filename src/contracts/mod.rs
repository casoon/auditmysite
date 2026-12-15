//! Leaf contract types shared by the audit and the analysis modules (WP4 of
//! `docs/MONOLITH_QUALITY_PLAN.md`).
//!
//! `contracts` imports only [`crate::model`] and [`crate::error`], so analysis
//! modules can name `Collected`, `CollectionLog` or `CollectorSpec` without
//! reaching up into `crate::audit`. `crate::contracts::collection` re-exports them.

pub(crate) mod collection;
pub(crate) mod indexability;
