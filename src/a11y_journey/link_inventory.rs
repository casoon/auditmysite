//! Linktext-Inventur + Heading-Outline + Landmark-Inventar (Stufe B).
//!
//! Pure AXTree analysis — no browser interaction required. Runs after the
//! initial AXTree extraction. Detects:
//!
//! - Generic / ambiguous link names ("Mehr erfahren", "Read more", "here", …)
//! - Duplicate link names with different destinations (not detectable without
//!   DOM href access — we flag duplicates regardless of destination as a
//!   conservative proxy)
//! - Missing or duplicate landmark regions
//! - Heading-level skips (h1 → h3 without h2)
//!
//! Results are returned as `InteractiveFinding`s (category "LinkText",
//! "Landmark", "HeadingOutline") with severity Warning or Medium so they
//! do not inflate legal_flags.

use std::collections::HashMap;

use crate::a11y_journey::finding::{
    InteractiveFinding, InteractiveFindingKind, InteractiveFindingValues,
};
use crate::accessibility::AXTree;
use crate::i18n::I18n;
use crate::taxonomy::Severity;

/// Load generic-linktext stopwords from FTL for the given locale.
/// Falls back to an empty list if the key is missing.
fn stopwords_for_locale(locale: &str) -> Vec<String> {
    let Ok(i18n) = I18n::new(locale) else {
        return Vec::new();
    };
    let raw = i18n.t("linktext-generic-stopwords");
    if raw == "linktext-generic-stopwords" {
        return Vec::new(); // key missing — I18n returns the key itself as fallback
    }
    raw.split(',').map(|s| s.trim().to_string()).collect()
}

/// Landmark roles that should appear exactly once without a label when there
/// is only one instance, or with distinct labels when there are multiple.
const UNIQUE_LANDMARKS: &[&str] = &["main", "banner", "contentinfo"];

/// Normalize a link name for stopword comparison: lowercase, and strip
/// surrounding whitespace plus decorative leading/trailing characters
/// (arrows, ellipses, punctuation) so `"Mehr erfahren »"` still matches
/// `"mehr erfahren"`.
fn normalize_link_name(name: &str) -> String {
    name.to_lowercase()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_string()
}

/// Returns `true` when the link name *as a whole* is a generic phrase.
///
/// Deliberately an exact match on the normalized name, not a substring test:
/// a substring test flags every descriptive link that happens to contain a
/// stopword somewhere ("Der Verlauf kostet **mehr** als jede Konfiguration",
/// "w**here** to start"), which produced WCAG 2.4.4 claims for link texts that
/// are in fact perfectly descriptive.
fn is_generic(name: &str, stopwords: &[String]) -> bool {
    let normalized = normalize_link_name(name);
    if normalized.is_empty() {
        return false;
    }
    stopwords
        .iter()
        .any(|stopword| normalized == normalize_link_name(stopword))
}

/// Stopwords for the *page's* own language (detection language), falling back
/// to `fallback_locale` — the run language — when the page declares no
/// language or one this build has no list for. Detection language and message
/// language are separate concerns (#406); messages here stay canonical English.
fn stopwords_for_page(page_locale: &str, fallback_locale: &str) -> Vec<String> {
    let primary = page_locale
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if STOPWORD_LOCALES.contains(&primary.as_str()) {
        stopwords_for_locale(&primary)
    } else {
        stopwords_for_locale(fallback_locale)
    }
}

/// Locales this build ships an own stopword list for. `I18n::new` silently
/// serves the German bundle for every unknown locale, so membership has to be
/// checked explicitly — otherwise a French page would be scanned with German
/// stopwords instead of falling back to the run language.
const STOPWORD_LOCALES: &[&str] = &["de", "en"];

/// Analyse link texts, heading outline, and landmark inventory from an AXTree.
///
/// `page_locale` is the audited page's own `<html lang>` and decides which
/// generic-link-text stopwords apply; `fallback_locale` (the run language) is
/// used only when the page declares no usable language.
pub fn analyse(tree: &AXTree, page_locale: &str, fallback_locale: &str) -> Vec<InteractiveFinding> {
    let stopwords = stopwords_for_page(page_locale, fallback_locale);
    let mut findings = Vec::new();

    findings.extend(check_link_texts(tree, &stopwords));
    findings.extend(check_heading_outline(tree));
    findings.extend(check_landmarks(tree));

    findings
}

fn check_link_texts(tree: &AXTree, stopwords: &[String]) -> Vec<InteractiveFinding> {
    let mut findings = Vec::new();
    let links = tree.links();

    if links.is_empty() {
        return findings;
    }

    // Collect generic-text offenders.
    let mut generic: Vec<String> = Vec::new();
    // Count occurrences per name (lowercase) for duplicate detection.
    let mut name_counts: HashMap<String, usize> = HashMap::new();

    for link in &links {
        let name = link.name.as_deref().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue; // Missing name is a WCAG violation, not a link-text issue.
        }
        let lower = name.to_lowercase();
        *name_counts.entry(lower.clone()).or_insert(0) += 1;
        if is_generic(&name, stopwords) {
            generic.push(name);
        }
    }

    // Aggregate generic findings into one finding per page.
    if !generic.is_empty() {
        let count = generic.len();
        let examples: Vec<_> = {
            let mut seen = std::collections::HashSet::new();
            generic
                .iter()
                .filter(|n| seen.insert(n.to_lowercase()))
                .take(5)
                .map(|s| format!("'{s}'"))
                .collect()
        };
        let example_str = examples.join(", ");
        findings.push(InteractiveFinding::new(
            "LinkText",
            InteractiveFindingKind::LinkTextGeneric,
            Some("links/generic-name".to_string()),
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues {
                count: Some(count as u32),
                examples: Some(example_str),
                ..Default::default()
            },
        ));
    }

    // Duplicate link names — aggregate once.
    let duplicates: Vec<_> = name_counts
        .iter()
        .filter(|(name, &count)| count >= 3 && !is_generic(name, stopwords))
        .map(|(name, count)| (name.clone(), *count))
        .collect();

    if !duplicates.is_empty() {
        let count = duplicates.len();
        let examples: Vec<_> = duplicates
            .iter()
            .take(3)
            .map(|(n, c)| format!("'{n}' (x{c})"))
            .collect();
        findings.push(InteractiveFinding::new(
            "LinkText",
            InteractiveFindingKind::LinkTextDuplicate,
            Some("links/generic-name".to_string()),
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues {
                count: Some(count as u32),
                examples: Some(examples.join(", ")),
                ..Default::default()
            },
        ));
    }

    findings
}

/// A heading text short enough for a finding line.
fn shorten(text: &str) -> String {
    let mut out: String = text.chars().take(40).collect();
    if text.chars().count() > 40 {
        out.push('…');
    }
    out
}

fn check_heading_outline(tree: &AXTree) -> Vec<InteractiveFinding> {
    let mut findings = Vec::new();
    // Document order: `headings()` walks the tree in it. Sorting by `node_id`
    // compared the ids as text ("10" < "2") and scrambled the outline, which
    // produced level skips the page does not have (#1309).
    let headings = tree.headings();

    if headings.is_empty() {
        return findings;
    }

    let outline: Vec<(u8, &str)> = headings
        .iter()
        .filter_map(|h| Some((h.heading_level()?, h.name.as_deref().unwrap_or("").trim())))
        .collect();
    let levels: Vec<u8> = outline.iter().map(|(l, _)| *l).collect();

    // Check: no h1.
    if !levels.contains(&1) {
        findings.push(InteractiveFinding::new(
            "HeadingOutline",
            InteractiveFindingKind::HeadingMissingH1,
            None,
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues::default(),
        ));
    }

    // Check: multiple h1.
    let h1_count = levels.iter().filter(|&&l| l == 1).count();
    if h1_count > 1 {
        findings.push(InteractiveFinding::new(
            "HeadingOutline",
            InteractiveFindingKind::HeadingMultipleH1,
            None,
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues {
                count: Some(h1_count as u32),
                ..Default::default()
            },
        ));
    }

    // Check: level skips (e.g. h1 -> h3 without h2).
    let mut skips: Vec<&[(u8, &str)]> = Vec::new();
    for pair in outline.windows(2) {
        if pair[1].0 > pair[0].0 + 1 {
            skips.push(pair);
        }
    }

    if !skips.is_empty() {
        let examples: Vec<_> = skips
            .iter()
            .take(3)
            .map(|pair| {
                let ((from, from_text), (to, to_text)) = (pair[0], pair[1]);
                format!(
                    "H{from} '{}' → H{to} '{}'",
                    shorten(from_text),
                    shorten(to_text)
                )
            })
            .collect();
        findings.push(InteractiveFinding::new(
            "HeadingOutline",
            InteractiveFindingKind::HeadingLevelSkip,
            None,
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues {
                examples: Some(examples.join(", ")),
                ..Default::default()
            },
        ));
    }

    findings
}

fn check_landmarks(tree: &AXTree) -> Vec<InteractiveFinding> {
    let mut findings = Vec::new();

    // Count unique landmark roles.
    let landmark_roles = [
        "main",
        "navigation",
        "banner",
        "contentinfo",
        "complementary",
        "search",
        "form",
        "region",
    ];

    let mut role_counts: HashMap<&str, usize> = HashMap::new();
    let mut role_named_counts: HashMap<&str, usize> = HashMap::new();

    for node in tree.iter() {
        let role = node.role.as_deref().unwrap_or("");
        if !landmark_roles.contains(&role) {
            continue;
        }
        *role_counts.entry(role).or_insert(0) += 1;
        if node.has_name() {
            *role_named_counts.entry(role).or_insert(0) += 1;
        }
    }

    // main must exist.
    if role_counts.get("main").copied().unwrap_or(0) == 0 {
        findings.push(InteractiveFinding::new(
            "Landmark",
            InteractiveFindingKind::LandmarkMissingMain,
            None,
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues::default(),
        ));
    }

    // Multiple navigation landmarks should each have a distinct accessible name.
    let nav_count = role_counts.get("navigation").copied().unwrap_or(0);
    let nav_named = role_named_counts.get("navigation").copied().unwrap_or(0);
    if nav_count > 1 && nav_named < nav_count {
        findings.push(InteractiveFinding::new(
            "Landmark",
            InteractiveFindingKind::LandmarkNavWithoutLabels,
            None,
            Severity::Medium,
            "link_inventory".to_string(),
            None,
            None,
            InteractiveFindingValues {
                count: Some(nav_count as u32),
                ..Default::default()
            },
        ));
    }

    // Unique landmarks must appear at most once.
    for role in UNIQUE_LANDMARKS {
        let count = role_counts.get(role).copied().unwrap_or(0);
        if count > 1 {
            findings.push(InteractiveFinding::new(
                "Landmark",
                InteractiveFindingKind::LandmarkDuplicateUnique,
                None,
                Severity::Medium,
                "link_inventory".to_string(),
                None,
                None,
                InteractiveFindingValues {
                    role: Some(role.to_string()),
                    count: Some(count as u32),
                    ..Default::default()
                },
            ));
        }
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::{AXNode, AXTree};

    fn make_link(name: &str) -> AXNode {
        AXNode {
            node_id: name.to_string(),
            role: Some("link".to_string()),
            name: Some(name.to_string()),
            ..Default::default()
        }
    }

    fn make_heading(level: u8, name: &str) -> AXNode {
        use crate::accessibility::{AXProperty, AXValue};
        AXNode {
            node_id: name.to_string(),
            role: Some("heading".to_string()),
            name: Some(name.to_string()),
            properties: vec![AXProperty {
                name: "level".to_string(),
                value: AXValue::Int(level as i64),
            }],
            ..Default::default()
        }
    }

    fn make_landmark(role: &str, name: Option<&str>) -> AXNode {
        AXNode {
            node_id: role.to_string(),
            role: Some(role.to_string()),
            name: name.map(|s| s.to_string()),
            ..Default::default()
        }
    }

    fn tree_from(nodes: Vec<AXNode>) -> AXTree {
        AXTree::from_nodes(nodes)
    }

    #[test]
    fn generic_link_text_is_flagged() {
        let stopwords = stopwords_for_page("de", "de");
        let tree = tree_from(vec![
            make_link("mehr erfahren"),
            make_link("mehr erfahren"),
            make_link("Produkt A"),
        ]);
        let findings = check_link_texts(&tree, &stopwords);
        assert!(findings.iter().any(|f| f.category == "LinkText"));
    }

    #[test]
    fn clean_link_texts_produce_no_findings() {
        let stopwords = stopwords_for_page("de", "de");
        let tree = tree_from(vec![
            make_link("Produkt A kaufen"),
            make_link("Barrierefreiheit verbessern"),
        ]);
        let findings = check_link_texts(&tree, &stopwords);
        assert!(findings.is_empty(), "{findings:#?}");
    }

    /// Regression: the substring matcher flagged every descriptive link that
    /// merely contained a stopword, and then claimed WCAG 2.4.4 was not met.
    /// All three names below are from a real casoon.de report.
    #[test]
    fn descriptive_link_containing_a_stopword_is_not_flagged() {
        let stopwords = stopwords_for_page("de", "de");
        let tree = tree_from(vec![
            make_link("Claude-Code-Kontingent: Der Verlauf kostet mehr als jede Konfiguration"),
            make_link("Mehr über Jörn Seidel"),
            make_link("Mehr Sichtbarkeit bei Google & KI"),
        ]);
        let findings = check_link_texts(&tree, &stopwords);
        assert!(findings.is_empty(), "{findings:#?}");
    }

    #[test]
    fn decorated_generic_link_text_is_still_flagged() {
        let stopwords = stopwords_for_page("de", "de");
        let tree = tree_from(vec![
            make_link("Mehr erfahren »"),
            make_link("Hier klicken!"),
        ]);
        let findings = check_link_texts(&tree, &stopwords);
        assert_eq!(
            findings.iter().filter(|f| f.category == "LinkText").count(),
            1,
            "{findings:#?}"
        );
    }

    #[test]
    fn page_language_selects_the_stopword_list() {
        let english = stopwords_for_page("en-US", "de");
        assert!(english.iter().any(|w| w == "read more"));
        assert!(!english.iter().any(|w| w == "mehr erfahren"));
    }

    #[test]
    fn page_language_without_own_list_falls_back_to_run_language() {
        let words = stopwords_for_page("fr", "en");
        assert!(words.iter().any(|w| w == "read more"));
    }

    #[test]
    fn missing_h1_is_flagged() {
        let tree = tree_from(vec![make_heading(2, "Unterabschnitt")]);
        let findings = check_heading_outline(&tree);
        assert!(findings
            .iter()
            .any(|f| f.category == "HeadingOutline" && f.message.contains("no H1")));
    }

    #[test]
    fn heading_outline_follows_document_order_not_the_node_id_text() {
        // Ids as text sort "1" < "10" < "11" < "9": by id the outline would read
        // H1, H3, H3, H2 and report an H1→H3 skip the page does not have (#1309).
        let with_id = |id: &str, level: u8, name: &str| AXNode {
            node_id: id.to_string(),
            ..make_heading(level, name)
        };
        let tree = tree_from(vec![
            with_id("1", 1, "Mars"),
            with_id("9", 2, "Overview"),
            with_id("10", 3, "Moons"),
            with_id("11", 3, "Orbit"),
        ]);
        let findings = check_heading_outline(&tree);
        assert!(!findings
            .iter()
            .any(|f| matches!(f.kind, InteractiveFindingKind::HeadingLevelSkip)));
    }

    #[test]
    fn heading_level_skip_names_both_headings() {
        let tree = tree_from(vec![make_heading(1, "Mars"), make_heading(3, "Moons")]);
        let findings = check_heading_outline(&tree);
        let skip = findings
            .iter()
            .find(|f| matches!(f.kind, InteractiveFindingKind::HeadingLevelSkip))
            .expect("skip");
        let examples = skip.values.examples.as_deref().unwrap_or_default();
        assert!(examples.contains("H1 'Mars' → H3 'Moons'"), "{examples}");
    }

    #[test]
    fn heading_level_skip_is_flagged() {
        let tree = tree_from(vec![
            make_heading(1, "Haupttitel"),
            make_heading(3, "Unterunter"),
        ]);
        let findings = check_heading_outline(&tree);
        assert!(findings
            .iter()
            .any(|f| f.category == "HeadingOutline" && f.message.contains("H1")));
    }

    #[test]
    fn missing_main_landmark_is_flagged() {
        let tree = tree_from(vec![make_landmark("navigation", Some("Hauptnavigation"))]);
        let findings = check_landmarks(&tree);
        assert!(findings
            .iter()
            .any(|f| f.category == "Landmark" && f.message.contains("main")));
    }

    #[test]
    fn clean_landmarks_produce_no_findings() {
        let tree = tree_from(vec![
            make_landmark("main", None),
            make_landmark("banner", None),
        ]);
        let findings = check_landmarks(&tree);
        assert!(findings.is_empty(), "{findings:#?}");
    }
}
