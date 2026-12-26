//! Collection contract (#777): the value types are leaf types in
//! `crate::contracts::collection`; this module keeps the registry of every
//! collector ([`COLLECTORS`]) and the folding of records into module runs,
//! which name the analysis modules and `ModuleRun`. The leaf types are
//! re-exported, so `crate::audit::collection::*` is unchanged.

pub use crate::contracts::collection::*;

/// Attach each record to the run of its module. A module that returned data
/// but lost (part of) a collection is `Partial`, not `Completed`: its result
/// rests on fewer measurements than it claims; one whose every collection
/// was lost is `Failed`. Records of a module without a run are dropped —
/// the module did not run.
pub(crate) fn fold_records(runs: &mut [super::ModuleRun], records: Vec<CollectionRecord>) {
    use super::ExecutionStatus;
    for record in records {
        debug_assert!(
            collector(&record.collector).is_some(),
            "collector {} is not listed in COLLECTORS",
            record.collector
        );
        let Some(run) = runs
            .iter_mut()
            .rev()
            .find(|run| run.module == record.module)
        else {
            continue;
        };
        if record.state.is_gap()
            && !is_side_check(&record.collector)
            && run.status == ExecutionStatus::Completed
        {
            run.status = ExecutionStatus::Partial;
            run.reason_code = Some(if record.scoring {
                "scoring_collection_failed".to_string()
            } else {
                "collection_incomplete".to_string()
            });
        }
        run.subchecks.push(record.into());
    }
    for run in runs.iter_mut() {
        let collections: Vec<_> = run.subchecks.iter().filter_map(|s| s.state).collect();
        if !collections.is_empty()
            && collections.iter().all(|state| {
                matches!(
                    state,
                    CollectionState::Failed | CollectionState::Unsupported
                )
            })
            && run.status == ExecutionStatus::Partial
        {
            run.status = ExecutionStatus::Failed;
            run.reason_code = Some("all_collections_failed".to_string());
        }
    }
}

/// Every collector the audit runs. A collector missing here is a contract
/// violation (see the inventory tests).
pub static COLLECTORS: &[&CollectorSpec] = &[
    &crate::seo::meta::META,
    &crate::seo::headings::HEADINGS,
    &crate::seo::social::SOCIAL,
    &crate::seo::technical::TECHNICAL,
    &crate::seo::technical::COOKIE_INVENTORY,
    &crate::seo::technical::BROKEN_LINKS,
    &crate::seo::technical::SERVICE_WORKERS,
    &crate::seo::technical::WEB_MANIFEST,
    &crate::seo::technical::WWW_REDIRECT,
    &crate::seo::schema::STRUCTURED_DATA,
    &crate::seo::schema_parity::VISIBLE_FACTS,
    &crate::seo::robots::ROBOTS_TXT,
    &crate::seo::robots::SITEMAP_NOINDEX,
    &crate::seo::robots::LLMS_TXT,
    &crate::seo::image_efficiency::IMAGE_EFFICIENCY,
    &crate::seo::page_health::dom::DOM_INSPECTION,
    &crate::seo::page_health::probes::HEADERS,
    &crate::seo::page_health::probes::REDIRECT_CHAIN,
    &crate::seo::page_health::probes::CUSTOM_404,
    &crate::seo::page_health::probes::RESOURCE_CACHE,
    &crate::seo::page_health::probes::URL_CANONICALIZATION,
    &crate::mobile::MOBILE,
    &crate::patterns::help_mechanisms::HELP_MECHANISMS,
    &crate::patterns::easy_language::EASY_LANGUAGE,
    &crate::display::DISPLAY_MODES,
    &crate::html_conform::DOCUMENT,
    #[cfg(feature = "experimental")]
    &crate::content_visibility::ssr_gap::SSR_GAP,
    #[cfg(feature = "experimental")]
    &crate::audit::catalog::page_flow::DOM_MAIN,
    #[cfg(feature = "experimental")]
    &crate::audit::catalog::page_flow::EARLY_TEXT,
    &crate::tech_stack::DETECTION,
    &crate::best_practices::console_errors::CONSOLE,
    &crate::best_practices::vulnerable_libs::LIBRARIES,
    &crate::performance::vitals::OBSERVERS,
    &crate::performance::vitals::CDP_METRICS,
    &crate::performance::vitals::NAVIGATION_TIMING,
    &crate::performance::vitals::LCP,
    &crate::performance::vitals::FCP,
    &crate::performance::vitals::CLS,
    &crate::performance::vitals::TBT,
    &crate::performance::vitals::SCROLL_PASS,
    &crate::audit::catalog::performance::CONTENT_WEIGHT,
    &crate::audit::catalog::performance::RENDER_BLOCKING,
    &crate::audit::catalog::performance::THIRD_PARTY,
    &crate::audit::catalog::performance::CRITICAL_CHAIN,
    &crate::audit::catalog::performance::MINIFICATION,
    &crate::audit::catalog::performance::ANIMATIONS,
    &crate::performance::coverage::JS_COVERAGE,
    &crate::performance::coverage::CSS_COVERAGE,
    &crate::performance::third_party::ISOLATION,
    &crate::security::HEADERS,
    &crate::security::SOURCE_MAPS,
    &crate::security::CERTIFICATE,
    &crate::security::META_CSP,
    &crate::security::DOCUMENT_MATCH,
    &crate::privacy::FIRST_VISIT,
    &crate::audit::capture_collectors::NAVIGATION_SNAPSHOT,
    &crate::audit::capture_collectors::AX_TREE,
    &crate::audit::capture_collectors::CONSENT_BANNER,
    &crate::audit::capture_collectors::EXCLUSION_SCOPE,
    &crate::audit::capture_collectors::FRAMES,
    &crate::audit::capture_collectors::PAGE_STABILITY,
    &crate::audit::capture_collectors::RULE_EXECUTION,
    &crate::audit::capture_collectors::JOURNEY_TAB_WALK,
    &crate::audit::capture_collectors::JOURNEY_SKIP_LINK,
    &crate::audit::capture_collectors::JOURNEY_DISCLOSURE,
    &crate::audit::capture_collectors::JOURNEY_MODAL,
    &crate::audit::capture_collectors::JOURNEY_TABS,
    &crate::audit::capture_collectors::JOURNEY_MENU,
    &crate::audit::capture_collectors::JOURNEY_FORM_ERROR,
    &crate::audit::capture_collectors::JOURNEY_ADD_TO_CART,
    &crate::audit::capture_collectors::JOURNEY_QUANTITY_STEPPER,
    &crate::audit::capture_collectors::JOURNEY_SPA_NAVIGATION,
];

/// Look up a collector by id.
pub fn collector(id: &str) -> Option<&'static CollectorSpec> {
    COLLECTORS.iter().copied().find(|spec| spec.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Deserialize)]
    struct Sample {
        count: u32,
    }

    #[test]
    fn decode_js_never_turns_a_failure_into_a_measurement() {
        for (value, reason) in [
            (None, reason::NO_RESULT),
            (Some(serde_json::Value::Null), reason::NO_RESULT),
            (Some(serde_json::json!("not json")), reason::INVALID_JSON),
            (Some(serde_json::json!("null")), reason::NOT_STRUCTURED),
            (
                Some(serde_json::json!("{\"count\":\"x\"}")),
                reason::SCHEMA_MISMATCH,
            ),
        ] {
            assert_eq!(
                decode_js::<Sample>(value.as_ref()),
                Collected::Failed(reason),
                "{value:?}"
            );
        }
        assert_eq!(
            decode_js::<Sample>(Some(&serde_json::json!("{\"count\":2}"))),
            Collected::Measured(Sample { count: 2 })
        );
    }

    #[test]
    fn js_object_rejects_arrays() {
        assert_eq!(
            decode_js::<JsObject>(Some(&serde_json::json!("[]"))),
            Collected::Failed(reason::SCHEMA_MISMATCH)
        );
        assert!(decode_js::<JsObject>(Some(&serde_json::json!("{}")))
            .value()
            .is_some());
    }

    #[test]
    fn empty_measurement_is_not_a_failure() {
        let collected = decode_js::<Vec<u32>>(Some(&serde_json::json!("[]")))
            .empty_if(|v: &Vec<u32>| v.is_empty());
        assert_eq!(collected.state(), CollectionState::Empty);
        assert_eq!(collected.value(), Some(&Vec::new()));
    }

    #[test]
    fn log_records_state_reason_and_gaps() {
        let spec = &crate::seo::page_health::probes::URL_CANONICALIZATION;
        let log = CollectionLog::new();
        log.record(spec, Collected::<()>::Failed(reason::HTTP_REQUEST_FAILED));
        log.record(
            spec,
            Collected::Partial {
                value: (),
                gaps: vec!["second_request"],
            },
        );
        let records = log.into_records();
        assert_eq!(records[0].state, CollectionState::Failed);
        assert_eq!(
            records[0].reason_code.as_deref(),
            Some(reason::HTTP_REQUEST_FAILED)
        );
        assert_eq!(records[1].gaps, vec!["second_request".to_string()]);
    }

    /// The counter-cases of every collector, by id. A collector in
    /// [`COLLECTORS`] without an entry here fails
    /// `every_collector_has_counter_cases`.
    fn counter_cases() -> Vec<(&'static str, fn())> {
        use crate::seo::page_health::probes::counter_cases as probes;
        use crate::seo::technical::counter_cases as technical;
        vec![
            ("seo.meta", crate::seo::meta::counter_cases),
            ("seo.headings", crate::seo::headings::counter_cases),
            ("seo.social", crate::seo::social::counter_cases),
            ("seo.technical", crate::seo::technical::counter_cases),
            ("seo.cookie_inventory", technical::browser_state),
            ("seo.broken_links", technical::broken_links),
            ("seo.service_worker_registrations", technical::browser_state),
            ("seo.web_manifest", technical::web_manifest),
            ("seo.www_redirect", technical::www_redirect),
            ("seo.structured_data", crate::seo::schema::counter_cases),
            (
                "seo.schema_visible_facts",
                crate::seo::schema_parity::counter_cases,
            ),
            ("seo.robots_txt", crate::seo::robots::counter_cases),
            ("seo.sitemap_noindex", crate::seo::robots::counter_cases),
            ("seo.llms_txt", crate::seo::robots::counter_cases),
            (
                "seo.image_efficiency",
                crate::seo::image_efficiency::counter_cases,
            ),
            (
                "seo.page_health.dom",
                crate::seo::page_health::dom::counter_cases,
            ),
            ("seo.page_health.headers", probes::transport_failure),
            ("seo.page_health.redirect_chain", probes::transport_failure),
            ("seo.page_health.custom_404", probes::transport_failure),
            ("seo.page_health.resource_cache", probes::valid_empty),
            (
                "seo.page_health.url_canonicalization",
                probes::partial_result,
            ),
            ("mobile.friendliness", crate::mobile::counter_cases),
            (
                "accessibility.help_mechanisms",
                crate::patterns::help_mechanisms::counter_cases,
            ),
            (
                "accessibility.easy_language",
                crate::patterns::easy_language::counter_cases,
            ),
            ("accessibility.display_modes", crate::display::counter_cases),
            ("html_conform.document", crate::html_conform::counter_cases),
            #[cfg(feature = "experimental")]
            (
                "content_visibility.ssr_gap",
                crate::content_visibility::ssr_gap::counter_cases,
            ),
            #[cfg(feature = "experimental")]
            (
                "journey.dom_main",
                crate::audit::catalog::page_flow::counter_cases,
            ),
            #[cfg(feature = "experimental")]
            (
                "journey.early_text",
                crate::audit::catalog::page_flow::counter_cases,
            ),
            ("tech_stack.detection", crate::tech_stack::counter_cases),
            (
                "best_practices.console",
                crate::best_practices::console_errors::counter_cases,
            ),
            (
                "best_practices.libraries",
                crate::best_practices::vulnerable_libs::counter_cases,
            ),
            (
                "performance.observers",
                crate::performance::vitals::counter_cases,
            ),
            (
                "performance.cdp_metrics",
                crate::performance::vitals::counter_cases,
            ),
            (
                "performance.navigation_timing",
                crate::performance::vitals::counter_cases,
            ),
            ("performance.lcp", crate::performance::vitals::counter_cases),
            ("performance.fcp", crate::performance::vitals::counter_cases),
            ("performance.cls", crate::performance::vitals::counter_cases),
            ("performance.tbt", crate::performance::vitals::counter_cases),
            (
                "performance.scroll_pass",
                crate::performance::vitals::counter_cases,
            ),
            (
                "performance.content_weight",
                crate::performance::content_weight::counter_cases,
            ),
            (
                "performance.render_blocking",
                crate::performance::render_blocking::counter_cases,
            ),
            (
                "performance.third_party",
                crate::performance::third_party::counter_cases,
            ),
            (
                "performance.critical_chain",
                crate::performance::critical_chain::counter_cases,
            ),
            (
                "performance.minification",
                crate::performance::minification::counter_cases,
            ),
            (
                "performance.animations",
                crate::performance::animations::counter_cases,
            ),
            (
                "performance.js_coverage",
                crate::performance::coverage::counter_cases,
            ),
            (
                "performance.css_coverage",
                crate::performance::coverage::counter_cases,
            ),
            (
                "performance.third_party_isolation",
                crate::performance::third_party::counter_cases,
            ),
            (
                "privacy.first_visit",
                crate::privacy::first_visit::tests::counter_cases,
            ),
            ("security.headers", crate::security::counter_cases),
            ("security.source_maps", crate::security::counter_cases),
            ("security.certificate", crate::security::counter_cases),
            ("security.meta_csp", crate::security::counter_cases),
            ("security.document_match", crate::security::counter_cases),
            (
                "accessibility.navigation_snapshot",
                crate::audit::capture_collectors::cases::navigation_snapshot,
            ),
            (
                "accessibility.ax_tree",
                crate::audit::capture_collectors::cases::ax_tree,
            ),
            (
                "accessibility.consent_banner",
                crate::audit::capture_collectors::cases::consent_banner,
            ),
            (
                "accessibility.exclusion_scope",
                crate::audit::capture_collectors::cases::exclusion_scope,
            ),
            (
                "accessibility.frames",
                crate::audit::capture_collectors::cases::frames,
            ),
            (
                "accessibility.page_stability",
                crate::audit::capture_collectors::cases::page_stability,
            ),
            (
                "accessibility.rule_execution",
                crate::audit::capture_collectors::cases::rule_execution,
            ),
            (
                "accessibility_journey.tab_walk",
                crate::audit::capture_collectors::cases::journey_tab_walk,
            ),
            (
                "accessibility_journey.skip_link",
                crate::audit::capture_collectors::cases::journey_skip_link,
            ),
            (
                "accessibility_journey.disclosure",
                crate::audit::capture_collectors::cases::journey_disclosure,
            ),
            (
                "accessibility_journey.modal",
                crate::audit::capture_collectors::cases::journey_modal,
            ),
            (
                "accessibility_journey.tabs",
                crate::audit::capture_collectors::cases::journey_tabs,
            ),
            (
                "accessibility_journey.menu",
                crate::audit::capture_collectors::cases::journey_menu,
            ),
            (
                "accessibility_journey.form_error",
                crate::audit::capture_collectors::cases::journey_form_error,
            ),
            (
                "accessibility_journey.add_to_cart",
                crate::audit::capture_collectors::cases::journey_add_to_cart,
            ),
            (
                "accessibility_journey.quantity_stepper",
                crate::audit::capture_collectors::cases::journey_quantity_stepper,
            ),
            (
                "accessibility_journey.spa_navigation",
                crate::audit::capture_collectors::cases::journey_spa_navigation,
            ),
        ]
    }

    #[test]
    fn every_collector_has_counter_cases() {
        let cases = counter_cases();
        // Several collectors share one function; each runs once.
        let mut ran: Vec<fn()> = Vec::new();
        for spec in COLLECTORS {
            let Some((_, case)) = cases.iter().find(|(id, _)| *id == spec.id) else {
                panic!("collector {} has no counter-cases", spec.id);
            };
            if !ran.iter().any(|done| std::ptr::fn_addr_eq(*done, *case)) {
                case();
                ran.push(*case);
            }
        }
        for (id, _) in &cases {
            assert!(
                collector(id).is_some(),
                "counter-cases for unknown collector {id}"
            );
        }
    }

    /// #777: the seventeen capture-layer entries each own a counter-case; a
    /// function shared between two of them would let one entry's case stand
    /// in for the other's.
    #[test]
    fn every_capture_entry_has_its_own_counter_case() {
        let cases = counter_cases();
        let ids = [
            "accessibility.navigation_snapshot",
            "accessibility.ax_tree",
            "accessibility.consent_banner",
            "accessibility.exclusion_scope",
            "accessibility.frames",
            "accessibility.page_stability",
            "accessibility.rule_execution",
            "accessibility_journey.tab_walk",
            "accessibility_journey.skip_link",
            "accessibility_journey.disclosure",
            "accessibility_journey.modal",
            "accessibility_journey.tabs",
            "accessibility_journey.menu",
            "accessibility_journey.form_error",
            "accessibility_journey.add_to_cart",
            "accessibility_journey.quantity_stepper",
            "accessibility_journey.spa_navigation",
        ];
        assert_eq!(ids.len(), 17);
        let case_of = |id: &str| {
            cases
                .iter()
                .find(|(case_id, _)| *case_id == id)
                .unwrap_or_else(|| panic!("{id} has no counter-case"))
                .1
        };
        for (i, id) in ids.iter().enumerate() {
            for other in &ids[i + 1..] {
                assert!(
                    !std::ptr::fn_addr_eq(case_of(id), case_of(other)),
                    "{id} and {other} share one counter-case"
                );
            }
            // Each case runs on its own, so a failure names its entry.
            let result = std::panic::catch_unwind(case_of(id));
            assert!(result.is_ok(), "the counter-case of {id} failed");
        }
    }

    /// #777: a lost collection makes the run partial, all of them
    /// lost makes it failed — not "completed" with an empty, passing result.
    #[test]
    fn fold_marks_partial_and_failed_runs() {
        use crate::audit::{ExecutionStatus, ModuleRun};
        let record = |collector: &str, state| CollectionRecord {
            collector: collector.into(),
            module: "best_practices".into(),
            state,
            method: CollectionMethod::JavaScript,
            method_version: 1,
            scoring: true,
            reason_code: None,
            gaps: vec![],
        };
        let status = |states: [CollectionState; 2]| {
            let mut runs = vec![ModuleRun {
                module: "best_practices".into(),
                status: ExecutionStatus::Completed,
                ..Default::default()
            }];
            fold_records(
                &mut runs,
                vec![
                    record("best_practices.console", states[0]),
                    record("best_practices.libraries", states[1]),
                ],
            );
            (runs[0].status, runs[0].subchecks.len())
        };
        use CollectionState::{Empty, Failed, Measured, NotApplicable};
        assert_eq!(status([Measured, Empty]), (ExecutionStatus::Completed, 2));
        assert_eq!(
            status([Measured, NotApplicable]),
            (ExecutionStatus::Completed, 2)
        );
        assert_eq!(status([Failed, Measured]), (ExecutionStatus::Partial, 2));
        assert_eq!(status([Failed, Failed]), (ExecutionStatus::Failed, 2));
    }

    /// The failed `security.headers` record that `analyze_security` leaves on
    /// a refused fetch stays on the module run as a failed subcheck.
    #[test]
    fn fold_keeps_the_failed_security_headers_record() {
        use crate::audit::{ExecutionStatus, ModuleRun};
        let mut runs = vec![ModuleRun {
            module: "security".to_string(),
            status: ExecutionStatus::Failed,
            reason_code: Some("security_analysis_failed".to_string()),
            ..Default::default()
        }];
        let records = vec![CollectionRecord {
            collector: "security.headers".into(),
            module: "security".into(),
            state: CollectionState::Failed,
            method: CollectionMethod::JavaScript,
            method_version: 1,
            scoring: true,
            reason_code: Some("http_error_status".into()),
            gaps: vec![],
        }];
        fold_records(&mut runs, records);
        assert_eq!(runs[0].status, ExecutionStatus::Failed);
        assert!(runs[0]
            .subchecks
            .iter()
            .any(|s| s.subcheck == "security.headers" && s.state == Some(CollectionState::Failed)));
    }

    #[test]
    fn inventory_ids_are_unique_and_scoped_to_their_module() {
        let mut seen = std::collections::HashSet::new();
        for spec in COLLECTORS {
            assert!(seen.insert(spec.id), "duplicate collector id {}", spec.id);
            assert!(
                spec.id.starts_with(&format!("{}.", spec.module)),
                "{} must start with its module {}",
                spec.id,
                spec.module
            );
        }
    }
}
