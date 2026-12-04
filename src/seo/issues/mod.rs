//! The SEO issue collector (#939): one entry point for the issues of a page,
//! one list per JSON section.
//!
//! A pure function of the analysis: called with English at analysis time
//! (canonical, for JSON) and again with the report locale by the PDF
//! presentation builders (#406). The sections decide which issues exist,
//! their severity and the arguments of their Fluent messages.

pub(super) mod page_health;
pub(super) mod technical;

use super::{SeoAnalysis, SeoIssue};

/// The issues of one page: `seo.technical.issues` and
/// `seo.page_health.issues`. The page-health list is empty when the
/// page-health analysis did not run.
#[derive(Debug, Clone, Default)]
pub struct SeoIssues {
    pub technical: Vec<SeoIssue>,
    pub page_health: Vec<SeoIssue>,
}

/// The SEO issues of a page in the requested language.
pub fn collect_seo_issues(seo: &SeoAnalysis, en: bool) -> SeoIssues {
    SeoIssues {
        technical: self::technical::collect(&seo.technical, en),
        page_health: seo
            .page_health
            .as_ref()
            .map(|ph| self::page_health::collect(ph, en))
            .unwrap_or_default(),
    }
}

/// Stores the issues in canonical English, as the JSON report holds them.
pub(crate) fn bake(seo: &mut SeoAnalysis) {
    let issues = collect_seo_issues(seo, true);
    seo.technical.issues = issues.technical;
    if let Some(ph) = seo.page_health.as_mut() {
        ph.issues = issues.page_health;
    }
}
