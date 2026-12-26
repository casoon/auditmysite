use std::collections::HashSet;

use fluent_bundle::FluentValue;

use crate::i18n::I18n;

use super::navigator::{
    FormControlQuality, HeadingQuality, LandmarkQuality, LinkQuality, NavigationViews,
};
use super::types::{ReadingItem, SrAuditIssue};

/// How many consecutive announced items (see [`carries_announced_content`]) may
/// pass without a landmark, heading or focus target before the stretch is worth
/// reporting. Counted in real announcements, not in AX nodes.
const ANNOUNCEMENT_DESERT_THRESHOLD: usize = 15;
const TAB_STOP_WARNING_THRESHOLD: usize = 50;

/// Analyzes the reading sequence for screen-reader issues.
///
/// Two locales are threaded independently (#406):
/// - `detect_locale` drives *which* issues are produced — it loads the
///   page-language stopword list used to spot generic link/button names.
///   Using the run/output language here would silently stop detecting
///   generic names like "Hier" on German pages.
/// - `message_en` only controls the *language* of the produced messages.
pub fn analyze_reading_sequence(
    items: &[ReadingItem],
    views: &NavigationViews,
    detect_locale: &str,
    message_en: bool,
    has_disclosure_menu_pattern: bool,
) -> Vec<SrAuditIssue> {
    let stopwords = localized_stopwords(detect_locale);
    let en = message_en;
    let mut issues = Vec::new();

    detect_non_descriptive_interactive_names(items, &stopwords, en, &mut issues);
    detect_duplicated_accessible_name(items, &stopwords, en, &mut issues);
    detect_icon_font_contamination(items, en, &mut issues);
    detect_duplicate_link_texts(views, en, &mut issues);
    detect_announcement_deserts(items, en, &mut issues);
    detect_skipped_heading_levels(views, en, &mut issues);
    detect_heading_order_issues(views, en, &mut issues);
    detect_missing_required_landmarks(items, views, has_disclosure_menu_pattern, en, &mut issues);
    detect_unlabeled_duplicate_landmarks(views, en, &mut issues);
    detect_tab_stop_count(items, en, &mut issues);
    detect_empty_interactive_elements(items, en, &mut issues);
    detect_empty_form_labels(views, en, &mut issues);

    // Sanitize node references: drop empty strings (failed lookups, #480) and
    // synthetic negative AX node IDs (#481), which cannot be cross-referenced to
    // a real DOM node. Leaves a valid empty array when nothing real remains.
    for issue in &mut issues {
        issue.affected_node_ids.retain(|id| is_real_node_id(id));
    }

    issues
}

/// A node ID is reportable only when it can be resolved to a real DOM/AX node.
/// Empty strings come from failed lookups; Chrome emits negative AX node IDs for
/// synthetic nodes that have no backing DOM element.
fn is_real_node_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && !id.starts_with('-')
}

/// A message of `a11y-analysis.ftl` with text arguments, in the message
/// language (`en`) — never the detection language.
fn sr_text(key: &str, args: &[(&str, String)], en: bool) -> String {
    let args: Vec<(&str, FluentValue<'_>)> = args
        .iter()
        .map(|(name, value)| (*name, FluentValue::from(value.clone())))
        .collect();
    crate::i18n::text_args(key, &args, en)
}

fn localized_stopwords(locale: &str) -> HashSet<String> {
    I18n::new(locale)
        .or_else(|_| I18n::new("de"))
        .map(|i18n| {
            i18n.t("linktext-generic-stopwords")
                .split(',')
                .map(normalize_text)
                .filter(|word| !word.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Ambiguous "continuation" words — a wizard's "Weiter" (Next), an article
/// teaser's "Weiterlesen"/"Read more", a row's "Details" expander — are
/// often perfectly clear in the surrounding context they normally appear in,
/// but that context isn't visible to this flat, already-linearized item
/// list. Downgraded to
/// "low" rather than suppressed, since the checker still can't verify
/// context either way. Words that only describe the click mechanism itself
/// ("hier klicken"/"click here", "hier"/"here", "klicken"/"click", "link")
/// carry no meaning in any context and stay at the higher severity.
const AMBIGUOUS_CONTINUATION_WORDS: &[&str] = &[
    "weiter",
    "mehr",
    "more",
    "details",
    "mehr erfahren",
    "learn more",
    "weiterlesen",
    "read more",
    "view",
    "see more",
    "find out more",
    "discover",
];

fn detect_non_descriptive_interactive_names(
    items: &[ReadingItem],
    stopwords: &HashSet<String>,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    for item in items.iter().filter(|item| {
        matches!(item.role.as_deref(), Some("button" | "link")) && !is_empty_name(&item.name)
    }) {
        let name = item.name.as_deref().unwrap_or_default();
        let normalized = normalize_text(name);
        if stopwords.contains(&normalized) || is_placeholder_name(item, &normalized) {
            let severity = if AMBIGUOUS_CONTINUATION_WORDS.contains(&normalized.as_str()) {
                "low"
            } else {
                "medium"
            };
            issues.push(SrAuditIssue {
                review: true,
                wcag_criterion: Some("2.4.4".into()),
                severity: severity.into(),
                affected_node_ids: vec![item.node_id.clone()],
                message: sr_text(
                    "a11y-analysis-sr-non-descriptive",
                    &[("name", name.to_string())],
                    en,
                ),
            });
        }
    }
}

/// Detects an accessible name whose words split exactly into two identical
/// halves back-to-back, e.g. "Kontakt Kontakt" or "AGB AGB" (confirmed live
/// on a shop site, 2026-09-04: a screen reader announces such
/// names twice in a row, which reads as a glitch rather than a real repeated
/// word). This operates on the already-resolved AXTree `name` -- not on the
/// DOM's `aria-label`/visible-text pair -- so it only fires when the *final*
/// accessible name actually contains the duplication (e.g. produced by
/// name-from-content concatenating a labelled icon's name with adjacent
/// visible text). An `aria-label` that simply repeats the visible text (e.g.
/// `aria-label="Kontakt"` on `<a>Kontakt</a>`) never reaches this check: per
/// the accessible-name computation, `aria-label` replaces content text
/// rather than concatenating with it, so the resolved name is "Kontakt"
/// once, not twice.
///
/// Two guardrails avoid flagging harmless repetition: the repeated phrase
/// must be at least 2 characters (excludes single icon glyphs, already
/// covered by `detect_icon_font_contamination`), and it must not be a
/// generic stopword (reuses the same localized `linktext-generic-stopwords`
/// list as `detect_non_descriptive_interactive_names` -- a doubled generic
/// word like "Mehr Mehr" is already covered by that check and is a weaker,
/// less actionable signal than a doubled real word).
fn detect_duplicated_accessible_name(
    items: &[ReadingItem],
    stopwords: &HashSet<String>,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    for item in items.iter().filter(|item| {
        matches!(item.role.as_deref(), Some("button" | "link")) && !is_empty_name(&item.name)
    }) {
        let name = item.name.as_deref().unwrap_or_default();
        let Some(half) = duplicated_half(name) else {
            continue;
        };
        let normalized_half = normalize_text(&half);
        if normalized_half.chars().count() < 2 || stopwords.contains(&normalized_half) {
            continue;
        }
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("2.4.4".into()),
            severity: "medium".into(),
            affected_node_ids: vec![item.node_id.clone()],
            message: sr_text(
                "a11y-analysis-sr-duplicated-name",
                &[("name", name.to_string()), ("half", half)],
                en,
            ),
        });
    }
}

/// Returns the repeated phrase when `name`'s whitespace-separated words split
/// into two identical (case-insensitive) halves back-to-back, e.g.
/// "Kontakt Kontakt" -> `Some("Kontakt")`. `None` for an odd word count or
/// fewer than 2 words, or when the two halves differ.
fn duplicated_half(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() < 2 || !words.len().is_multiple_of(2) {
        return None;
    }
    let mid = words.len() / 2;
    let (first, second) = words.split_at(mid);
    let is_duplicate = first
        .iter()
        .zip(second.iter())
        .all(|(a, b)| a.to_lowercase() == b.to_lowercase());
    is_duplicate.then(|| first.join(" "))
}

fn detect_duplicate_link_texts(views: &NavigationViews, en: bool, issues: &mut Vec<SrAuditIssue>) {
    for link in views.links.iter().filter(|link| link.count > 1) {
        let quality = match link.quality {
            LinkQuality::Empty => crate::i18n::text("a11y-analysis-sr-link-empty", en),
            LinkQuality::NonDescriptive | LinkQuality::ContextDependent => {
                crate::i18n::text("a11y-analysis-sr-link-context-dependent", en)
            }
            LinkQuality::Good => continue,
        };
        issues.push(SrAuditIssue {
            review: link.quality != LinkQuality::Empty,
            wcag_criterion: Some("2.4.4".into()),
            severity: "low".into(),
            affected_node_ids: link.node_ids.clone(),
            message: sr_text(
                "a11y-analysis-sr-duplicate-links",
                &[("quality", quality), ("count", link.count.to_string())],
                en,
            ),
        });
    }
}

fn detect_announcement_deserts(items: &[ReadingItem], en: bool, issues: &mut Vec<SrAuditIssue>) {
    let mut segment_start = 0usize;
    let mut count = 0usize;
    let mut node_ids = Vec::new();
    // Items deeper than this belong to the element that hides its content.
    let mut hidden_below: Option<usize> = None;

    for item in items {
        if hidden_below.is_some_and(|depth| item.depth > depth) {
            continue;
        }
        hidden_below = hides_its_content(item).then_some(item.depth);
        if is_orientation_item(item) || is_data_table(item) {
            if count > ANNOUNCEMENT_DESERT_THRESHOLD {
                push_desert_issue(segment_start, count, &node_ids, en, issues);
            }
            segment_start = item.seq + 1;
            count = 0;
            node_ids.clear();
        } else if carries_announced_content(item) {
            count += 1;
            node_ids.push(item.node_id.clone());
        }
    }

    if count > ANNOUNCEMENT_DESERT_THRESHOLD {
        push_desert_issue(segment_start, count, &node_ids, en, issues);
    }
}

/// Whether a reading item is something a screen reader actually voices, as
/// opposed to a structural wrapper that only exists to hold children.
///
/// The reading order contains both. A `paragraph`, `figure`, `Figcaption`,
/// `list`, `group` or `generic` node carries no text of its own -- its content
/// lives in the `StaticText` children that follow it -- so counting the wrapper
/// *and* its text counts the same announcement two or three times over.
///
/// This matters only for the announcement-desert distance measure, which asks
/// "how much does a user hear before the next orientation point". Counting
/// wrappers made that distance a function of markup nesting rather than of
/// content: on a public-sector site (2026-09-17) a news teaser card of four
/// announced items -- headline, date, teaser text, image credit -- was reported
/// as a 23-entry desert. Name/value presence is the role-agnostic test for
/// "has something to say", so a wrapper with an author-supplied name (an
/// `aria-label`led `group`, say) still counts.
fn carries_announced_content(item: &ReadingItem) -> bool {
    !is_empty_name(&item.name) || !is_empty_name(&item.value)
}

fn push_desert_issue(
    segment_start: usize,
    count: usize,
    node_ids: &[String],
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    issues.push(SrAuditIssue {
        review: false,
        // Heuristic structural finding (long region without orientation point).
        // Mapped to 1.3.6 (Identify Purpose) for a self-documenting criterion,
        // consistent with the missing-landmark issues. 1.3.6 is intentionally not
        // in the BFSG Level-A/AA list, so it does not create a BFSG violation.
        wcag_criterion: Some("1.3.6".into()),
        severity: "low".into(),
        affected_node_ids: node_ids.to_vec(),
        message: sr_text(
            "a11y-analysis-sr-desert",
            &[
                ("start", segment_start.to_string()),
                ("entries", count.to_string()),
            ],
            en,
        ),
    });
}

fn detect_skipped_heading_levels(
    views: &NavigationViews,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    for heading in views
        .headings
        .iter()
        .filter(|heading| heading.quality == HeadingQuality::SkippedLevel)
    {
        // Heading level as "h6" (or "an unknown level" if the AX tree didn't
        // expose one) -- `heading.level` is `Option<u8>`, so this must not be
        // formatted with `{:?}`. That previously leaked "Some(6)" verbatim
        // into the message (confirmed live in a shop site
        // report, 2026-08-31).
        let level = heading
            .level
            .map(|l| format!("h{l}"))
            .unwrap_or_else(|| crate::i18n::text("a11y-analysis-sr-heading-level-unknown", en));
        issues.push(SrAuditIssue {
            review: true,
            // WCAG 2.4.6 (Headings and Labels) is about whether heading TEXT
            // is descriptive, not heading nesting order -- confirmed against
            // the W3C Understanding doc. The shared rule for the identical
            // check, `headings/skip-level` from `a11y-rules`, is tagged 1.3.1
            // (Info and Relationships) in `SHARED_RULES`, src/wcag/shared.rs;
            // mirrored here for consistency instead of a separate, incorrect
            // 2.4.6 citation.
            wcag_criterion: Some("1.3.1".into()),
            severity: "medium".into(),
            affected_node_ids: vec![heading.node_id.clone()],
            message: sr_text(
                "a11y-analysis-sr-heading-skipped",
                &[("level", level), ("seq", heading.seq.to_string())],
                en,
            ),
        });
    }
}

fn detect_unlabeled_duplicate_landmarks(
    views: &NavigationViews,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    let affected: Vec<String> = views
        .landmarks
        .iter()
        .filter(|landmark| landmark.quality == LandmarkQuality::UnlabeledDuplicate)
        .map(|landmark| landmark.node_id.clone())
        .collect();

    if affected.len() > 1 {
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("1.3.1".into()),
            severity: "medium".into(),
            affected_node_ids: affected,
            message: crate::i18n::text("a11y-analysis-sr-landmarks-unlabeled-duplicate", en),
        });
    }

    for landmark in views
        .landmarks
        .iter()
        .filter(|landmark| landmark.quality == LandmarkQuality::MissingMain)
    {
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("1.3.1".into()),
            severity: "medium".into(),
            affected_node_ids: vec![landmark.node_id.clone()],
            message: crate::i18n::text("a11y-analysis-sr-landmark-main-missing", en),
        });
    }
}

/// Reports a missing banner/navigation/contentinfo landmark only when the
/// captured accessibility tree shows content such a landmark would hold. The
/// reading sequence is flat (no nesting depth), so "outside the landmarks" is
/// judged by position: content before the first landmark can hold a banner,
/// links before the first main can hold a navigation, text after the last
/// landmark (unless that is main, whose own content cannot be told apart) can
/// hold a contentinfo.
fn detect_missing_required_landmarks(
    items: &[ReadingItem],
    views: &NavigationViews,
    has_disclosure_menu_pattern: bool,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    const REQUIRED: &[(&str, &str)] = &[
        ("banner", "a11y-analysis-sr-landmark-missing-banner"),
        ("navigation", "a11y-analysis-sr-landmark-missing-navigation"),
        (
            "contentinfo",
            "a11y-analysis-sr-landmark-missing-contentinfo",
        ),
    ];

    let landmarks: Vec<_> = views
        .landmarks
        .iter()
        .filter(|l| l.quality != LandmarkQuality::MissingMain)
        .collect();
    let first_landmark = landmarks.iter().map(|l| l.seq).min();
    let last_landmark = landmarks.iter().max_by_key(|l| l.seq);
    let first_main = landmarks
        .iter()
        .filter(|l| l.role == "main")
        .map(|l| l.seq)
        .min();
    let has_name = |item: &ReadingItem| item.name.as_deref().is_some_and(|n| !n.trim().is_empty());

    for (role, key) in REQUIRED {
        if landmarks.iter().any(|l| l.role == *role) {
            continue;
        }
        // A recognized disclosure/hamburger-menu trigger means the nav is
        // most likely just collapsed at capture time, not truly absent —
        // the static AXTree doesn't reflect the post-toggle DOM (#504).
        if *role == "navigation" && has_disclosure_menu_pattern {
            issues.push(SrAuditIssue {
                review: false,
                wcag_criterion: Some("1.3.6".into()),
                severity: "low".into(),
                affected_node_ids: vec![],
                message: navigation_behind_disclosure_message(en),
            });
            continue;
        }
        let observed = match *role {
            "banner" => items.iter().any(|item| {
                first_landmark.is_none_or(|first| item.seq < first)
                    && has_name(item)
                    && matches!(
                        item.role.as_deref(),
                        Some("link" | "button" | "heading" | "img" | "image" | "StaticText")
                    )
            }),
            "navigation" => items.iter().any(|item| {
                item.role.as_deref() == Some("link")
                    && first_main.is_none_or(|main| item.seq < main)
            }),
            _ => last_landmark.is_some_and(|last| {
                last.role != "main"
                    && items.iter().any(|item| {
                        item.seq > last.seq
                            && has_name(item)
                            && matches!(item.role.as_deref(), Some("StaticText" | "heading"))
                    })
            }),
        };
        if observed {
            issues.push(SrAuditIssue {
                review: false,
                wcag_criterion: Some("1.3.6".into()),
                severity: "medium".into(),
                affected_node_ids: vec![],
                message: crate::i18n::text(key, en),
            });
        }
    }
}

fn navigation_behind_disclosure_message(en: bool) -> String {
    crate::i18n::text("a11y-analysis-sr-navigation-behind-disclosure", en)
}

fn detect_icon_font_contamination(items: &[ReadingItem], en: bool, issues: &mut Vec<SrAuditIssue>) {
    let affected: Vec<String> = items
        .iter()
        .filter(|item| {
            matches!(item.role.as_deref(), Some("button" | "link"))
                && item.name.as_deref().is_some_and(contains_pua)
        })
        .map(|item| item.node_id.clone())
        .collect();

    if !affected.is_empty() {
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("2.4.4".into()),
            severity: "medium".into(),
            affected_node_ids: affected,
            message: crate::i18n::text("a11y-analysis-sr-icon-font", en),
        });
    }
}

fn contains_pua(text: &str) -> bool {
    text.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c))
}

#[cfg(test)]
pub(super) fn detect_heading_order_issues_for_test(
    views: &NavigationViews,
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    detect_heading_order_issues(views, en, issues);
}

fn detect_heading_order_issues(views: &NavigationViews, en: bool, issues: &mut Vec<SrAuditIssue>) {
    use super::navigator::{heading_order_problems, HeadingOrderProblem};
    for problem in heading_order_problems(&views.headings) {
        let heading = problem.heading();
        let message = match problem {
            HeadingOrderProblem::FirstNotH1(_) => sr_text(
                "a11y-analysis-sr-heading-first-not-h1",
                &[
                    ("level", heading.level.unwrap_or(0).to_string()),
                    ("seq", heading.seq.to_string()),
                ],
                en,
            ),
            HeadingOrderProblem::H1AfterSubheading(_) => sr_text(
                "a11y-analysis-sr-heading-h1-late",
                &[("seq", heading.seq.to_string())],
                en,
            ),
        };
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("1.3.1".into()),
            severity: "medium".into(),
            affected_node_ids: vec![heading.node_id.clone()],
            message,
        });
    }
}

fn detect_tab_stop_count(items: &[ReadingItem], en: bool, issues: &mut Vec<SrAuditIssue>) {
    let tab_stop_count = items.iter().filter(|item| item.tab_stop).count();
    // Shared keyword list with `patterns::skip_link` (#513: this check used
    // to keep its own narrower copy that missed common, entirely idiomatic
    // phrasings like "Zum Inhalt springen" — no "skip"/"überspring" substring,
    // but a real, working skip link).
    let has_skip_link = items.iter().any(|item| {
        item.role.as_deref() == Some("link")
            && item
                .name
                .as_deref()
                .is_some_and(crate::patterns::skip_link::is_skip_link_text)
    });

    if tab_stop_count > TAB_STOP_WARNING_THRESHOLD && !has_skip_link {
        issues.push(SrAuditIssue {
            review: true,
            wcag_criterion: Some("2.4.1".into()),
            severity: "medium".into(),
            affected_node_ids: items
                .iter()
                .filter(|item| item.tab_stop)
                .map(|item| item.node_id.clone())
                .collect(),
            message: sr_text(
                "a11y-analysis-sr-tab-stops",
                &[("count", tab_stop_count.to_string())],
                en,
            ),
        });
    }
}

fn detect_empty_interactive_elements(
    items: &[ReadingItem],
    en: bool,
    issues: &mut Vec<SrAuditIssue>,
) {
    let affected: Vec<String> = items
        .iter()
        .filter(|item| {
            matches!(item.role.as_deref(), Some("button" | "link")) && is_empty_name(&item.name)
        })
        .map(|item| item.node_id.clone())
        .collect();

    if !affected.is_empty() {
        issues.push(SrAuditIssue {
            review: false,
            wcag_criterion: Some("4.1.2".into()),
            severity: "high".into(),
            affected_node_ids: affected,
            message: crate::i18n::text("a11y-analysis-sr-empty-interactive", en),
        });
    }
}

fn detect_empty_form_labels(views: &NavigationViews, en: bool, issues: &mut Vec<SrAuditIssue>) {
    let affected: Vec<String> = views
        .form_controls
        .iter()
        .filter(|control| control.quality == FormControlQuality::EmptyLabel)
        .map(|control| control.node_id.clone())
        .collect();

    if !affected.is_empty() {
        issues.push(SrAuditIssue {
            review: false,
            wcag_criterion: Some("3.3.2".into()),
            severity: "high".into(),
            affected_node_ids: affected,
            message: crate::i18n::text("a11y-analysis-sr-empty-form-labels", en),
        });
    }
}

fn is_orientation_item(item: &ReadingItem) -> bool {
    item.tab_stop
        || matches!(
            item.role.as_deref(),
            Some(
                "heading"
                    | "banner"
                    | "navigation"
                    | "main"
                    | "contentinfo"
                    | "complementary"
                    | "search"
                    | "region"
                    | "form"
            )
        )
}

/// Whether the name names the graphic instead of the action. "x" does so only
/// on a button, where it is a close symbol; as a link it is a letter, in an A–Z
/// index for example (#1414).
fn is_placeholder_name(item: &ReadingItem, normalized: &str) -> bool {
    match normalized {
        "x" => item.role.as_deref() == Some("button"),
        "icon" | "bild" | "image" => true,
        _ => false,
    }
}

/// Whether what lies inside the item is no content of its own on the way to
/// the next orientation point: the children of an image and of the other roles
/// with presentational children (WAI-ARIA 1.2), and the cells of a data table,
/// which is entered, left and read by its own commands (#1416).
fn hides_its_content(item: &ReadingItem) -> bool {
    is_data_table(item)
        || matches!(
            item.role.as_deref(),
            Some(
                "img"
                    | "image"
                    | "button"
                    | "checkbox"
                    | "menuitemcheckbox"
                    | "menuitemradio"
                    | "meter"
                    | "option"
                    | "progressbar"
                    | "radio"
                    | "scrollbar"
                    | "separator"
                    | "slider"
                    | "switch"
                    | "tab"
            )
        )
}

/// Chrome gives a table it takes for layout the role `LayoutTable`.
fn is_data_table(item: &ReadingItem) -> bool {
    matches!(item.role.as_deref(), Some("table" | "grid" | "treegrid"))
}

fn is_empty_name(name: &Option<String>) -> bool {
    name.as_deref().is_none_or(|name| name.trim().is_empty())
}

fn normalize_text(text: &str) -> String {
    text.trim().to_lowercase()
}

pub fn name_quality_score(items: &[ReadingItem], detect_locale: &str) -> u32 {
    let stopwords = localized_stopwords(detect_locale);
    let interactive: Vec<_> = items
        .iter()
        .filter(|item| item.tab_stop || matches!(item.role.as_deref(), Some("button" | "link")))
        .collect();
    if interactive.is_empty() {
        return 100;
    }

    let good = interactive
        .iter()
        .filter(|item| {
            let Some(name) = item
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
            else {
                return false;
            };
            let normalized = normalize_text(name);
            !stopwords.contains(&normalized) && !is_placeholder_name(item, &normalized)
        })
        .count();

    ((good as f64 / interactive.len() as f64) * 100.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::{analyze_reading_sequence, name_quality_score};
    use crate::screen_reader::{navigation_views, ReadingItem};

    fn item(
        seq: usize,
        role: &str,
        name: Option<&str>,
        tab_stop: bool,
        states: Vec<&str>,
    ) -> ReadingItem {
        ReadingItem {
            seq,
            role: Some(role.to_string()),
            name: name.map(String::from),
            description: None,
            value: None,
            states: states.into_iter().map(String::from).collect(),
            tab_stop,
            depth: 0,
            node_id: format!("node-{seq}"),
        }
    }

    #[test]
    fn announcement_desert_ignores_structural_wrappers() {
        // A news teaser card as Chrome exposes it: a handful of announced texts
        // wrapped in figure/paragraph/group/generic containers that carry no
        // text of their own. Counting the wrappers turned four announcements
        // into a 23-entry "desert" on a public-sector site (2026-09-17).
        let mut items = vec![
            item(0, "heading", Some("News"), false, vec!["level=2"]),
            item(
                1,
                "StaticText",
                Some("Finanzminister begrusst Studierende"),
                false,
                vec![],
            ),
            item(2, "time", None, false, vec![]),
            item(3, "StaticText", Some("14.09.2026"), false, vec![]),
            item(
                4,
                "StaticText",
                Some("In Beispielstadt haben 100 Menschen"),
                false,
                vec![],
            ),
        ];
        // 20 empty structural wrappers -- far past the threshold if counted.
        for seq in 5..25 {
            let role = ["figure", "generic", "paragraph", "group"][seq % 4];
            items.push(item(seq, role, None, false, vec![]));
        }
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", true, false);

        assert!(
            !issues
                .iter()
                .any(|issue| issue.message.contains("Long section")),
            "empty wrappers must not add up to a desert: {:?}",
            issues.iter().map(|i| &i.message).collect::<Vec<_>>()
        );
    }

    fn nested(depth: usize, item: ReadingItem) -> ReadingItem {
        ReadingItem { depth, ..item }
    }

    fn has_desert(items: &[ReadingItem]) -> bool {
        analyze_reading_sequence(items, &navigation_views(items), "en", true, false)
            .iter()
            .any(|issue| issue.message.contains("Long section"))
    }

    /// #1416: the axis labels of a chart with role `img` are part of one image.
    #[test]
    fn announcement_desert_counts_an_image_once() {
        for role in ["image", "img"] {
            let mut items = vec![
                item(0, "heading", Some("Chart"), false, vec![]),
                item(1, "StaticText", Some("Before the chart."), false, vec![]),
                item(2, role, Some("Line rising from 1 to 40"), false, vec![]),
            ];
            for seq in 3..43 {
                items.push(nested(
                    1 + seq % 2,
                    item(seq, "StaticText", Some("1"), false, vec![]),
                ));
            }
            assert!(!has_desert(&items), "{role}");
            // What follows the image counts again.
            for seq in 43..60 {
                items.push(item(seq, "StaticText", Some("Text"), false, vec![]));
            }
            assert!(has_desert(&items), "{role}");
        }
    }

    /// #1416: a data table is an orientation point, its cells are no desert.
    #[test]
    fn announcement_desert_treats_a_data_table_as_orientation() {
        let table = |role: &str| {
            let mut items = vec![item(0, role, Some("Sales by year"), false, vec![])];
            for seq in (1..40).step_by(2) {
                items.push(nested(2, item(seq, "cell", Some("1"), false, vec![])));
                items.push(nested(
                    3,
                    item(seq + 1, "StaticText", Some("1"), false, vec![]),
                ));
            }
            items
        };
        assert!(!has_desert(&table("table")));
        assert!(has_desert(&table("LayoutTable")));
    }

    /// #1414: a letter in an A–Z index, not a close symbol.
    #[test]
    fn the_letter_x_is_a_close_symbol_only_on_a_button() {
        let findings = |role: &str| {
            let items = vec![item(0, role, Some("X"), true, vec![])];
            let score = name_quality_score(&items, "en");
            let issues =
                analyze_reading_sequence(&items, &navigation_views(&items), "en", true, false);
            let named = issues
                .iter()
                .any(|issue| issue.wcag_criterion.as_deref() == Some("2.4.4"));
            (named, score)
        };
        assert_eq!(findings("link"), (false, 100));
        assert_eq!(findings("button"), (true, 0));
    }

    #[test]
    fn announcement_desert_still_fires_on_real_uninterrupted_content() {
        let mut items = vec![item(0, "heading", Some("Kapitel"), false, vec!["level=1"])];
        for seq in 1..=20 {
            items.push(item(
                seq,
                "StaticText",
                Some("Ein Absatz mit echtem Text"),
                false,
                vec![],
            ));
        }
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", true, false);

        let desert = issues
            .iter()
            .find(|issue| issue.message.contains("Long section"))
            .expect("20 announced items without an orientation point is a desert");
        assert!(
            desert.message.contains("20 entries"),
            "the count must be announcements, not AX nodes: {}",
            desert.message
        );
    }

    #[test]
    fn detects_non_descriptive_and_empty_interactive_names() {
        let items = vec![
            item(0, "link", Some("Hier"), true, vec![]),
            item(1, "button", None, true, vec![]),
            item(2, "button", Some("Menü öffnen"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(issues
            .iter()
            .any(|issue| issue.wcag_criterion.as_deref() == Some("2.4.4")));
        assert!(issues
            .iter()
            .any(|issue| issue.wcag_criterion.as_deref() == Some("4.1.2")));
        assert_eq!(name_quality_score(&items, "de"), 33);
    }

    #[test]
    fn detects_skipped_heading_and_duplicate_landmarks() {
        let items = vec![
            item(0, "navigation", None, false, vec![]),
            item(1, "main", Some("Inhalt"), false, vec![]),
            item(2, "navigation", None, false, vec![]),
            item(3, "heading", Some("Start"), false, vec!["level=1"]),
            item(4, "heading", Some("Deep"), false, vec!["level=3"]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("Landmarken")));
        assert!(issues
            .iter()
            .any(|issue| issue.message.contains("Überschriftenebene")));
    }

    #[test]
    fn skipped_heading_level_is_tagged_1_3_1_not_2_4_6_and_has_no_debug_leak() {
        // Regression (a shop site, 2026-08-31): the message
        // formatted `heading.level` (Option<u8>) via `{:?}`, leaking
        // "Some(6)" verbatim, and tagged the issue as WCAG 2.4.6 (which is
        // about descriptive heading/label *text*, not heading nesting order
        // -- verified against the W3C Understanding doc). The shared rule for
        // the identical check, `headings/skip-level`, is tagged 1.3.1 in
        // `SHARED_RULES` (src/wcag/shared.rs); this module must match it.
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "heading", Some("Start"), false, vec!["level=1"]),
            item(2, "heading", Some("Deep"), false, vec!["level=3"]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", true, false);

        let skipped = issues
            .iter()
            .find(|issue| issue.message.contains("skipped"))
            .expect("expected a skipped-heading-level issue");
        assert_eq!(skipped.wcag_criterion.as_deref(), Some("1.3.1"));
        assert!(
            !skipped.message.contains("Some("),
            "message leaks Option debug format: {}",
            skipped.message
        );
        assert!(skipped.message.contains("h3"));
    }

    #[test]
    fn does_not_flag_icon_button_with_accessible_name() {
        let items = vec![
            item(0, "banner", Some("Header"), false, vec![]),
            item(1, "navigation", Some("Nav"), false, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "contentinfo", Some("Footer"), false, vec![]),
            item(4, "button", Some("Suche öffnen"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(issues.is_empty());
    }

    #[test]
    fn english_locale_messages_carry_no_german_umlauts() {
        // Guard against German leaking into EN reports (#406): build a scenario
        // that triggers many detectors and assert the English messages contain
        // no German umlauts/ß.
        let mut items = vec![
            item(0, "link", Some("Hier"), true, vec![]),
            item(1, "button", None, true, vec![]),
            item(2, "main", Some("Content"), false, vec!["level=3"]),
            item(3, "heading", Some("Deep"), false, vec!["level=3"]),
        ];
        // Many tab stops without a skip link → tab-stop warning.
        for seq in 4..40 {
            items.push(item(
                seq,
                "link",
                Some(&format!("Link {seq}")),
                true,
                vec![],
            ));
        }
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "en", true, false);
        assert!(!issues.is_empty(), "scenario should produce issues");
        for issue in &issues {
            assert!(
                !issue.message.chars().any(|c| "äöüÄÖÜß".contains(c)),
                "EN message contains German umlaut: {}",
                issue.message
            );
        }
    }

    #[test]
    fn recognizes_idiomatic_german_skip_link_phrasing_not_just_ueberspring() {
        // Regression test for #513: "Zum Inhalt springen" is a common,
        // entirely idiomatic German skip-link phrasing — it contains neither
        // "skip" nor "überspring", the two substrings the check used to
        // require. A real, working skip link must not trigger the tab-stop
        // warning just because of that narrower keyword list.
        let mut items = vec![item(0, "link", Some("Zum Inhalt springen"), true, vec![])];
        for seq in 1..60 {
            items.push(item(
                seq,
                "link",
                Some(&format!("Link {seq}")),
                true,
                vec![],
            ));
        }
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        let tab_stop_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.wcag_criterion.as_deref() == Some("2.4.1"))
            .collect();
        assert!(
            tab_stop_issues.is_empty(),
            "a real skip link phrased as 'Zum Inhalt springen' must suppress the \
             tab-stop warning; got {tab_stop_issues:?}"
        );
    }

    fn landmark_hints(
        items: &[ReadingItem],
        disclosure: bool,
    ) -> Vec<crate::screen_reader::SrAuditIssue> {
        let views = navigation_views(items);
        analyze_reading_sequence(items, &views, "en", true, disclosure)
            .into_iter()
            .filter(|i| i.wcag_criterion.as_deref() == Some("1.3.6"))
            .collect()
    }

    #[test]
    fn one_section_page_without_links_gets_no_landmark_hints() {
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "heading", Some("Title"), false, vec!["level=1"]),
            item(2, "StaticText", Some("Some text"), false, vec![]),
        ];
        assert!(landmark_hints(&items, false).is_empty());
    }

    #[test]
    fn detects_missing_required_landmarks_when_content_was_observed() {
        let items = vec![
            item(0, "heading", Some("Site"), false, vec!["level=1"]),
            item(1, "link", Some("Home"), true, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "navigation", Some("Side"), false, vec![]),
            item(4, "StaticText", Some("Copyright"), false, vec![]),
        ];
        // banner (content before any landmark) and contentinfo (text after the
        // last non-main landmark); the navigation landmark exists.
        assert_eq!(landmark_hints(&items, false).len(), 2);
    }

    #[test]
    fn reports_missing_navigation_for_links_before_main() {
        let items = vec![
            item(0, "link", Some("Home"), true, vec![]),
            item(1, "main", Some("Inhalt"), false, vec![]),
        ];
        let hints = landmark_hints(&items, false);
        assert!(hints.iter().any(|i| i.message.contains("links")));
    }

    #[test]
    fn links_inside_a_trailing_main_do_not_claim_missing_footer_or_navigation() {
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("Read more"), true, vec![]),
            item(2, "StaticText", Some("Text"), false, vec![]),
        ];
        assert!(landmark_hints(&items, false).is_empty());
    }

    #[test]
    fn downgrades_missing_navigation_when_disclosure_menu_pattern_recognized() {
        let items = vec![item(0, "main", Some("Inhalt"), false, vec![])];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, true);

        let nav_issue = issues
            .iter()
            .find(|i| i.wcag_criterion.as_deref() == Some("1.3.6") && i.message.contains("Menü"))
            .expect("expected a downgraded navigation issue");
        assert_eq!(nav_issue.severity, "low");
        // No banner/contentinfo content was observed, so no medium hint.
        assert!(!issues
            .iter()
            .any(|i| i.wcag_criterion.as_deref() == Some("1.3.6") && i.severity == "medium"));
    }

    #[test]
    fn no_landmark_issues_when_all_required_present() {
        let items = vec![
            item(0, "banner", Some("Header"), false, vec![]),
            item(1, "navigation", Some("Main nav"), false, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "contentinfo", Some("Footer"), false, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(!issues
            .iter()
            .any(|i| i.wcag_criterion.as_deref() == Some("1.3.6")));
    }

    #[test]
    fn detects_icon_font_pua_in_link_name() {
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("\u{E003}"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(issues.iter().any(|i| i.message.contains("Icon-Font")));
    }

    #[test]
    fn does_not_flag_link_with_normal_text() {
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("Kontakt"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(!issues.iter().any(|i| i.message.contains("Icon-Font")));
    }

    #[test]
    fn ambiguous_continuation_word_is_downgraded_to_low_severity() {
        // A wizard's
        // "Weiter" (Next) button is common and often clear from its
        // surrounding context, which this flat item list can't see — flag
        // it, but not at the same severity as a name that is never
        // meaningful in any context.
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "button", Some("Weiter"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        let issue = issues
            .iter()
            .find(|i| i.wcag_criterion.as_deref() == Some("2.4.4"))
            .expect("expected a non-descriptive-name issue for \"Weiter\"");
        assert_eq!(issue.severity, "low");
    }

    #[test]
    fn click_mechanism_word_stays_at_medium_severity() {
        // Unlike "Weiter"/"Mehr", a name that only describes the act of
        // clicking ("hier klicken"/"click here") carries no meaning
        // regardless of context and must stay at the higher severity.
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("Hier klicken"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        let issue = issues
            .iter()
            .find(|i| i.wcag_criterion.as_deref() == Some("2.4.4"))
            .expect("expected a non-descriptive-name issue for \"Hier klicken\"");
        assert_eq!(issue.severity, "medium");
    }

    #[test]
    fn long_article_with_periodic_links_does_not_trigger_a_desert() {
        // A realistic long-form article: one heading, then paragraphs that
        // periodically contain an inline citation link — the link's
        // `tab_stop` resets the desert counter, same as a landmark/heading
        // would (scenario
        // "long clean single-topic article").
        let mut items = vec![item(0, "heading", Some("Artikel"), false, vec!["level=1"])];
        let mut seq = 1;
        for para in 0..20 {
            items.push(item(
                seq,
                "StaticText",
                Some(&format!("Absatz {para} mit echtem Flie\u{df}text.")),
                false,
                vec![],
            ));
            seq += 1;
            if para % 3 == 0 {
                items.push(item(seq, "link", Some("Quelle"), true, vec![]));
                seq += 1;
            }
        }
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", true, false);

        assert!(
            !issues.iter().any(|i| i.message.contains("Long section")),
            "periodic inline links should reset the desert counter: {:?}",
            issues.iter().map(|i| &i.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn detects_h2_before_h1() {
        let items = vec![
            item(0, "banner", Some("Header"), false, vec![]),
            item(1, "navigation", Some("Nav"), false, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "contentinfo", Some("Footer"), false, vec![]),
            item(57, "heading", Some("Sub"), false, vec!["level=2"]),
            item(128, "heading", Some("Title"), false, vec!["level=1"]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        let order_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.wcag_criterion.as_deref() == Some("1.3.1"))
            .collect();
        // "erste Überschrift nicht H1" + "H1 erscheint nach H2"
        assert!(
            order_issues.len() >= 2,
            "expected heading-order issues, got: {:?}",
            order_issues.iter().map(|i| &i.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_heading_order_issue_when_h1_is_first() {
        let items = vec![
            item(0, "banner", Some("Header"), false, vec![]),
            item(1, "navigation", Some("Nav"), false, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "contentinfo", Some("Footer"), false, vec![]),
            item(10, "heading", Some("Title"), false, vec!["level=1"]),
            item(20, "heading", Some("Sub"), false, vec!["level=2"]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(!issues.iter().any(|i| {
            i.wcag_criterion.as_deref() == Some("1.3.1")
                && (i.message.contains("erste Überschrift") || i.message.contains("H1 erscheint"))
        }));
    }

    #[test]
    fn detects_duplicated_accessible_name_on_footer_style_link() {
        // Regression fixture resembling the confirmed live bug
        // (a shop site, 2026-09-04): a footer link's resolved
        // accessible name is the visible text repeated twice back-to-back
        // (e.g. a labelled icon glyph concatenated with adjacent visible
        // text via name-from-content), so a screen reader announces
        // "Kontakt Kontakt".
        let items = vec![
            item(0, "banner", Some("Header"), false, vec![]),
            item(1, "navigation", Some("Nav"), false, vec![]),
            item(2, "main", Some("Inhalt"), false, vec![]),
            item(3, "contentinfo", Some("Footer"), false, vec![]),
            item(4, "link", Some("Kontakt Kontakt"), true, vec![]),
            item(5, "link", Some("AGB AGB"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        let duplicated: Vec<_> = issues
            .iter()
            .filter(|i| i.message.contains("wiederholt"))
            .collect();
        assert_eq!(
            duplicated.len(),
            2,
            "expected a duplicated-name issue for both links, got: {:?}",
            issues.iter().map(|i| &i.message).collect::<Vec<_>>()
        );
        assert!(duplicated
            .iter()
            .all(|i| i.wcag_criterion.as_deref() == Some("2.4.4")));
        assert!(duplicated
            .iter()
            .any(|i| i.affected_node_ids == vec!["node-4".to_string()]));
        assert!(duplicated
            .iter()
            .any(|i| i.affected_node_ids == vec!["node-5".to_string()]));
    }

    #[test]
    fn does_not_flag_generic_stopword_repeated_as_duplicated_name() {
        // FP guardrail: a doubled *generic* word (already covered, more
        // usefully, by the non-descriptive-name check) must not also fire
        // the duplicated-name check -- "Mehr" is in the German
        // linktext-generic-stopwords list.
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("Mehr Mehr"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(!issues.iter().any(|i| i.message.contains("wiederholt")));
    }

    #[test]
    fn does_not_flag_non_duplicate_name_with_shared_prefix() {
        // FP guardrail: names must split into two *identical* halves, not
        // merely share a word -- "Kontakt Kontaktformular" is a normal,
        // non-repeating name and must not be flagged.
        let items = vec![
            item(0, "main", Some("Inhalt"), false, vec![]),
            item(1, "link", Some("Kontakt Kontaktformular"), true, vec![]),
        ];
        let views = navigation_views(&items);
        let issues = analyze_reading_sequence(&items, &views, "de", false, false);

        assert!(!issues.iter().any(|i| i.message.contains("wiederholt")));
    }
}
