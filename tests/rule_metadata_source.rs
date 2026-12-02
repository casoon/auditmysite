//! The criterion and the level of a shared rule come from `a11y_rules` (#1119):
//! `SHARED_RULES` stores neither, and the taxonomy entry must say the same.
//!
//! `primary_wcag_of` / `wcag_level_of` are the one source. A best-practice
//! rule has `None` for both; its taxonomy entry then carries no criterion and
//! no level. The test fails when the taxonomy and `a11y-rules` drift apart, in
//! either direction.

use auditmysite::taxonomy::RuleLookup;
use auditmysite::wcag::shared::{criterion_of, level_of, SHARED_RULES};

/// The taxonomy deliberately carries no criterion (best practice, #779) while
/// `a11y-rules` names one as the primary criterion.
const TAXONOMY_WITHOUT_CRITERION: &[&str] = &["headings/h1-missing"];

#[test]
fn every_shared_id_is_declared_by_a11y_rules() {
    for rule in SHARED_RULES {
        assert!(
            a11y_rules::meta_for(rule.id).is_some(),
            "{} is in SHARED_RULES but not declared by a11y-rules",
            rule.id
        );
    }
}

#[test]
fn criterion_and_level_are_read_from_a11y_rules() {
    for rule in SHARED_RULES {
        assert_eq!(
            criterion_of(rule.id),
            a11y_rules::primary_wcag_of(rule.id),
            "{}",
            rule.id
        );
        // A level exists exactly when a criterion does.
        assert_eq!(
            level_of(rule.id).is_some(),
            criterion_of(rule.id).is_some(),
            "{}: level and criterion must come together",
            rule.id
        );
    }
}

#[test]
fn the_primary_criterion_is_one_of_the_criteria_of_meta() {
    for rule in SHARED_RULES {
        let meta = a11y_rules::meta_for(rule.id).expect("declared");
        if let Some(criterion) = criterion_of(rule.id) {
            assert!(
                meta.wcag.contains(&criterion),
                "{}: primary {criterion} not in Meta.wcag {:?}",
                rule.id,
                meta.wcag
            );
        }
    }
}

#[test]
fn the_pinned_exception_names_a_shared_id() {
    for id in TAXONOMY_WITHOUT_CRITERION {
        assert!(
            SHARED_RULES.iter().any(|r| r.id == *id),
            "{id} is pinned but not in SHARED_RULES"
        );
    }
}

#[test]
fn the_taxonomy_entry_agrees_with_a11y_rules() {
    for rule in SHARED_RULES {
        let entry = RuleLookup::by_id(rule.id)
            .unwrap_or_else(|| panic!("{} has no taxonomy entry", rule.id));
        if TAXONOMY_WITHOUT_CRITERION.contains(&rule.id) {
            assert_eq!(entry.external_ref, None, "{}", rule.id);
            assert_eq!(entry.external_level, None, "{}", rule.id);
            continue;
        }
        let expected_ref = criterion_of(rule.id).map(|c| format!("WCAG {c}"));
        let expected_level = level_of(rule.id).map(|l| l.to_string());
        assert_eq!(
            entry.external_ref.map(str::to_string),
            expected_ref,
            "{}: taxonomy criterion differs from a11y-rules",
            rule.id
        );
        assert_eq!(
            entry.external_level.map(str::to_string),
            expected_level,
            "{}: taxonomy level differs from a11y-rules",
            rule.id
        );
    }
}
