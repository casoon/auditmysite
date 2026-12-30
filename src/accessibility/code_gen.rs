//! Code fix generation — produces `suggested_code` for WCAG violations.
//!
//! [`CODE_FIXES`] says for each rule id whether and how its fix is written as
//! code; the element's outer HTML becomes the corrected element.

/// Maximum length of the html_snippet stored on a Violation.
/// Longer outer HTML is truncated with an ellipsis.
pub(crate) const HTML_SNIPPET_MAX: usize = 500;

/// Truncate outer HTML to [`HTML_SNIPPET_MAX`] characters.
pub(crate) fn truncate_html(html: String) -> String {
    if html.len() <= HTML_SNIPPET_MAX {
        return html;
    }
    let boundary = html
        .char_indices()
        .take_while(|(i, _)| *i <= HTML_SNIPPET_MAX)
        .last()
        .map(|(i, _)| i)
        .unwrap_or(0);
    format!("{}…", &html[..boundary])
}

/// How the fix of a rule is written as code.
#[derive(Clone, Copy)]
enum CodeFix {
    /// The same code whatever the element looks like.
    Template(&'static str),
    /// An attribute on the element itself.
    Attribute(&'static str, &'static str),
    /// The `alt` of an image: a description, or empty for an ornament.
    ImageAlt,
    /// A `<label>` in front of the native form field.
    FieldLabel,
    /// The `autocomplete` token, where the field's type names it.
    Autocomplete,
    /// Keyboard access for an element with a click handler.
    ClickHandler,
}

/// The rules with a code fix, by taxonomy rule id. A rule is only listed when
/// the corrected markup follows from the element: a link purpose, a contrast
/// or a correct role cannot be read off it, and a placeholder there would be
/// as wrong as the finding (#QA-039).
const CODE_FIXES: &[(&str, CodeFix)] = &[
    ("images/alt-missing", CodeFix::ImageAlt),
    (
        "images/area-alt-missing",
        CodeFix::Attribute("alt", "Description"),
    ),
    (
        "images/input-alt-missing",
        CodeFix::Attribute("alt", "Description"),
    ),
    (
        "images/role-img-name-missing",
        CodeFix::Attribute("aria-label", "Description"),
    ),
    (
        "names/indicator-name-missing",
        CodeFix::Attribute("aria-label", "Description"),
    ),
    (
        "objects/alt-missing",
        CodeFix::Attribute("aria-label", "Description"),
    ),
    (
        "svg/name-missing",
        CodeFix::Template(
            "<!-- Decorative (icon next to visible text): -->\n\
             <svg aria-hidden=\"true\">…</svg>\n\n\
             <!-- Informative (standalone image without text context): -->\n\
             <svg role=\"img\" aria-label=\"Description\"><title>Description</title>…</svg>",
        ),
    ),
    ("document-title", PAGE_TITLE),
    ("document/title-empty", PAGE_TITLE),
    ("document/title-missing", PAGE_TITLE),
    ("document/lang-missing", PAGE_LANG),
    ("html-has-lang", PAGE_LANG),
    (
        "buttons/name-missing",
        CodeFix::Attribute("aria-label", "What the button does"),
    ),
    ("names/required-missing", CodeFix::FieldLabel),
    ("forms/label-missing", CodeFix::FieldLabel),
    ("forms/autocomplete-invalid", CodeFix::Autocomplete),
    (
        "keyboard/click-handler-not-focusable",
        CodeFix::ClickHandler,
    ),
    (
        "keyboard/scrollable-region-not-focusable",
        CodeFix::Attribute("tabindex", "0"),
    ),
];

const PAGE_TITLE: CodeFix = CodeFix::Template("<title>Descriptive page title</title>");
/// The language of the content is not known here, so the code says to set it.
const PAGE_LANG: CodeFix =
    CodeFix::Template("<!-- lang: the language of the page content --><html lang=\"en\">");

fn code_fix(rule_id: &str) -> Option<CodeFix> {
    CODE_FIXES
        .iter()
        .find(|(id, _)| *id == rule_id)
        .map(|(_, fix)| *fix)
}

/// Whether the code fix of a rule is made from the element's outer HTML.
pub(crate) fn reads_element(rule_id: &str) -> bool {
    code_fix(rule_id).is_some_and(|fix| !matches!(fix, CodeFix::Template(_)))
}

/// Generate a concrete `suggested_code` string for a WCAG violation.
///
/// # Arguments
/// * `rule_id` – taxonomy rule id, e.g. `"images/alt-missing"`.
/// * `html` – Outer HTML of the problematic element, if available.
/// * `ornament` – The element is an image too small to be described
///   (`js/is_ornament.js`).
pub(crate) fn generate_suggested_code(
    rule_id: &str,
    html: Option<&str>,
    ornament: bool,
) -> Option<String> {
    let code = match (code_fix(rule_id)?, html) {
        (CodeFix::Template(code), _) => code.to_string(),
        (_, None) => return None,
        (CodeFix::Attribute(name, value), Some(html)) => set_attribute(html, name, value),
        (CodeFix::ImageAlt, Some(html)) => {
            let alt = if ornament { "" } else { "Image description" };
            set_attribute(html, "alt", alt)
        }
        (CodeFix::FieldLabel, Some(html)) => label_field(html)?,
        (CodeFix::Autocomplete, Some(html)) => {
            let field_type = attribute(html, "type")?.1;
            let token = ["email", "tel", "url"]
                .into_iter()
                .find(|token| field_type.eq_ignore_ascii_case(token))?;
            set_attribute(html, "autocomplete", token)
        }
        (CodeFix::ClickHandler, Some(html)) => format!(
            "<!-- Add tabindex=\"0\" and a keydown handler to make this element keyboard-operable -->\n{}",
            set_attribute(html, "tabindex", "0")
        ),
    };
    Some(truncate_html(code))
}

/// A `<label>` for a native form field; an ARIA widget cannot take one.
fn label_field(html: &str) -> Option<String> {
    if !matches!(
        &html[..tag_name_end(html)],
        "<input" | "<select" | "<textarea"
    ) {
        return None;
    }
    let value = |name| {
        attribute(html, name)
            .map(|(_, value)| value)
            .filter(|value| !value.trim().is_empty())
    };
    let id = value("id").or_else(|| value("name")).unwrap_or("field-id");
    Some(format!(
        "<label for=\"{id}\">Field label</label>\n{}",
        set_attribute(html, "id", id)
    ))
}

// ─── HTML attribute helpers ───────────────────────────────────────────────────
//
// The HTML comes from `DOM.getOuterHTML`: tag names in lower case, every
// attribute written as ` name="value"` with the quotes in the value escaped.

/// Where the tag name of the element ends.
fn tag_name_end(html: &str) -> usize {
    html.find([' ', '>']).unwrap_or(html.len())
}

/// An attribute of the element's own tag: its range with the leading space,
/// and its value.
pub(super) fn attribute<'a>(
    html: &'a str,
    name: &str,
) -> Option<(std::ops::Range<usize>, &'a str)> {
    let mut start = tag_name_end(html);
    while html[start..].starts_with(' ') {
        let value = start + html[start..].find("=\"")? + 2;
        let end = value + html[value..].find('"')?;
        if html[start + 1..value - 2].eq_ignore_ascii_case(name) {
            return Some((start..end + 1, &html[value..end]));
        }
        start = end + 1;
    }
    None
}

/// Set `name="value"` on the element, in place of the attribute it has. It is
/// written right behind the tag name, where neither a long `src` nor the cut
/// of [`truncate_html`] hides it.
fn set_attribute(html: &str, name: &str, value: &str) -> String {
    let mut rest = html.to_string();
    if let Some((range, _)) = attribute(html, name) {
        rest.replace_range(range, "");
    }
    rest.insert_str(tag_name_end(html), &format!(" {name}=\"{value}\""));
    rest
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn code(rule_id: &str, html: &str) -> String {
        generate_suggested_code(rule_id, Some(html), false)
            .unwrap_or_else(|| panic!("{rule_id}: none"))
    }

    /// A rule id that is renamed or removed must not leave its fix unreachable.
    #[test]
    fn every_code_fix_names_a_taxonomy_rule_once() {
        let mut seen = std::collections::HashSet::new();
        for (rule_id, _) in CODE_FIXES {
            assert!(
                crate::taxonomy::RuleLookup::by_id(rule_id).is_some(),
                "{rule_id} is not in the taxonomy"
            );
            assert!(seen.insert(rule_id), "{rule_id} is listed twice");
        }
    }

    #[test]
    fn missing_alt_is_added_to_the_image() {
        assert_eq!(
            code("images/alt-missing", r#"<img src="/a>b.jpg" class="hero">"#),
            r#"<img alt="Image description" src="/a>b.jpg" class="hero">"#
        );
    }

    /// A border graphic is not described but left out (#1435). Only an image
    /// takes the empty `alt`: the name of an image button stays a description.
    #[test]
    fn an_ornament_gets_an_empty_alt() {
        assert_eq!(
            generate_suggested_code(
                "images/alt-missing",
                Some(r#"<img src="./img/border_top.gif">"#),
                true
            )
            .as_deref(),
            Some(r#"<img alt="" src="./img/border_top.gif">"#)
        );
        assert_eq!(
            generate_suggested_code(
                "images/input-alt-missing",
                Some(r#"<input type="image" src="/go.gif">"#),
                true
            )
            .as_deref(),
            Some(r#"<input alt="Description" type="image" src="/go.gif">"#)
        );
    }

    /// The attribute the rule complains about is replaced, not left as it is;
    /// `data-alt` is another attribute.
    #[test]
    fn a_blank_attribute_is_replaced() {
        assert_eq!(
            code(
                "images/alt-missing",
                r#"<img data-alt="x" alt=" " src="/a.jpg">"#
            ),
            r#"<img alt="Image description" data-alt="x" src="/a.jpg">"#
        );
        assert_eq!(
            code(
                "buttons/name-missing",
                r#"<button aria-label=""><svg></svg></button>"#
            ),
            r#"<button aria-label="What the button does"><svg></svg></button>"#
        );
    }

    #[test]
    fn a_long_source_does_not_hide_the_fix() {
        let html = format!(r#"<img src="data:image/png;base64,{}">"#, "A".repeat(900));
        let code = code("images/alt-missing", &html);
        assert!(
            code.starts_with(r#"<img alt="Image description" "#),
            "{code}"
        );
        assert!(code.ends_with('…'), "{code}");
    }

    #[test]
    fn label_names_the_field_by_its_id_or_name() {
        assert_eq!(
            code("forms/label-missing", r#"<input id="mail" type="email">"#),
            "<label for=\"mail\">Field label</label>\n<input id=\"mail\" type=\"email\">"
        );
        assert_eq!(
            code(
                "forms/label-missing",
                r#"<select name="land"><option id="de"></option></select>"#
            ),
            "<label for=\"land\">Field label</label>\n\
             <select id=\"land\" name=\"land\"><option id=\"de\"></option></select>"
        );
        // A label does not name a custom widget.
        assert_eq!(
            generate_suggested_code(
                "names/required-missing",
                Some(r#"<div role="switch" tabindex="0"></div>"#),
                false
            ),
            None
        );
    }

    #[test]
    fn autocomplete_follows_the_field_type_and_is_never_guessed() {
        assert_eq!(
            code(
                "forms/autocomplete-invalid",
                r#"<input type="tel" autocomplete="phone">"#
            ),
            r#"<input autocomplete="tel" type="tel">"#
        );
        assert_eq!(
            generate_suggested_code(
                "forms/autocomplete-invalid",
                Some(r#"<input type="text" autocomplete="vorname">"#),
                false
            ),
            None
        );
    }

    #[test]
    fn page_level_fixes_need_no_element() {
        for (rule_id, tag) in [
            ("document/title-missing", "<title>"),
            ("document/lang-missing", "<html lang="),
        ] {
            assert!(!reads_element(rule_id));
            assert!(generate_suggested_code(rule_id, None, false)
                .unwrap()
                .contains(tag));
        }
    }

    /// Rules of a criterion that has other rules with a code fix: an invalid
    /// role on a button is not repaired by a name.
    #[test]
    fn a_rule_without_a_code_fix_gets_none() {
        for rule_id in [
            "aria/role-invalid",
            "links/name-missing",
            "links/generic-name",
            "contrast/text-insufficient",
        ] {
            assert_eq!(
                generate_suggested_code(rule_id, Some("<button role=\"buton\">Go</button>"), false),
                None,
                "{rule_id}"
            );
        }
    }

    #[test]
    fn truncate_long_html() {
        let long = "x".repeat(600);
        let result = truncate_html(long);
        assert!(result.len() <= HTML_SNIPPET_MAX + 4); // ellipsis is multi-byte
    }
}
