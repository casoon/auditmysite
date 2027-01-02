//! Cognitive and readability heuristics for review hints (#1465).
//!
//! Pure, deterministic helpers covering Stage-3 reading/comprehension barriers:
//! - Extended ALL-CAPS text blocks (ignores short acronyms like WCAG/BFSG/PDF)
//! - Long/nested sentences (average words per sentence threshold)
//! - Bare/generic form error messages lacking actionable guidance (WCAG 3.3.3)
//!
//! These signals are designed as non-verdict-blocking review hints so they
//! surface comprehension barriers without inflating false-positive fails.

/// Minimum alphabetic characters required before treating text as an extended
/// all-caps block (avoids flagging short acronyms like "WCAG", "BFSG", "PDF").
const MIN_ALL_CAPS_LETTERS: usize = 16;

/// Minimum word count required for an all-caps block.
const MIN_ALL_CAPS_WORDS: usize = 3;

/// Default threshold for average words per sentence in body copy.
pub const LONG_SENTENCE_AVG_THRESHOLD: f32 = 25.0;

/// Returns `true` when `text` is an extended ALL-CAPS phrase (at least 3 words
/// and 16 alphabetic characters, with every cased letter uppercase).
pub fn is_all_caps_text_block(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < MIN_ALL_CAPS_WORDS {
        return false;
    }
    let mut cased_letters = 0usize;
    let mut has_lowercase = false;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if ch.is_lowercase() {
                has_lowercase = true;
                break;
            }
            if ch.is_uppercase() {
                cased_letters += 1;
            }
        }
    }
    !has_lowercase && cased_letters >= MIN_ALL_CAPS_LETTERS
}

/// Computes `(sentence_count, average_words_per_sentence)` when `text` has at
/// least two sentences and exceeds `LONG_SENTENCE_AVG_THRESHOLD`.
pub fn long_sentence_hint(text: &str) -> Option<(usize, f32)> {
    let sentences: Vec<&str> = text
        .split(['.', '!', '?'])
        .map(str::trim)
        .filter(|s| s.split_whitespace().count() >= 3)
        .collect();
    if sentences.len() < 2 {
        return None;
    }
    let total_words: usize = sentences.iter().map(|s| s.split_whitespace().count()).sum();
    let avg = total_words as f32 / sentences.len() as f32;
    (avg > LONG_SENTENCE_AVG_THRESHOLD).then_some((sentences.len(), avg))
}

/// Known bare/generic form error messages (German and English) that do not
/// tell the user what went wrong or how to fix it (WCAG 3.3.3 review hint).
const GENERIC_FORM_ERRORS: &[&str] = &[
    "fehler",
    "error",
    "invalid",
    "ungültig",
    "ungueltig",
    "required",
    "pflichtfeld",
    "eingabefehler",
    "input error",
    "invalid input",
    "ungültige eingabe",
    "ungueltige eingabe",
    "bitte prüfen",
    "bitte pruefen",
    "please check",
    "something went wrong",
    "etwas ist schiefgelaufen",
];

/// Returns `true` if a form error message is too generic to explain how to
/// correct the input.
pub fn is_generic_form_error(message: &str) -> bool {
    let normalized = message
        .trim()
        .trim_end_matches(['.', '!', ':', '…'])
        .trim()
        .to_lowercase();
    if normalized.is_empty() {
        return true;
    }
    GENERIC_FORM_ERRORS.contains(&normalized.as_str())
}

/// Summary of readability review hints collected from body text blocks (#1465).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReadabilitySummary {
    /// Count of extended ALL-CAPS blocks (excludes short acronyms).
    pub all_caps_blocks: usize,
    /// Count of dense multi-sentence blocks exceeding `LONG_SENTENCE_AVG_THRESHOLD`.
    pub long_sentence_blocks: usize,
    /// Highest average words per sentence observed among flagged blocks.
    pub max_avg_words_per_sentence: f32,
}

/// Evaluates a slice of visible text blocks (e.g. nav labels, headings,
/// paragraphs) using `is_all_caps_text_block` and `long_sentence_hint`.
pub fn summarize_text_blocks(blocks: &[&str]) -> ReadabilitySummary {
    let mut summary = ReadabilitySummary::default();
    for block in blocks {
        if is_all_caps_text_block(block) {
            summary.all_caps_blocks += 1;
        }
        if let Some((_, avg)) = long_sentence_hint(block) {
            summary.long_sentence_blocks += 1;
            if avg > summary.max_avg_words_per_sentence {
                summary.max_avg_words_per_sentence = avg;
            }
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_caps_flags_extended_phrases_but_not_acronyms() {
        assert!(is_all_caps_text_block("BARRIEREFREIE WERKZEUGE ANZEIGEN"));
        assert!(is_all_caps_text_block("TEXT VERGRÖSSERN UND VERKLEINERN"));
        assert!(!is_all_caps_text_block("WCAG 2.2 AA"));
        assert!(!is_all_caps_text_block("PDF BFSG"));
        assert!(!is_all_caps_text_block("Barrierefreie Werkzeuge"));
    }

    #[test]
    fn long_sentence_hint_flags_dense_body_copy() {
        let dense = "Dies ist ein sehr langer und verschachtelter Satz mit zahlreichen Nebensätzen die das Lesen für viele Menschen mit Leseschwäche oder kognitiven Einschränkungen deutlich erschweren können und viel Konzentration erfordern. Und hier folgt noch ein zweiter ebenso langer und unnötig komplizierter Satz der ohne Punkt und Pause über viele weitere Wörter hinweg durchläuft bevor er endlich endet.";
        let hint = long_sentence_hint(dense);
        assert!(hint.is_some());
        let (count, avg) = hint.unwrap();
        assert_eq!(count, 2);
        assert!(avg > LONG_SENTENCE_AVG_THRESHOLD);

        let clear = "Das ist kurz. Jeder versteht diesen Satz sofort. So liest es sich gut.";
        assert!(long_sentence_hint(clear).is_none());
    }

    #[test]
    fn generic_form_errors_are_detected_in_de_and_en() {
        for msg in [
            "Fehler",
            "Error!",
            "Invalid",
            "Ungültig.",
            "Pflichtfeld",
            "Required",
            "Something went wrong.",
            "",
        ] {
            assert!(is_generic_form_error(msg), "expected generic: {msg:?}");
        }
        for msg in [
            "Bitte geben Sie eine gültige E-Mail-Adresse mit @ ein.",
            "Password must contain at least 12 characters.",
        ] {
            assert!(!is_generic_form_error(msg), "expected actionable: {msg:?}");
        }
    }

    #[test]
    fn summarize_text_blocks_aggregates_all_caps_and_long_sentences() {
        let blocks = [
            "BARRIEREFREIE WERKZEUGE ANZEIGEN",
            "WCAG 2.2 AA",
            "Dies ist ein sehr langer und verschachtelter Satz mit zahlreichen Nebensätzen die das Lesen für viele Menschen mit Leseschwäche oder kognitiven Einschränkungen deutlich erschweren können und viel Konzentration erfordern. Und hier folgt noch ein zweiter ebenso langer und unnötig komplizierter Satz der ohne Punkt und Pause über viele weitere Wörter hinweg durchläuft bevor er endlich endet.",
            "Kurzer Satz. Leicht lesbar.",
        ];
        let s = summarize_text_blocks(&blocks);
        assert_eq!(s.all_caps_blocks, 1);
        assert_eq!(s.long_sentence_blocks, 1);
        assert!(s.max_avg_words_per_sentence > LONG_SENTENCE_AVG_THRESHOLD);
    }
}
