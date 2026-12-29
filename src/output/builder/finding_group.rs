use crate::audit::finding_contract::FindingDomain;
use crate::audit::finding_titles::display_title;
use crate::audit::occurrence_analysis::{
    build_location_hints, build_pattern_clusters, build_representative_occurrences,
};
use crate::audit::prioritization::{derive_execution_priority, severity_to_priority};
use crate::i18n::I18n;
use crate::output::explanations::resolve_explanation;
use crate::output::report_model::{
    classify_criticality_tier, Effort, FindingGroup, FindingSource, Role,
};

use super::actions::{build_narrative_arc, derive_business_impact, localized_finding_text};

/// The one `FindingGroup` builder of the single and the batch report (#937).
/// A batch group is built from the cross-page aggregate finding
/// (`aggregate_batch_findings`: summed `occurrence_count`, highest `severity`)
/// and the pages it occurs on, the only value a finding does not carry; a
/// single report passes no pages. `pages_audited` is the number of pages the
/// report covers (1 for a single report), the reach of the display title
/// (#1170).
pub(super) fn finding_group_from_normalized(
    i18n: &I18n,
    f: crate::audit::normalized::NormalizedFinding,
    affected_urls: Vec<String>,
    pages_audited: usize,
) -> FindingGroup {
    let locale = i18n.locale();
    let en = locale == "en";
    // Shared axe_id -> rule_id -> wcag_criterion order; see
    // `explanations::resolve_explanation` for why it must not be reordered
    // (#571, #357).
    let explanation = resolve_explanation(f.axe_id.as_deref(), &f.rule_id, &f.wcag_criterion);
    // How widespread the finding is, for the "Frequent:" prefix of the
    // business impact: the pages it occurs on in a batch, its occurrences on
    // the one page of a single report. Seven occurrences on one page read
    // "Frequent" in a cross-page card (#1039).
    let spread = if affected_urls.is_empty() {
        f.occurrence_count
    } else {
        affected_urls.len()
    };
    // An HTML conformance finding gets its own business sentence; the
    // accessibility fallback put the user statement "Can exclude users." in
    // the business row (#1039).
    let business_dimension = if f.rule_id.starts_with("html_conform.") {
        "HTML Conformance"
    } else {
        f.dimension.as_str()
    };

    let (
        title,
        customer_desc,
        user_impact_text,
        business_impact,
        typical_cause,
        recommendation,
        technical_note,
        role,
        effort,
    ) = if let Some(expl) = explanation {
        (
            // The rule's own taxonomy title, as in the JSON — never the
            // explanation's, which may be the criterion's fallback text and
            // would rename e.g. an invalid ARIA value to "missing name/role".
            localized_finding_text(locale, &f).0,
            expl.customer_description(en),
            expl.user_impact(en),
            derive_business_impact(
                i18n,
                &expl.user_impact(en),
                business_dimension,
                f.severity,
                Some(f.subcategory_kind.label(false).as_str()),
                spread,
                f.bfsg_relevance.as_str(),
            ),
            expl.typical_cause(en),
            expl.recommendation(en),
            expl.technical_note(en),
            expl.responsible_role,
            expl.effort_estimate,
        )
    } else {
        // JSON-stored title/user_impact are canonical English (#406); re-derive
        // the runtime-locale text from the taxonomy for the report. There is no
        // dedicated "customer description" field in the taxonomy for rules
        // without a `RuleExplanation` — `technical_impact` is the closest
        // available substitute that is actually localized DE/EN (`description`
        // has no English counterpart). Using `f.description` here (canonical
        // English, #406) would leak raw English prose into German reports —
        // never do that (Rule C, plain-language report plan).
        let (title_loc, user_impact_loc, technical_loc) = localized_finding_text(locale, &f);
        (
            title_loc,
            technical_loc,
            user_impact_loc.clone(),
            derive_business_impact(
                i18n,
                &user_impact_loc,
                business_dimension,
                f.severity,
                Some(f.subcategory_kind.label(false).as_str()),
                spread,
                f.bfsg_relevance.as_str(),
            ),
            String::new(),
            // HTML conformance findings carry the checker's English prose and
            // no fix of their own; the written recommendation of their rule
            // family keeps them in the action plan (#899).
            if f.rule_id.starts_with("html_conform.") {
                crate::html_conform::recommendation::recommendation(&f.rule_id, i18n).1
            } else if let Some(fix) =
                super::modules::security_finding_recommendation(&f.rule_id, i18n)
            {
                // A misconfigured security header gets the fix the security
                // module lists for it; without one it had no fix and no place
                // in the action plan (#1039).
                fix
            } else if let Some(fix) = crate::audit::finding_titles::finding_fix(&f.rule_id, en) {
                // Page-health and mobile checks carry their written fix, so a
                // top action is never missing from the plan for want of one
                // (#1039).
                fix
            } else {
                f.occurrences
                    .first()
                    .and_then(|o| o.fix_suggestion.clone())
                    .unwrap_or_default()
            },
            String::new(),
            Role::Development,
            Effort::Medium,
        )
    };
    // The rule's effort is for one occurrence; the finding's complexity also
    // weighs how many there are. A card read "Aufwand: Geringe Komplexität"
    // next to "53 Vorkommen deuten auf ein Template-Problem hin".
    let effort = effort.at_least_for_complexity(&f.complexity);
    // Headings and table cells show the title without the checker's rule id
    // of an HTML conformance assertion (#1039).
    let title = crate::audit::finding_titles::display_title(&f.rule_id, en)
        .filter(|_| f.rule_id.starts_with("html_conform.assertion."))
        .unwrap_or(title);
    // Key measures, the action table and the cards name the kind of element and
    // the reach; the finding keeps its rule title for the JSON and the
    // technical part (#1170).
    let title = crate::audit::finding_titles::finding_display_title(
        &f.rule_id,
        &title,
        &f.observed_roles,
        crate::audit::finding_titles::FindingReach {
            pages_affected: affected_urls.len().max(1),
            pages_audited,
            occurrences: f.occurrence_count,
        },
        en,
    );
    let execution_priority = derive_execution_priority(f.severity, effort, f.dimension.as_str());

    let examples = explanation.map(|e| e.examples()).unwrap_or_default();
    let location_hints = build_location_hints(&f.occurrences);
    let representative_occurrences = build_representative_occurrences(&f.occurrences);
    let pattern_clusters = build_pattern_clusters(&f.occurrences);
    let additional_occurrences = f
        .occurrence_count
        .saturating_sub(representative_occurrences.len());

    let narrative = build_narrative_arc(
        i18n,
        f.occurrence_count,
        f.severity,
        f.dimension.as_str(),
        &customer_desc,
        &user_impact_text,
        &business_impact,
        &typical_cause,
        &recommendation,
        effort,
        role,
    );

    let structural_cause = if f.occurrence_count >= 10 {
        Some(i18n.t_args(
            "finding-structural-cause-component",
            &[("count", f.occurrence_count.to_string())],
        ))
    } else if f.occurrence_count >= 5 {
        Some(i18n.t_args(
            "finding-structural-cause-shared",
            &[("count", f.occurrence_count.to_string())],
        ))
    } else {
        None
    };
    let is_component_issue = f.occurrence_count >= 10;
    let criticality_tier = classify_criticality_tier(f.category(), &f.wcag_level);

    FindingGroup {
        title,
        priority: severity_to_priority(f.severity),
        customer_description: customer_desc,
        user_impact: user_impact_text,
        business_impact,
        typical_cause,
        recommendation,
        technical_note,
        affected_urls,
        additional_occurrences,
        pattern_clusters,
        location_hints,
        representative_occurrences,
        responsible_role: role,
        effort,
        execution_priority,
        examples,
        structural_cause,
        is_component_issue,
        criticality_tier,
        finding: f,
        narrative,
        sources: Vec::new(),
    }
}

/// The findings of `reports` merged into the finding `lead_id`, one entry per
/// rule in the order they first occur.
pub(super) fn merged_sources(
    i18n: &I18n,
    reports: &[crate::audit::normalized::NormalizedReport],
    lead_id: &str,
) -> Vec<FindingSource> {
    let en = i18n.locale() == "en";
    let mut sources: Vec<FindingSource> = Vec::new();
    for finding in reports.iter().flat_map(|report| &report.findings) {
        if !finding.merged_into.iter().any(|id| id == lead_id) {
            continue;
        }
        if let Some(source) = sources.iter_mut().find(|s| s.finding_id == finding.id) {
            source.occurrence_count += finding.occurrence_count;
            continue;
        }
        let positions = finding
            .occurrences
            .iter()
            .filter(|_| finding.contract.domain == FindingDomain::HtmlConformance)
            .filter_map(|occurrence| occurrence.selector.clone())
            .collect();
        sources.push(FindingSource {
            domain: finding.contract.domain,
            rule_id: finding.rule_id.clone(),
            finding_id: finding.id.clone(),
            title: display_title(&finding.rule_id, en)
                .unwrap_or_else(|| localized_finding_text(i18n.locale(), finding).0),
            message: finding
                .occurrences
                .first()
                .map(|occurrence| occurrence.message.clone())
                .unwrap_or_default(),
            occurrence_count: finding.occurrence_count,
            positions,
        });
    }
    sources
}

#[cfg(test)]
mod fallback_tests {
    use super::finding_group_from_normalized;
    use crate::audit::normalized::{
        ComplexityKind, ExpectedImpactKind, NormalizedFinding, ReportVisibilityData, ScoreEffect,
        ScoreImpactData,
    };
    use crate::i18n::I18n;
    use crate::wcag::Severity;

    /// `timing/meta-refresh` (WCAG 2.2.1) has no `RuleExplanation` entry
    /// in `explanations.rs` — a real, currently-uncovered rule (verified by
    /// auditing `EXPLANATIONS` against the taxonomy), so this exercises the
    /// `finding_group_from_normalized` fallback branch. `description` is set
    /// to a raw-English marker that must never surface as `customer_description`.
    fn uncovered_rule_finding() -> NormalizedFinding {
        NormalizedFinding {
            known: false,
            contract: Default::default(),
            merged_into: Vec::new(),
            origin: Default::default(),
            providers: Default::default(),
            observed_roles: Default::default(),
            urgent_occurrences: None,
            id: String::new(),
            patterns: Vec::new(),
            pattern_count: 0,
            rule_id: "timing/meta-refresh".into(),
            wcag_criterion: "2.2.1".into(),
            axe_id: None,
            wcag_level: "A".into(),
            dimension: "Accessibility".into(),
            subcategory: "Navigation Interaction".into(),
            issue_class: "Weak".into(),
            dimension_kind: crate::taxonomy::Dimension::Accessibility,
            subcategory_kind: crate::taxonomy::Subcategory::NavigationInteraction,
            issue_class_kind: crate::taxonomy::IssueClass::Weak,
            severity: Severity::High,
            user_impact: "Users need more time to enter data and may lose data through timeouts."
                .into(),
            technical_impact: "Missing refresh or timeout handling in the script/markup.".into(),
            score_impact: ScoreImpactData {
                base_penalty: 3.0,
                max_penalty: 10.0,
                scaling: "Logarithmic".into(),
            },
            report_visibility: ReportVisibilityData::default(),
            aggregation_key: "timing/meta-refresh".into(),
            title: "Non-adjustable time limit".into(),
            description: "RAW ENGLISH CANARY — must never reach a German customer_description"
                .into(),
            help_url: None,
            understanding_url: None,
            occurrence_count: 1,
            priority_score: 1.0,
            confidence: "high".into(),
            false_positive_risk: "low".into(),
            verification: "automatically_confirmed".into(),
            assurance: Default::default(),
            complexity: "medium".into(),
            complexity_reason: "Test fixture".into(),
            complexity_kind: ComplexityKind::LowScope,
            expected_impact: "Test fixture".into(),
            expected_impact_kind: ExpectedImpactKind::Other {
                occurrence_count: 1,
                score_effect: ScoreEffect::Low,
            },
            bfsg_relevance: "medium".into(),
            remediation_priority: "normal".into(),
            occurrences: vec![],
        }
    }

    /// Rule C (plain-language report plan): the no-`RuleExplanation` fallback
    /// must source `customer_description` from the localized taxonomy text,
    /// never from the raw canonical-English `NormalizedFinding.description`.
    #[test]
    fn fallback_customer_description_is_localized_not_raw_english() {
        let i18n = I18n::new("de").expect("test locale should load");
        let finding = uncovered_rule_finding();
        let group = finding_group_from_normalized(&i18n, finding.clone(), Vec::new(), 1);

        assert_ne!(group.customer_description, finding.description);
        assert!(!group.customer_description.is_empty());
        // The localized taxonomy `technical_impact` for this rule (German).
        assert_eq!(
            group.customer_description,
            crate::taxonomy::rules::RuleLookup::by_id("timing/meta-refresh")
                .expect("rule is in the catalogue")
                .technical_impact(false)
        );
    }

    /// A `landmarks/content-outside` finding (WCAG 1.3.1). Several unrelated
    /// 1.3.1 checks (tables, lists, form groups) share the criterion, so the
    /// criterion alone would resolve to a generic table/list/fieldset
    /// explanation — only the rule id identifies this as a landmark/region
    /// finding (#571).
    fn region_finding() -> NormalizedFinding {
        NormalizedFinding {
            known: false,
            id: String::new(),
            patterns: Vec::new(),
            pattern_count: 0,
            rule_id: "landmarks/content-outside".into(),
            wcag_criterion: "1.3.1".into(),
            axe_id: Some("landmarks/content-outside".into()),
            title: "Region".into(),
            description: "Element with role 'link' is not contained within a landmark region"
                .into(),
            ..uncovered_rule_finding()
        }
    }

    /// Regression for #571 (example 1): `finding_group_from_normalized` must
    /// use the `axe_id`-specific "region" explanation for a region.rs
    /// finding, not the generic WCAG-1.3.1 fallback (which is written for
    /// tables/lists/fieldsets and would show a `<table>` code example for a
    /// finding about a link outside a landmark).
    /// #1170: the group's title names the element kind and the reach; the
    /// finding keeps its rule title for the JSON.
    #[test]
    fn group_title_names_the_kind_and_reach_but_the_json_title_stays() {
        let mut finding = uncovered_rule_finding();
        finding.rule_id = "links/name-missing".to_string();
        finding.occurrence_count = 20;
        finding.observed_roles = [("link".to_string(), 20)].into();
        let urls = |n: usize| (0..n).map(|i| format!("https://example.com/{i}")).collect();
        for (en, expected) in [
            (true, "Link without an accessible name, on 2 of 5 pages"),
            (false, "Link ohne zugänglichen Namen, auf 2 von 5 Seiten"),
        ] {
            let i18n = I18n::new(if en { "en" } else { "de" }).unwrap();
            let batch = finding_group_from_normalized(&i18n, finding.clone(), urls(2), 5);
            assert_eq!(batch.title, expected);
            assert_eq!(batch.finding.title, finding.title);
        }
        let i18n = I18n::new("en").unwrap();
        let single = finding_group_from_normalized(&i18n, finding.clone(), Vec::new(), 1);
        assert_eq!(
            single.title,
            "Link without an accessible name, 20 occurrences on this page"
        );
        finding.observed_roles = [("link".to_string(), 12), ("button".to_string(), 8)].into();
        let mixed = finding_group_from_normalized(&i18n, finding, Vec::new(), 1);
        // Mixed kinds keep the rule's title; only the reach is added.
        assert_eq!(
            mixed.title,
            format!("{}, 20 occurrences on this page", mixed.finding.title)
        );
    }

    #[test]
    fn region_finding_gets_landmark_example_not_table_fallback() {
        let i18n = I18n::new("de").expect("test locale should load");
        let finding = region_finding();
        let group = finding_group_from_normalized(&i18n, finding.clone(), Vec::new(), 1);

        assert!(
            group.recommendation.contains("Landmark"),
            "expected the landmark-specific recommendation, got: {}",
            group.recommendation
        );
        assert!(
            !group.examples.iter().any(|ex| ex.bad.contains("<table>")),
            "region finding must not show the generic table example"
        );
    }

    /// A `landmark_granular.rs` `check_landmark_unique` finding (WCAG 1.3.1,
    /// rule "landmarks/not-unique"). This rule's `external_ref` is
    /// "WCAG 1.3.1", so `get_explanation`'s internal WCAG-id fallback would otherwise
    /// silently resolve to the generic 1.3.1 explanation written for
    /// tables/lists/forms — same bug class as #571 (region.rs), confirmed
    /// live against a real report.
    fn landmark_unique_finding() -> NormalizedFinding {
        NormalizedFinding {
            known: false,
            id: String::new(),
            patterns: Vec::new(),
            pattern_count: 0,
            rule_id: "landmarks/not-unique".into(),
            wcag_criterion: "1.3.1".into(),
            axe_id: Some("landmarks/not-unique".into()),
            title: "Landmarks are not uniquely named".into(),
            description: "Multiple landmarks of the same role have the same accessible name."
                .into(),
            occurrence_count: 31,
            ..uncovered_rule_finding()
        }
    }

    /// Regression: a `landmark-unique` finding must get its own
    /// title ("Landmarks nicht eindeutig benannt"), not the generic WCAG 1.3.1
    /// fallback title ("Fehlende semantische Struktur") that belongs to a
    /// different, unrelated check (tables/lists/forms structure).
    #[test]
    fn landmark_unique_finding_gets_own_title_not_generic_1_3_1_fallback() {
        let i18n = I18n::new("de").expect("test locale should load");
        let finding = landmark_unique_finding();
        let group = finding_group_from_normalized(&i18n, finding.clone(), Vec::new(), 1);

        assert_eq!(group.title, "Landmarks nicht eindeutig benannt");
        assert_ne!(group.title, "Fehlende semantische Struktur");
        // Title and occurrence_count must come from the same finding, not an
        // accidental pairing across two different findings.
        assert_eq!(group.finding.occurrence_count, 31);
    }

    /// Same fallback branch in English: no German umlauts/ß should leak in
    /// (mirrors the #406 guard-test pattern used elsewhere in the codebase).
    #[test]
    fn fallback_customer_description_en_has_no_german_umlauts() {
        let i18n = I18n::new("en").expect("test locale should load");
        let finding = uncovered_rule_finding();
        let group = finding_group_from_normalized(&i18n, finding.clone(), Vec::new(), 1);

        assert!(!group.customer_description.is_empty());
        assert!(!group
            .customer_description
            .contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']));
    }
}
