//! The WCAG rules of one viewport pass: tree rules, the shared rules against
//! the CDP document, iframes, HTML content model, the table-driven page
//! rules, enrichment, evidence capture and the dark-scheme contrast pass.

use chromiumoxide::Page;
use tracing::{debug, info, warn};

use super::super::report::ViewportScreenshot;
use super::{PipelineConfig, SnapshotData};
use crate::accessibility::enrich_violations_with_page;
use crate::audit::Module;
use crate::wcag::{self, Violation, WcagResults};

pub(super) async fn run_rules(
    page: &Page,
    snapshot: &mut SnapshotData,
    config: &PipelineConfig,
    viewport_label: &'static str,
    evidence_budget: &mut crate::accessibility::ElementEvidenceBudget,
    exclusion: &crate::audit::exclusion::ExclusionScope,
    screenshot: Option<&ViewportScreenshot>,
) -> (
    WcagResults,
    Vec<Violation>,
    Vec<crate::audit::frames::FrameObservation>,
    crate::visual::VisualPass,
) {
    debug!("Running WCAG checks at level {}...", config.wcag_level);
    // Der geteilte Regelbestand aus `a11y-rules` laeuft gegen den per CDP
    // geholten DOM. Ersetzt unter anderem die frueheren 3.1.1-Pruefungen: Die
    // AX-Eigenschaft `language` synthetisiert Chrome aus Locale und Kontext,
    // auch wenn der Autor nie ein `lang` gesetzt hat -- die AX-basierte
    // Pruefung war fuer den haeufigsten Fall also blind, was auditmysite mit
    // einer zweiten, per JavaScript nachgeschobenen Pruefung ausgeglichen hat
    // (`apply_lang_attribute_check`). Die geteilte Regel liest das Attribut
    // direkt aus dem DOM und braucht beide nicht mehr.
    // Mit Layout-Stilen, damit die Regeln per CSS Verstecktes nicht pruefen.
    // Scheitert nur der Snapshot, laufen sie ohne Stile statt gar nicht.
    //
    // Aus demselben Abruf entstehen die Dokumente der iframes (#715).
    // Dazu die Messungen an der laufenden Seite (Rahmen, Drehung, Einfügen,
    // Fokus, Textabstand), soweit eine Regel sie liest.
    // Lazy frames still at `about:blank` load first, so the capture holds
    // their documents (#1109). The snapshot above has already read the
    // performance observers of this pass.
    crate::audit::frames::load_lazy_frames(page).await;
    let capture = crate::accessibility::fetch_dom_capture_with_probes(
        page,
        wcag::shared::probe_selection(config.wcag_level, &config.rule_filter),
    )
    .await;
    // Die Stylesheets für die geteilten Regeln über Stylesheets (Fokusrahmen,
    // reduzierte Bewegung, Ausrichtung, Blocksatz/Zeilenabstand). Ohne sie
    // stehen diese als `CapabilityMissing` im Bericht, statt zu bestehen.
    let sheets = match crate::accessibility::fetch_stylesheets(page).await {
        Ok(sheets) => Some(sheets),
        Err(e) => {
            warn!("Stylesheets fuer die geteilten Regeln nicht lesbar: {e}");
            None
        }
    };
    let doc = capture
        .as_ref()
        .map_err(|e| e.to_string())
        .and_then(|c| c.document(&snapshot.ax_tree).map_err(|e| e.to_string()));
    // The names Chrome leaves empty where accname 1.2 names the node (a link
    // around a `<figure>`) go into the captured tree as well, so the AX rules,
    // the screen-reader view and the cached snapshot read the same name as
    // the shared rules.
    if let Ok(doc) = &doc {
        doc.write_spec_names_into(&mut snapshot.ax_tree);
    }

    // Audit exclusions (#645) are applied per rule, before each rule's
    // outcome is counted — so `rule_outcomes[].findings` matches the report,
    // and neither enrichment nor evidence capture is spent on them.
    let (mut wcag_results, mut excluded) = wcag::check_all_excluding(
        &snapshot.ax_tree,
        config.wcag_level,
        &config.rule_filter,
        &|v| exclusion.excludes_located(v, &snapshot.ax_tree),
    );
    for outcome in &mut wcag_results.rule_outcomes {
        outcome.viewport = Some(viewport_label.to_string());
    }
    // The visual audit reads the same rendered document and the pass
    // screenshot taken before the snapshot; its findings are not scored.
    let page_base = page
        .url()
        .await
        .ok()
        .flatten()
        .and_then(|u| url::Url::parse(&u).ok());
    let visual = crate::visual::run_pass(
        viewport_label,
        screenshot,
        doc.as_ref().ok().and_then(|d| d.rendered()).as_ref(),
        page_base.as_ref(),
    );
    match doc {
        Ok(doc) => {
            let mut shared = match &sheets {
                Some(sheets) => {
                    wcag::shared::run_shared_rules_with_stylesheets(&doc, &config.lang, sheets)
                }
                None => wcag::shared::run_shared_rules(&doc, &config.lang),
            };
            // Was Landmarks der ganzen Seite zaehlt, liest das Dokument ohne
            // die ausgeschlossenen Teilbaeume: Die Musterseite darin machte
            // sonst die banner-Landmark der Seite zum Duplikat (#726).
            let counted_doc = capture.as_ref().ok().and_then(|c| {
                exclusion
                    .without_excluded_dom(&c.root)
                    .and_then(|root| c.document_at(&root, &snapshot.ax_tree).ok())
            });
            if let Some(counted_doc) = counted_doc {
                wcag::shared::adopt_page_counts(
                    &mut shared,
                    wcag::shared::run_shared_rules(&counted_doc, &config.lang),
                );
            }
            wcag::shared::retain_up_to_level(&mut shared, config.wcag_level);
            wcag::shared::retain_allowed(&mut shared, &config.rule_filter);
            for outcome in &mut shared.rule_outcomes {
                outcome.viewport = Some(viewport_label.to_string());
            }
            // Shared findings carry their backend node id, so they are
            // decided without the page. Their outcomes come counted from
            // `a11y-rules` (all findings per rule id) — take the dropped ones
            // back out.
            for list in [&mut shared.violations, &mut shared.warnings] {
                let (dropped, kept): (Vec<_>, Vec<_>) = std::mem::take(list)
                    .into_iter()
                    .partition(|v| exclusion.excludes_located(v, &snapshot.ax_tree));
                *list = kept;
                for v in &dropped {
                    if let Some(outcome) = shared
                        .rule_outcomes
                        .iter_mut()
                        .find(|o| Some(o.rule_id.as_str()) == v.rule_id.as_deref())
                    {
                        outcome.findings = outcome.findings.saturating_sub(1);
                    }
                }
                excluded.extend(dropped);
            }
            wcag_results.merge(shared);
        }
        Err(e) => {
            // Kein stilles Bestehen: Ohne DOM konnte keine der geteilten
            // Regeln laufen, und genau das kommt in den Bericht.
            warn!("DOM fuer die geteilten Regeln nicht verfuegbar: {e}");
            for rule in wcag::shared::SHARED_RULES {
                wcag_results.rule_outcomes.push(
                    crate::wcag::RuleRun::not_run(rule.id, crate::wcag::NotRun::Errored)
                        .with_wcag(wcag::shared::criterion_of(rule.id))
                        .in_viewport(viewport_label)
                        .with_reason("shared_dom_unavailable"),
                );
            }
        }
    }

    // Die elementbezogenen Regeln in den iframes der Seite (#715). Ohne DOM
    // lassen sich die Frames nicht aufzaehlen; die geteilten Regeln sind dann
    // oben schon als nicht gelaufen vermerkt.
    let mut frames = Vec::new();
    if let Ok(capture) = &capture {
        let page_url = page.url().await.ok().flatten().unwrap_or_default();
        let frame_pass = crate::audit::frames::audit_frames(
            page,
            capture,
            &snapshot.ax_tree,
            &crate::audit::frames::FramePassConfig {
                level: config.wcag_level,
                rule_filter: &config.rule_filter,
                lang: &config.lang,
                viewport: viewport_label,
                page_url: &page_url,
            },
            exclusion,
        )
        .await;
        crate::audit::frames::merge_into(&mut wcag_results, frame_pass.results);
        excluded.extend(frame_pass.excluded);
        frames = frame_pass.frames;
    }

    // HTML content-model conformance carries extra args (raw HTML + the
    // html-conform findings) and stays inline, like contrast and reflow
    // (#579). `html_conform`'s collect phase already ran before `run_rules`
    // is called and only populates `SnapshotData.html_conform` on the
    // mobile viewport pass (see `PipelineConfig::for_viewport`) — so this
    // is naturally a no-op on the desktop pass without any extra gating.
    if let Some(ref hc) = snapshot.html_conform {
        // html-conform declined the document (for example nesting beyond
        // its depth limit): the rule could not run, and says so (#783).
        if hc.raw_html.is_none()
            && config
                .rule_filter
                .should_run(wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id)
        {
            wcag_results.rule_outcomes.push(
                crate::wcag::RuleRun::not_run(
                    wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id,
                    crate::wcag::NotRun::Errored,
                )
                .with_wcag([wcag::rules::HTML_CONTENT_MODEL_RULE.id])
                .in_viewport(viewport_label)
                .with_reason("html_conform_not_measured"),
            );
        }
        if let Some(ref html) = hc.raw_html {
            if config
                .rule_filter
                .should_run(wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id)
            {
                let (raw_findings, dropped) = crate::audit::exclusion::filter_findings(
                    page,
                    exclusion,
                    &snapshot.ax_tree,
                    wcag::rules::check_html_content_model(html, &hc.findings),
                )
                .await;
                excluded.extend(dropped);
                // German texts for the PDF; the findings stay English (#902).
                wcag_results
                    .localized_texts
                    .extend(wcag::rules::html_content_model_german_texts(&raw_findings));
                let (outcome, findings) = page_rule_outcome(
                    wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id,
                    Some(wcag::rules::HTML_CONTENT_MODEL_RULE.id),
                    viewport_label,
                    raw_findings,
                );
                info!("Found {} HTML content-model findings", findings.len());
                wcag_results.rule_outcomes.push(outcome);
                wcag_results.extend_findings(findings);
            }
        }
    }

    // The module was requested but its collection delivered nothing (failed
    // or timed out): the rule did not run, and says so (#778).
    if snapshot.html_conform.is_none()
        && config.modules.contains(Module::HtmlConform)
        && viewport_label == crate::wcag::expectation::MOBILE
        && config
            .rule_filter
            .should_run(wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id)
    {
        wcag_results.rule_outcomes.push(
            crate::wcag::RuleRun::not_run(
                wcag::rules::HTML_CONTENT_MODEL_RULE.axe_id,
                crate::wcag::NotRun::Errored,
            )
            .with_wcag([wcag::rules::HTML_CONTENT_MODEL_RULE.id])
            .in_viewport(viewport_label)
            .with_reason("html_conform_not_collected"),
        );
    }

    // Table-driven page rules (#334). min_level gates each entry.
    for rule in wcag::rules::PAGE_RULES {
        if config.wcag_level < rule.min_level {
            continue;
        }
        // `rule.rule_id` is logging-only (a single check_fn can emit findings
        // under more than one real axe_id — see page_rules.rs's own doc
        // comment), so `[rules] disabled`/`enabled_only` (#561, follow-up to
        // #560) is applied per finding's own `rule_id` after the call rather
        // than gating the call itself. A finding without its own rule_id
        // can't be filtered and is always kept.
        let raw_findings: Vec<Violation> = (rule.check_fn)(page)
            .await
            .into_iter()
            .filter(|v| {
                v.rule_id
                    .as_deref()
                    .is_none_or(|id| config.rule_filter.should_run(id))
            })
            .collect();
        let (raw_findings, dropped) = crate::audit::exclusion::filter_findings(
            page,
            exclusion,
            &snapshot.ax_tree,
            raw_findings,
        )
        .await;
        excluded.extend(dropped);
        let criterion = rule
            .rule_id
            .split('/')
            .next()
            .filter(|id| id.chars().all(|c| c.is_ascii_digit() || c == '.'));
        let (mut outcome, findings) =
            page_rule_outcome(rule.rule_id, criterion, viewport_label, raw_findings);
        if !findings.is_empty() {
            info!("Found {} {} violations", findings.len(), rule.name);
        }
        let mut concrete_ids: std::collections::BTreeSet<&str> =
            rule.outcome_ids.iter().copied().collect();
        concrete_ids.extend(
            findings
                .iter()
                .filter_map(|finding| finding.rule_id.as_deref()),
        );
        for id in concrete_ids {
            if id == rule.rule_id {
                continue;
            }
            let mut concrete = outcome.clone();
            concrete.rule_id = id.to_string();
            concrete.wcag = crate::taxonomy::criterion_for_rule(id)
                .into_iter()
                .collect();
            concrete.findings = findings
                .iter()
                .filter(|finding| {
                    finding.rule_id.as_deref() == Some(id)
                        && finding.kind == crate::wcag::Outcome::Fail
                })
                .count();
            if !config.rule_filter.should_run(id) {
                concrete.not_run = Some(crate::wcag::NotRun::Disabled);
            }
            wcag_results.fold_outcome(concrete);
        }
        // The executor record describes execution. Concrete IDs above own
        // the finding counts, so an aggregate ID cannot lose or double them.
        outcome.findings = findings
            .iter()
            .filter(|finding| {
                finding.rule_id.as_deref() == Some(rule.rule_id)
                    && finding.kind == crate::wcag::Outcome::Fail
            })
            .count();
        wcag_results.fold_outcome(outcome);
        wcag_results.extend_findings(findings);
    }

    enrich_violations_with_page(page, &mut wcag_results.violations, &snapshot.ax_tree).await;

    if config.capture_element_evidence {
        crate::accessibility::capture_element_evidence(
            page,
            &mut wcag_results.violations,
            &snapshot.ax_tree,
            viewport_label,
            evidence_budget,
        )
        .await;
    }

    // The contrast rules once more under `prefers-color-scheme: dark`, when
    // the page declares a dark scheme (#917). After the evidence capture, so
    // no crop shows the light render next to a dark-scheme finding.
    crate::audit::dark_scheme::extend_with_dark_scheme(
        page,
        &snapshot.ax_tree,
        config,
        viewport_label,
        exclusion,
        &mut wcag_results,
        &mut excluded,
    )
    .await;

    move_demoted_violations_to_warnings(&mut wcag_results);
    // One failed check, one incomplete: an executor and its concrete rules
    // are the same check (#778).
    wcag_results.incomplete = crate::wcag::expectation::count_checks(
        &wcag_results.rule_outcomes,
        crate::wcag::rule_run_errored,
    );
    (wcag_results, excluded, frames, visual)
}

pub(super) fn page_rule_outcome(
    rule_id: &str,
    criterion: Option<&str>,
    viewport: &str,
    findings: Vec<Violation>,
) -> (crate::wcag::RuleRun, Vec<Violation>) {
    let technical_failure = findings
        .iter()
        .find_map(crate::wcag::technical_failure_reason)
        .map(str::to_string);
    let visible_findings: Vec<Violation> = findings
        .into_iter()
        .filter(|finding| crate::wcag::technical_failure_reason(finding).is_none())
        .collect();

    let violation_count = visible_findings
        .iter()
        .filter(|finding| finding.kind == crate::wcag::Outcome::Fail)
        .count();

    // Ein technischer Fehlschlag heisst: die Regel lief nicht zu Ende. Sonst
    // lief sie -- ob sie Fail, Review oder Untested lieferte, steht am Befund
    // und wird hier nicht noch einmal ausgesagt.
    let mut run = match technical_failure {
        Some(reason) => {
            crate::wcag::RuleRun::not_run(rule_id, crate::wcag::NotRun::Errored).with_reason(reason)
        }
        None => crate::wcag::RuleRun::ran(rule_id, violation_count),
    }
    .in_viewport(viewport);
    if let Some(criterion) = criterion {
        run = run.with_wcag([criterion]);
    }

    (run, visible_findings)
}

/// After enrichment, violations whose kind was demoted to Warning (e.g.
/// because no DOM element could be located) must be moved to the warnings
/// Vec so they don't inflate violation counts or affect scoring.
fn move_demoted_violations_to_warnings(results: &mut WcagResults) {
    let (kept, demoted): (Vec<_>, Vec<_>) = results
        .violations
        .drain(..)
        .partition(|v| v.kind == crate::wcag::types::Outcome::Fail);
    results.violations = kept;
    results.warnings.extend(demoted);
}
