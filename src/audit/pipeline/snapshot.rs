//! [`SnapshotData`]: what one viewport pass collected, and its extraction
//! through the module catalog.

use chromiumoxide::Page;
use tracing::{debug, info};

use super::super::catalog::AuditCatalog;
use super::super::module::{ModuleContext, ModuleData, Viewport};
use super::super::report::PerformanceResults;
use super::PipelineConfig;
use crate::accessibility::{extract_ax_tree, AXTree};
use crate::best_practices::BestPracticesAnalysis;
use crate::error::Result;
use crate::mobile::MobileFriendliness;
#[cfg(feature = "experimental")]
use crate::page_flow::JourneyAnalysis;
use crate::security::SecurityAnalysis;
use crate::seo::SeoAnalysis;
#[cfg(feature = "experimental")]
use crate::ux::UxAnalysis;

/// Extracted snapshot data from a loaded page (one viewport pass).
/// Captured page snapshot for one audit. Returned by `audit_page` so the caller
/// can persist the cache entry after post-processing; fields stay crate-internal.
#[derive(Debug, Clone)]
pub struct SnapshotData {
    pub(super) ax_tree: AXTree,
    pub(super) performance: Option<PerformanceResults>,
    pub(super) seo: Option<SeoAnalysis>,
    pub(super) security: Option<SecurityAnalysis>,
    pub(super) mobile: Option<MobileFriendliness>,
    #[cfg(feature = "experimental")]
    pub(super) ux: Option<UxAnalysis>,
    #[cfg(feature = "experimental")]
    pub(super) journey: Option<JourneyAnalysis>,
    pub(super) html_conform: Option<crate::html_conform::HtmlConformAnalysis>,
    pub(super) tech_stack: Option<crate::tech_stack::TechStackAnalysis>,
    pub(super) best_practices: Option<BestPracticesAnalysis>,
    pub(super) module_runs: Vec<crate::audit::ModuleRun>,
}

impl SnapshotData {
    /// Route a `ModuleData` payload into the matching snapshot field.
    ///
    /// Called once per collected module after `catalog.collect_all()`. Keeping
    /// the routing here means adding a new module only requires updating
    /// `SnapshotData` and this method — not the pipeline loop body.
    pub(super) fn apply_module_data(
        &mut self,
        module_id: &str,
        viewport: Viewport,
        data: ModuleData,
    ) {
        let viewport = match viewport {
            Viewport::Desktop => "desktop",
            Viewport::Mobile => "mobile",
        };
        let derive_only = matches!(
            module_id,
            "source_quality" | "ai_visibility" | "content_visibility" | "commerce"
        );
        let status = match &data {
            ModuleData::HtmlConform(h) if !h.checked => crate::audit::ExecutionStatus::Failed,
            ModuleData::Error(_) => crate::audit::ExecutionStatus::Failed,
            ModuleData::None if derive_only => crate::audit::ExecutionStatus::Skipped,
            ModuleData::None => crate::audit::ExecutionStatus::Failed,
            _ => crate::audit::ExecutionStatus::Completed,
        };
        self.module_runs.push(crate::audit::ModuleRun {
            module: module_id.to_string(),
            status,
            viewports: vec![viewport.to_string()],
            subchecks: Vec::new(),
            reason_code: match &data {
                ModuleData::Error(_) => Some("module_collection_failed".to_string()),
                ModuleData::None if derive_only => Some("derive_phase".to_string()),
                ModuleData::None => Some("no_data_returned".to_string()),
                _ => None,
            },
            message: match &data {
                ModuleData::Error(_) => Some("The module could not be collected.".to_string()),
                _ => None,
            },
        });
        match data {
            ModuleData::None => {}
            ModuleData::Performance(p) => self.performance = Some(*p),
            ModuleData::Seo(s) => self.seo = Some(*s),
            ModuleData::Security(s) => self.security = Some(*s),
            ModuleData::Mobile(m) => self.mobile = Some(*m),
            #[cfg(feature = "experimental")]
            ModuleData::Ux(u) => self.ux = Some(*u),
            #[cfg(feature = "experimental")]
            ModuleData::Journey(j) => self.journey = Some(*j),
            ModuleData::HtmlConform(h) => self.html_conform = Some(*h),
            ModuleData::TechStack(t) => self.tech_stack = Some(*t),
            ModuleData::BestPractices(b) => self.best_practices = Some(*b),
            #[cfg(feature = "experimental")]
            ModuleData::SourceQuality(_)
            | ModuleData::AiVisibility(_)
            | ModuleData::ContentVisibility(_) => {}
            ModuleData::Error(_) => {}
        }
    }
}

impl SnapshotData {
    /// Attach each collector's record to its module's run (#777). A module
    /// that returned data but lost (part of) a collection is `Partial`, not
    /// `Completed`: its result rests on fewer measurements than it claims.
    fn apply_collection_records(
        &mut self,
        records: Vec<crate::audit::collection::CollectionRecord>,
    ) {
        crate::audit::collection::fold_records(&mut self.module_runs, records);
    }

    /// Whether `module` lost a scoring collection in this viewport.
    pub(super) fn scoring_gap(&self, module: &str) -> bool {
        self.module_runs
            .iter()
            .filter(|run| run.module == module)
            .flat_map(|run| &run.subchecks)
            .any(crate::audit::SubcheckRun::is_scoring_gap)
    }
}

pub(super) async fn extract_snapshot(
    page: &Page,
    url: &str,
    viewport: Viewport,
    config: &PipelineConfig,
) -> Result<SnapshotData> {
    debug!("Extracting Accessibility Tree...");
    let ax_tree = extract_ax_tree(page).await?;
    info!("Extracted {} nodes from AXTree", ax_tree.len());

    // ── Catalog-driven collection (A3 / #332) ─────────────────────────────────
    // Eight collection modules run through the AuditCatalog. Per-module
    // failure semantics (warn + None) live inside each `impl AuditModule`.
    // Security is registered in the catalog but `is_enabled` returns false
    // here — per-pass configs drop `Module::Security` so it stays None
    // in the snapshot and the top-level fetch in `audit_page` provides the
    // actual SecurityAnalysis.
    let collection = crate::audit::collection::CollectionLog::new();
    let collected = {
        let catalog = AuditCatalog::standard();
        let ctx = ModuleContext {
            page,
            url,
            viewport,
            ax_tree: &ax_tree,
            pipeline_config: config,
            collection: &collection,
        };
        catalog.collect_all(&ctx).await?
    };

    let mut snapshot = SnapshotData {
        ax_tree,
        performance: None,
        seo: None,
        security: None,
        mobile: None,
        #[cfg(feature = "experimental")]
        ux: None,
        #[cfg(feature = "experimental")]
        journey: None,
        html_conform: None,
        tech_stack: None,
        best_practices: None,
        module_runs: Vec::new(),
    };

    for (id, data) in collected {
        snapshot.apply_module_data(id, viewport, data);
    }
    snapshot.apply_collection_records(collection.into_records());

    Ok(snapshot)
}
