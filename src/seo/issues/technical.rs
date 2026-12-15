//! Technical-SEO section of the SEO issue collector (`seo.technical.issues`).

use fluent_bundle::FluentValue;

use crate::seo::issue::{num, txt, SeoIssue};
use crate::seo::technical::{AmpAnalysis, FormSecurityAnalysis, PwaAnalysis, TechnicalSeo};
use crate::seo::{canonical, hreflang};
use crate::taxonomy::Severity;

/// Add the technical issue `issue_type`: its message is `key` of
/// `locales/{en,de}/seo-issues.ftl` with `args`.
fn push_issue(
    issues: &mut Vec<SeoIssue>,
    issue_type: &str,
    severity: Severity,
    key: &str,
    args: &[(&str, FluentValue)],
    en: bool,
) {
    issues.push(SeoIssue::localized(issue_type, severity, key, args, en));
}

/// The technical-SEO issues in the requested language. It decides which
/// issues exist, their severity and the arguments of their `seo-technical-*`
/// messages.
pub(in crate::seo) fn collect(t: &TechnicalSeo, en: bool) -> Vec<SeoIssue> {
    let mut issues = Vec::new();

    if !t.https {
        push_issue(
            &mut issues,
            "no_https",
            Severity::High,
            "seo-technical-no-https",
            &[],
            en,
        );
    }

    if t.canonical_url.is_none() {
        issues.push(canonical::missing_issue(en));
    }

    if t.lang.is_none() {
        push_issue(
            &mut issues,
            "no_lang",
            Severity::Medium,
            "seo-technical-no-lang",
            &[],
            en,
        );
    }

    if t.word_count < 300 {
        push_issue(
            &mut issues,
            "thin_content",
            Severity::Medium,
            "seo-technical-thin-content",
            &[("words", num(t.word_count as usize))],
            en,
        );
    }

    if t.internal_links == 0 {
        push_issue(
            &mut issues,
            "no_internal_links",
            Severity::Medium,
            "seo-technical-no-internal-links",
            &[],
            en,
        );
    }

    if !t.google_fonts_sources.is_empty() {
        push_issue(
            &mut issues,
            "remote_google_fonts",
            Severity::Low,
            "seo-technical-remote-google-fonts",
            &[],
            en,
        );
    }

    if let Some(ref robots) = t.robots_meta {
        if robots.to_lowercase().contains("noindex") {
            push_issue(
                &mut issues,
                "noindex",
                Severity::High,
                "seo-technical-noindex",
                &[],
                en,
            );
        }
    }

    issues.extend(hreflang::issues(t, en));

    if t.internal_links_with_query_params > 0 {
        push_issue(
            &mut issues,
            "internal_links_with_query_params",
            Severity::Low,
            "seo-technical-internal-links-with-query-params",
            &[("count", num(t.internal_links_with_query_params as usize))],
            en,
        );
    }

    collect_pagination_issues(
        t.pagination_detected,
        t.pagination_prev.as_deref(),
        t.pagination_next.as_deref(),
        t.www_redirect.as_ref().map(|c| c.primary.as_str()),
        en,
        &mut issues,
    );

    if !t.broken_links.is_empty() {
        let list = t
            .broken_links
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        push_issue(
            &mut issues,
            "broken_internal_links",
            Severity::High,
            "seo-technical-broken-internal-links",
            &[("count", num(t.broken_links.len())), ("list", txt(&list))],
            en,
        );
    }

    if !t.mixed_content.is_empty() {
        let blockable_count = t
            .mixed_content
            .iter()
            .filter(|resource| resource.blockable)
            .count();
        let samples = t
            .mixed_content
            .iter()
            .take(3)
            .map(|resource| resource.url.clone())
            .collect::<Vec<_>>()
            .join("; ");
        push_issue(
            &mut issues,
            "mixed_content",
            if blockable_count > 0 {
                Severity::High
            } else {
                Severity::Medium
            },
            "seo-technical-mixed-content",
            &[
                ("count", num(t.mixed_content.len())),
                ("blockable", num(blockable_count)),
                ("samples", txt(&samples)),
            ],
            en,
        );
    }

    if t.og_image_missing_alt {
        push_issue(
            &mut issues,
            "og_image_missing_alt",
            Severity::Low,
            "seo-technical-og-image-missing-alt",
            &[],
            en,
        );
    }

    if t.twitter_image_missing_alt {
        push_issue(
            &mut issues,
            "twitter_image_missing_alt",
            Severity::Low,
            "seo-technical-twitter-image-missing-alt",
            &[],
            en,
        );
    }

    collect_pwa_issues(&t.pwa, en, &mut issues);
    collect_amp_issues(&t.amp, en, &mut issues);
    collect_form_security_issues(&t.form_security, en, &mut issues);

    if let Some(ref unanswered) = t.www_alternate_unanswered {
        push_issue(
            &mut issues,
            "www_alternate_unanswered",
            Severity::Medium,
            "seo-technical-www-alternate-unanswered",
            &[
                ("primary", txt(&unanswered.primary)),
                ("alternative", txt(&unanswered.alternative)),
            ],
            en,
        );
    }

    if let Some(ref check) = t.www_redirect {
        if !check.redirects_to_primary && check.alternative_status != 200 {
            push_issue(
                &mut issues,
                "www_no_redirect",
                Severity::Medium,
                "seo-technical-www-no-redirect-status",
                &[
                    ("primary", txt(&check.primary)),
                    ("alternative", txt(&check.alternative)),
                    ("status", num(check.alternative_status)),
                ],
                en,
            );
        } else if !check.redirects_to_primary {
            let canonical_note = canonical::www_note_key(check.canonical_matches_primary);
            push_issue(
                &mut issues,
                "www_no_redirect",
                Severity::Medium,
                "seo-technical-www-no-redirect",
                &[
                    ("primary", txt(&check.primary)),
                    ("alternative", txt(&check.alternative)),
                    ("note", txt(&crate::i18n::text(canonical_note, en))),
                ],
                en,
            );
        }
        if let Some(false) = check.canonical_matches_primary {
            issues.push(canonical::domain_mismatch_issue(&check.primary, en));
        }
    }

    issues
}

pub(in crate::seo) fn collect_pwa_issues(pwa: &PwaAnalysis, en: bool, issues: &mut Vec<SeoIssue>) {
    if pwa.manifest_url.is_none() {
        push_issue(
            issues,
            "pwa_missing_manifest",
            Severity::Low,
            "seo-technical-pwa-missing-manifest",
            &[],
            en,
        );
        return;
    }

    if pwa.manifest_valid == Some(false) {
        push_issue(
            issues,
            "pwa_invalid_manifest",
            Severity::Medium,
            "seo-technical-pwa-invalid-manifest",
            &[],
            en,
        );
    }

    // Deliberately no "missing service worker" issue: a web app manifest is
    // routinely shipped for icons and theme color alone, so its presence does
    // not establish that the site intends to be an installable, offline-capable
    // PWA. `PwaAnalysis.service_worker_*` stays in the JSON as information.
}

pub(in crate::seo) fn collect_amp_issues(amp: &AmpAnalysis, en: bool, issues: &mut Vec<SeoIssue>) {
    if !amp.detected || amp.issues.is_empty() {
        return;
    }

    for issue in &amp.issues {
        let (key, severity) = match issue.as_str() {
            "missing_html_amp_attribute" => (
                "seo-technical-amp-missing-html-amp-attribute",
                Severity::Medium,
            ),
            "missing_canonical" => ("seo-technical-amp-missing-canonical", Severity::Medium),
            "missing_amp_runtime" => ("seo-technical-amp-missing-amp-runtime", Severity::Medium),
            "missing_amp_boilerplate" => {
                ("seo-technical-amp-missing-amp-boilerplate", Severity::Low)
            }
            "custom_script_not_allowed" => (
                "seo-technical-amp-custom-script-not-allowed",
                Severity::Medium,
            ),
            _ => continue,
        };

        push_issue(issues, &format!("amp_{issue}"), severity, key, &[], en);
    }
}

pub(in crate::seo) fn collect_form_security_issues(
    form_security: &FormSecurityAnalysis,
    en: bool,
    issues: &mut Vec<SeoIssue>,
) {
    if form_security.insecure_transport_forms > 0 {
        push_issue(
            issues,
            "form_insecure_transport",
            Severity::High,
            "seo-technical-form-insecure-transport",
            &[(
                "count",
                num(form_security.insecure_transport_forms as usize),
            )],
            en,
        );
    }

    if form_security.get_sensitive_forms > 0 {
        push_issue(
            issues,
            "form_sensitive_get",
            Severity::High,
            "seo-technical-form-sensitive-get",
            &[("count", num(form_security.get_sensitive_forms as usize))],
            en,
        );
    }

    if form_security.password_autocomplete_issues > 0 {
        push_issue(
            issues,
            "form_password_autocomplete",
            Severity::Medium,
            "seo-technical-form-password-autocomplete",
            &[(
                "count",
                num(form_security.password_autocomplete_issues as usize),
            )],
            en,
        );
    }
}

pub(in crate::seo) fn collect_pagination_issues(
    pagination_detected: bool,
    prev: Option<&str>,
    next: Option<&str>,
    url: Option<&str>,
    en: bool,
    issues: &mut Vec<SeoIssue>,
) {
    if !pagination_detected {
        return;
    }

    // Deliberately no "missing rel=prev/next" issue: Google dropped the pair
    // as an indexing signal in 2019, so reporting its absence as an SEO problem
    // is misleading. The checks below stay — they only fire when rel links are
    // actually present and wrong, which is broken markup either way.
    if prev.is_none() && next.is_none() {
        return;
    }

    if let Some(url) = url {
        if prev.is_some_and(|href| same_url(href, url))
            || next.is_some_and(|href| same_url(href, url))
        {
            push_issue(
                issues,
                "pagination_self_referential_rel_link",
                Severity::Low,
                "seo-technical-pagination-self-referential-rel-link",
                &[],
                en,
            );
        }
    }

    if let (Some(prev), Some(next)) = (prev, next) {
        if same_url(prev, next) {
            push_issue(
                issues,
                "pagination_duplicate_prev_next",
                Severity::Low,
                "seo-technical-pagination-duplicate-prev-next",
                &[],
                en,
            );
        }
    }
}

fn same_url(a: &str, b: &str) -> bool {
    let normalize = |input: &str| {
        url::Url::parse(input)
            .map(|mut parsed| {
                parsed.set_fragment(None);
                parsed.to_string().trim_end_matches('/').to_string()
            })
            .unwrap_or_else(|_| input.trim_end_matches('/').to_string())
    };
    normalize(a) == normalize(b)
}
