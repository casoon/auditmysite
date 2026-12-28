//! Action plan derivation helpers.

use std::collections::HashMap;

use crate::output::report_model::{
    ActionItem, ActionPlan, Effort, FindingGroup, NarrativeArc, Role, RoleAssignment,
};
use crate::wcag::Severity;

use crate::i18n::I18n;

pub(super) use crate::audit::finding_titles::localized_finding_text;

/// Longest action text that still reads as a card title.
const MAX_ACTION_TITLE_CHARS: usize = 100;

pub(super) fn derive_action_plan(i18n: &I18n, finding_groups: &[FindingGroup]) -> ActionPlan {
    let mut quick_wins = Vec::new();
    let mut medium_term = Vec::new();
    let mut structural = Vec::new();

    for group in finding_groups {
        // HTML conformance recommendations are written per rule family: the
        // rules of one family share the action text and so collapse below.
        let (mut action, mut hint) = if group.finding.rule_id.starts_with("html_conform.")
            && !group.recommendation.is_empty()
        {
            crate::html_conform::recommendation::recommendation(&group.finding.rule_id, i18n)
        } else {
            (
                action_text(i18n, &group.finding.rule_id, &group.recommendation),
                String::new(),
            )
        };
        // A card title is a title: a whole recommendation sentence moves to
        // the card body and the finding's own title takes its place (#952).
        if hint.is_empty()
            && action.chars().count() > MAX_ACTION_TITLE_CHARS
            && !group.title.trim().is_empty()
        {
            hint = std::mem::replace(&mut action, group.title.clone());
        }
        // A group without a written recommendation (HTML conformance, some
        // page-health findings) has no action to plan: it stays in its module
        // section. An empty action printed as a recommendation card with an
        // empty title.
        if action.trim().is_empty() {
            continue;
        }
        let item = ActionItem {
            action,
            title: group.title.clone(),
            hint,
            benefit: group.business_impact.clone(),
            role: group.responsible_role,
            priority: group.priority,
            execution_priority: group.execution_priority,
            effort: group.effort,
            is_systemic: group.is_component_issue,
            occurrence_count: group.finding.occurrence_count,
            rule_id: group.finding.rule_id.clone(),
            affected_urls: group.affected_urls.clone(),
        };
        match group.effort {
            Effort::Quick => quick_wins.push(item),
            Effort::Medium => medium_term.push(item),
            Effort::Structural => structural.push(item),
        }
    }

    quick_wins.sort_by_key(|b| std::cmp::Reverse(b.execution_priority));
    medium_term.sort_by_key(|b| std::cmp::Reverse(b.execution_priority));
    structural.sort_by_key(|b| std::cmp::Reverse(b.execution_priority));

    // Deduplicate by action text across ALL phases (keep first occurrence =
    // highest phase/priority). The kept action reaches the pages of every
    // group it stands for.
    let mut phases = [quick_wins, medium_term, structural];
    let mut kept: HashMap<String, (usize, usize)> = HashMap::new();
    let mut deduped: [Vec<ActionItem>; 3] = Default::default();
    for (phase, items) in phases.iter_mut().enumerate() {
        for item in std::mem::take(items) {
            let key = format!("{}\n{}", item.action, item.hint);
            if let Some(&(kept_phase, index)) = kept.get(&key) {
                let target = &mut deduped[kept_phase][index].affected_urls;
                for url in item.affected_urls {
                    if !target.contains(&url) {
                        target.push(url);
                    }
                }
            } else {
                kept.insert(key, (phase, deduped[phase].len()));
                deduped[phase].push(item);
            }
        }
    }
    let [quick_wins, medium_term, structural] = deduped;

    let mut role_map: HashMap<Role, Vec<String>> = HashMap::new();
    for group in finding_groups {
        role_map
            .entry(group.responsible_role)
            .or_default()
            .push(group.title.clone());
    }
    let pm_extras = [
        i18n.t("pm-extra-prioritize"),
        i18n.t("pm-extra-qa"),
        i18n.t("pm-extra-responsibilities"),
    ];
    role_map
        .entry(Role::ProjectManagement)
        .or_default()
        .extend(pm_extras.iter().map(|s| s.to_string()));

    let role_assignments: Vec<RoleAssignment> = role_map
        .into_iter()
        .map(|(role, mut responsibilities)| {
            responsibilities.dedup();
            RoleAssignment {
                role,
                responsibilities,
            }
        })
        .collect();

    ActionPlan {
        quick_wins,
        medium_term,
        structural,
        role_assignments,
    }
}

pub(super) fn derive_business_impact(
    i18n: &I18n,
    user_impact: &str,
    dimension: &str,
    severity: Severity,
    subcategory: Option<&str>,
    occurrence_count: usize,
    bfsg_relevance: &str,
) -> String {
    let base = derive_business_impact_base(
        i18n,
        user_impact,
        dimension,
        severity,
        subcategory,
        bfsg_relevance,
    );
    let prefix = match occurrence_count {
        n if n >= 20 => i18n.t("impact-prefix-widespread"),
        n if n >= 5 => i18n.t("impact-prefix-frequent"),
        _ => "".to_string(),
    };
    if prefix.is_empty() {
        base
    } else {
        format!("{}{}", prefix, base)
    }
}

fn derive_business_impact_base(
    i18n: &I18n,
    user_impact: &str,
    dimension: &str,
    severity: Severity,
    subcategory: Option<&str>,
    bfsg_relevance: &str,
) -> String {
    // The legal sentence follows the finding's own BFSG/EAA relevance, the
    // value the finding card prints; severity alone must not claim it (#902-5).
    let exclude = if matches!(bfsg_relevance, "high" | "medium") {
        "impact-base-accessibility-exclude"
    } else {
        "impact-base-accessibility-exclude-plain"
    };
    match dimension {
        "SEO" => i18n.t("impact-base-seo"),
        "Security" => i18n.t("impact-base-security"),
        "Performance" => i18n.t("impact-base-performance"),
        "Mobile" => i18n.t("impact-base-mobile"),
        // Without legal relevance, "Can exclude users." was a user statement
        // in the business row (#1039).
        "HTML Conformance" if !matches!(bfsg_relevance, "high" | "medium") => {
            i18n.t("impact-base-html-conformance")
        }
        "Accessibility" => {
            if subcategory == Some("Visuelle Darstellung")
                || user_impact.contains("Kontrast")
                || user_impact.contains("Lesbarkeit")
                || user_impact.contains("contrast")
                || user_impact.contains("readability")
            {
                i18n.t("impact-base-accessibility-readability")
            } else {
                match severity {
                    Severity::Critical | Severity::High => i18n.t(exclude),
                    _ if user_impact.contains("Sprachsteuerung")
                        || user_impact.contains("voice control") =>
                    {
                        i18n.t("impact-base-accessibility-voice")
                    }
                    _ => i18n.t("impact-base-accessibility-default"),
                }
            }
        }
        _ => match severity {
            Severity::Critical | Severity::High => i18n.t(exclude),
            _ if user_impact.contains("Sprachsteuerung")
                || user_impact.contains("voice control") =>
            {
                i18n.t("impact-base-accessibility-voice")
            }
            _ => i18n.t("impact-base-accessibility-default"),
        },
    }
}

/// A group of rules whose fix is the same action for a reader who does not
/// need the rule: one card title and one user effect.
struct ActionTopic {
    /// Taxonomy rule ids.
    rule_ids: &'static [&'static str],
    /// Fluent key of the action.
    action: &'static str,
    /// Fluent key of the effect on users.
    effect: &'static str,
}

/// The rules with a shared action. A rule that is not listed keeps its own
/// recommendation: nothing is derived from the words of a text, which named
/// the fix of an invalid role "mark page structure with landmarks".
const ACTION_TOPICS: &[ActionTopic] = &[
    ActionTopic {
        rule_ids: &[
            "buttons/name-missing",
            "links/name-missing",
            "summary/name-missing",
            "names/required-missing",
            "names/symbol-only",
            "names/title-only",
            "label-in-name/mismatch",
        ],
        action: "action-human-aria-label",
        effect: "effect-user-aria",
    },
    ActionTopic {
        rule_ids: &[
            "images/alt-missing",
            "images/role-img-name-missing",
            "images/area-alt-missing",
            "images/input-alt-missing",
            "svg/name-missing",
        ],
        action: "action-human-alt-text",
        effect: "effect-user-images",
    },
    ActionTopic {
        rule_ids: &[
            "contrast/text-insufficient",
            "contrast/text-undetermined",
            "contrast/text-enhanced",
            "contrast/control-insufficient",
            "contrast/control-undetermined",
        ],
        action: "action-human-contrast",
        effect: "effect-user-contrast",
    },
    ActionTopic {
        rule_ids: &[
            "forms/label-missing",
            "forms/placeholder-as-label",
            "forms/title-only-label",
            "forms/group-name-missing",
            "forms/instructions-missing",
            "forms/required-unmarked",
        ],
        action: "action-human-form-label",
        effect: "effect-user-forms",
    },
    ActionTopic {
        rule_ids: &[
            "headings/none",
            "headings/skip-level",
            "headings/section-without-heading",
        ],
        action: "action-human-heading",
        effect: "effect-user-heading",
    },
    ActionTopic {
        rule_ids: &[
            "keyboard-trap",
            "keyboard/interactive-not-focusable",
            "keyboard/click-handler-not-focusable",
            "keyboard/pointer-only",
            "keyboard/scrollable-region-not-focusable",
        ],
        action: "action-human-keyboard",
        effect: "effect-user-keyboard",
    },
    ActionTopic {
        rule_ids: &["keyboard/skip-link-missing"],
        action: "action-human-skip-link",
        effect: "effect-user-skip",
    },
    ActionTopic {
        rule_ids: &["document/lang-missing", "html-has-lang"],
        action: "action-human-lang-attr",
        effect: "effect-user-language",
    },
    ActionTopic {
        rule_ids: &[
            "document-title",
            "document/title-empty",
            "document/title-missing",
        ],
        action: "action-human-page-title",
        effect: "effect-user-title",
    },
    ActionTopic {
        rule_ids: &[
            "links/generic-name",
            "links/single-character-name",
            "links/url-name",
            "links/purpose-link-only",
        ],
        action: "action-human-link-text",
        effect: "effect-user-links",
    },
    ActionTopic {
        rule_ids: &[
            "landmarks/main-missing",
            "landmarks/banner-missing",
            "landmarks/navigation-missing",
            "landmarks/contentinfo-missing",
            "landmarks/content-outside",
        ],
        action: "action-human-landmark",
        effect: "effect-user-landmark",
    },
];

fn action_topic(rule_id: &str) -> Option<&'static ActionTopic> {
    ACTION_TOPICS.iter().find(|t| t.rule_ids.contains(&rule_id))
}

/// The action of a finding: the shared one of its rule's topic, otherwise the
/// rule's own `recommendation`. A finding without a recommendation has no
/// action.
pub(super) fn action_text(i18n: &I18n, rule_id: &str, recommendation: &str) -> String {
    match action_topic(rule_id) {
        Some(topic) if !recommendation.trim().is_empty() => i18n.t(topic.action),
        _ => recommendation.to_string(),
    }
}

pub(super) fn user_effect_text(i18n: &I18n, rule_id: &str, effort: Effort) -> String {
    i18n.t(match (action_topic(rule_id), effort) {
        (Some(topic), _) => topic.effect,
        (None, Effort::Quick) => "effect-user-default-quick",
        (None, Effort::Medium) => "effect-user-default-medium",
        (None, Effort::Structural) => "effect-user-default-structural",
    })
}

// ─── Narrative Arc ──────────────────────────────────────────────────────────

/// Build a four-stage narrative arc (Diagnose → Ursache → Wirkung → Umsetzung)
/// for a finding. Called by both single and batch report builders.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_narrative_arc(
    i18n: &I18n,
    occurrence_count: usize,
    severity: Severity,
    dimension: &str,
    customer_description: &str,
    user_impact: &str,
    business_impact: &str,
    typical_cause: &str,
    recommendation: &str,
    effort: Effort,
    role: Role,
) -> NarrativeArc {
    // Diagnose: occurrence-enriched version of the customer description
    let diagnose = if occurrence_count > 1 {
        let desc = narrative_first_sentence(customer_description);
        i18n.t_args(
            "narrative-diagnose-multiple",
            &[
                ("count", occurrence_count.to_string()),
                ("desc", desc.to_string()),
            ],
        )
    } else {
        customer_description.to_string()
    };

    // Ursache: typical_cause or dimension-based fallback
    let ursache = if !typical_cause.is_empty() {
        typical_cause.to_string()
    } else {
        narrative_cause_fallback(i18n, dimension, severity)
    };

    // Wirkung: user_impact + business_impact combined into one statement
    let wirkung = match (
        narrative_first_sentence(user_impact),
        narrative_first_sentence(business_impact),
    ) {
        ("", "") => narrative_impact_fallback(i18n, severity),
        (u, "") => u.to_string(),
        ("", b) => b.to_string(),
        (u, b) => format!("{u} {b}"),
    };

    // Umsetzung: recommendation enriched with effort + role context
    let effort_context = match effort {
        Effort::Quick => i18n.t("narrative-effort-quick"),
        Effort::Medium => i18n.t("narrative-effort-medium"),
        Effort::Structural => i18n.t("narrative-effort-structural"),
    };
    let role_context = match role {
        Role::Development => i18n.t("narrative-owner-dev"),
        Role::Editorial => i18n.t("narrative-owner-editorial"),
        Role::DesignUx => i18n.t("narrative-owner-designux"),
        Role::ProjectManagement => i18n.t("narrative-owner-pm"),
    };
    let umsetzung = if !recommendation.is_empty() {
        i18n.t_args(
            "narrative-implementation-format",
            &[
                ("recommendation", recommendation.to_string()),
                ("effort", effort_context),
                ("owner", role_context),
            ],
        )
    } else {
        i18n.t_args(
            "narrative-implementation-empty",
            &[("effort", effort_context), ("owner", role_context)],
        )
    };

    NarrativeArc {
        diagnose,
        ursache,
        wirkung,
        umsetzung,
    }
}

/// Extract the first sentence (skips common abbreviations like "z. B.").
pub(super) fn narrative_first_sentence(text: &str) -> &str {
    let mut search_from = 0;
    while let Some(rel) = text[search_from..].find(". ") {
        let pos = search_from + rel;
        if pos >= 2 {
            let bytes = text.as_bytes();
            let b0 = bytes[pos - 2];
            let b1 = bytes[pos - 1];
            if b0 == b' ' && b1.is_ascii_alphabetic() {
                search_from = pos + 2;
                continue;
            }
        }
        return &text[..pos + 1];
    }
    text
}

fn narrative_cause_fallback(i18n: &I18n, dimension: &str, severity: Severity) -> String {
    let severity_note = match severity {
        Severity::Critical | Severity::High => i18n.t("narrative-cause-suffix-high"),
        _ => "".to_string(),
    };
    let base = match dimension {
        "Accessibility" => i18n.t("narrative-cause-accessibility"),
        "SEO" => i18n.t("narrative-cause-seo"),
        "Performance" => i18n.t("narrative-cause-performance"),
        "Security" => i18n.t("narrative-cause-security"),
        "Mobile" => i18n.t("narrative-cause-mobile"),
        _ => i18n.t("narrative-cause-default"),
    };
    format!("{base}{severity_note}")
}

fn narrative_impact_fallback(i18n: &I18n, severity: Severity) -> String {
    match severity {
        Severity::Critical => i18n.t("narrative-impact-critical"),
        Severity::High => i18n.t("narrative-impact-high"),
        Severity::Medium => i18n.t("narrative-impact-medium"),
        Severity::Low => i18n.t("narrative-impact-low"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #902-5: the recommendation card may call a finding legally relevant
    /// only when the finding's own BFSG/EAA relevance says so; severity alone
    /// must not (an HTML-conformance finding is "Niedrig" on its own card).
    #[test]
    fn legal_sentence_follows_the_findings_own_bfsg_relevance() {
        for locale in ["de", "en"] {
            let i18n = I18n::new(locale).expect("locale loads");
            let impact = |dimension: &str, relevance: &str| {
                derive_business_impact(&i18n, "", dimension, Severity::High, None, 1, relevance)
            };
            let legal = i18n.t("impact-base-accessibility-exclude");
            assert_ne!(impact("HTML Conformance", "low"), legal, "{locale}");
            assert_ne!(impact("Accessibility", "low"), legal, "{locale}");
            assert_eq!(impact("Accessibility", "medium"), legal, "{locale}");
            assert_eq!(impact("Accessibility", "high"), legal, "{locale}");
            assert_eq!(impact("HTML Conformance", "medium"), legal, "{locale}");
        }
    }

    /// The action the plan shows for a rule, from the rule's own explanation.
    fn planned_action(i18n: &I18n, rule_id: &str) -> String {
        let recommendation = crate::output::explanations::get_explanation(rule_id)
            .expect("the rule has an explanation")
            .recommendation(i18n.locale() == "en");
        action_text(i18n, rule_id, &recommendation)
    }

    /// The words of a recommendation decide nothing: "role" in the fix of an
    /// invalid role is no landmark, "contrast" in the fix of a missing focus
    /// indicator is no text contrast, "keyboard" in the fix of a missing main
    /// region is no keyboard operation.
    #[test]
    fn action_follows_the_rule_not_the_words_of_its_recommendation() {
        for locale in ["de", "en"] {
            let i18n = I18n::new(locale).expect("locale loads");
            let own = |rule_id: &str| {
                crate::output::explanations::get_explanation(rule_id)
                    .unwrap()
                    .recommendation(locale == "en")
            };
            for rule_id in [
                "aria/role-invalid",
                "aria/role-abstract",
                "aria/tabpanel-missing",
                "aria/attribute-prohibited",
                "focus-visible",
                "focus/indicator-missing",
                "dialog/name-missing",
                "tables/name-missing",
                "links/used-as-button",
                "popover/target-invalid",
            ] {
                assert_eq!(planned_action(&i18n, rule_id), own(rule_id), "{locale}");
            }
            for (rule_id, key) in [
                ("landmarks/main-missing", "action-human-landmark"),
                ("landmarks/navigation-missing", "action-human-landmark"),
                ("landmarks/content-outside", "action-human-landmark"),
                ("svg/name-missing", "action-human-alt-text"),
                ("forms/title-only-label", "action-human-form-label"),
                ("headings/none", "action-human-heading"),
                ("headings/skip-level", "action-human-heading"),
                ("links/generic-name", "action-human-link-text"),
                ("document/title-missing", "action-human-page-title"),
                (
                    "keyboard/click-handler-not-focusable",
                    "action-human-keyboard",
                ),
                // Assigned correctly before as well.
                ("buttons/name-missing", "action-human-aria-label"),
                ("images/alt-missing", "action-human-alt-text"),
                ("contrast/text-insufficient", "action-human-contrast"),
                ("document/lang-missing", "action-human-lang-attr"),
            ] {
                assert_eq!(
                    planned_action(&i18n, rule_id),
                    i18n.t(key),
                    "{locale} {rule_id}"
                );
            }
        }
    }

    /// A finding without a recommendation has no action, whatever its rule.
    #[test]
    fn no_recommendation_no_action() {
        let i18n = I18n::new("en").expect("locale loads");
        assert_eq!(action_text(&i18n, "images/alt-missing", ""), "");
    }

    #[test]
    fn action_topics_name_each_taxonomy_rule_once_and_have_texts() {
        let mut seen = std::collections::HashSet::new();
        for topic in ACTION_TOPICS {
            for rule_id in topic.rule_ids {
                assert!(
                    crate::taxonomy::RuleLookup::by_id(rule_id).is_some(),
                    "{rule_id} is not in the taxonomy"
                );
                assert!(seen.insert(rule_id), "{rule_id} has two topics");
            }
            for key in [topic.action, topic.effect] {
                for en in [true, false] {
                    assert_ne!(crate::i18n::text(key, en), key);
                }
            }
        }
    }
}
