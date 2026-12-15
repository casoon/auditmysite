//! EN 301 549 (chapter 9, "Web") clause mapping.
//!
//! Promotes the WCAG↔EN table that used to live only inside
//! `screen_reader::bfsg` (a thin wrapper over this module, removed in #938)
//! into a canonical module: all 55 WCAG 2.2 A/AA success criteria mapped 1:1
//! onto their EN 301 549 V4.1.1 chapter-9 clause
//! number (`9.x.y.z` mirrors WCAG `x.y.z`), with English/German titles, plus a
//! pure per-clause status roll-up over `NormalizedFinding`s.
//!
//! Verified against the published EN 301 549 V4.1.1 (2026-09), clause 9: it
//! requires WCAG 2.2 Level A/AA and keeps the WCAG numbering, with "Void"
//! placeholders for numbers WCAG no longer uses (9.4.1.1 Parsing was removed
//! in WCAG 2.2). The three WCAG 2.2 Level AAA criteria (2.4.12, 2.4.13,
//! 3.3.9) have no normative clause; they appear only in the informative
//! clause 9.5 (Table 9.1) and so stay outside this table.
//!
//! This module holds the static table only. The per-finding roll-up
//! (`derive_annex`, `derive_batch_rollup`) lives in `audit::annex::en301549`;
//! it produces technical evidence only — never a Barrierefreiheitserklärung.

/// EN 301 549 edition this mapping targets. V4.1.1 requires WCAG 2.2 A/AA in
/// chapter 9 ("Web"). Every V3.2.1 (WCAG 2.1) clause number is unchanged in
/// V4.1.1 except 9.4.1.1 (Parsing), which is now void; V4.1.1 adds 9.2.4.11,
/// 9.2.5.7, 9.2.5.8, 9.3.2.6, 9.3.3.7 and 9.3.3.8. A later edition is tracked
/// via a version bump here, not by editing this table in place.
pub const EN301549_VERSION: &str = "EN 301 549 V4.1.1 (2026-09)";

/// Version of this table's own derivation logic/shape (not the standard
/// edition — see `EN301549_VERSION`). Bump when `EN301549_WEB_CLAUSES` or the
/// `derive_annex` status semantics change in a way consumers should notice.
pub const EN301549_MAPPING_VERSION: u32 = 2;

/// Cautious, non-legal-conclusion disclaimer shown with the EN 301 549 annex
/// (JSON `en301549_annex.disclaimer` and the PDF annex callout). Single
/// source of truth for both output layers — do not duplicate this text
/// elsewhere. No statutory citations, no "compliant"/conformity claims — a
/// scope-of-testing disclosure only, in the same spirit as (and reusing the
/// exact established wording of) `narrative-next-steps-callout-body` in
/// `locales/{de,en}/report.ftl` ("manual audit with assistive technologies
/// (screen reader, keyboard navigation)"), so this isn't a second,
/// differently-worded version of a disclaimer this project already makes
/// elsewhere in the report.
pub const EN301549_DISCLAIMER_DE: &str = "Diese Übersicht ist keine Barrierefreiheitserklärung und ersetzt keine solche. Sie deckt ausschließlich den automatisch prüfbaren Teil von EN 301 549, Kapitel 9 (Web), im geprüften Umfang ab. Kriterien mit manuellem Prüfbedarf sowie die Kapitel 5–8 und 10–13 wurden nicht bewertet. Für eine vollständige Barrierefreiheits-Prüfung ist ergänzend ein manueller Audit mit assistiven Technologien (Screenreader, Tastaturnavigation) erforderlich. Die Angaben können als technische Zuarbeit für eine Erklärung dienen.";

/// English equivalent of `EN301549_DISCLAIMER_DE`, sentence-for-sentence —
/// no added claims beyond the German draft.
pub const EN301549_DISCLAIMER_EN: &str = "This overview is not an accessibility statement and does not replace one. It covers only the automatically testable part of EN 301 549, chapter 9 (Web), within the audited scope. Criteria requiring manual review, as well as chapters 5\u{2013}8 and 10\u{2013}13, were not assessed. A complete accessibility verification additionally requires a manual audit with assistive technologies (screen reader, keyboard navigation). This information can serve as technical input for drafting a statement.";

/// One WCAG 2.2 A/AA success criterion mapped onto its EN 301 549 clause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct En301549Clause {
    /// WCAG success criterion id, e.g. `"1.1.1"`.
    pub wcag: &'static str,
    /// EN 301 549 clause number, always `"9." + wcag` for the Web chapter.
    pub en_clause: &'static str,
    /// WCAG conformance level: `"A"` or `"AA"`.
    pub wcag_level: &'static str,
    /// Official English WCAG 2.2 success criterion title.
    pub title_en: &'static str,
    /// German success criterion title (BIK/DIAS WCAG 2.1 translation; the
    /// six criteria new in WCAG 2.2 follow the authorised German translation
    /// of WCAG 2.2).
    pub title_de: &'static str,
}

/// All 55 WCAG 2.2 Level A (31) / Level AA (24) success criteria, in WCAG
/// numeric order, mapped onto EN 301 549 V4.1.1 clause 9.
pub const EN301549_WEB_CLAUSES: &[En301549Clause] = &[
    En301549Clause {
        wcag: "1.1.1",
        en_clause: "9.1.1.1",
        wcag_level: "A",
        title_en: "Non-text Content",
        title_de: "Nicht-Text-Inhalt",
    },
    En301549Clause {
        wcag: "1.2.1",
        en_clause: "9.1.2.1",
        wcag_level: "A",
        title_en: "Audio-only and Video-only (Prerecorded)",
        title_de: "Nur Audio oder nur Video (aufgezeichnet)",
    },
    En301549Clause {
        wcag: "1.2.2",
        en_clause: "9.1.2.2",
        wcag_level: "A",
        title_en: "Captions (Prerecorded)",
        title_de: "Untertitel (aufgezeichnet)",
    },
    En301549Clause {
        wcag: "1.2.3",
        en_clause: "9.1.2.3",
        wcag_level: "A",
        title_en: "Audio Description or Media Alternative (Prerecorded)",
        title_de: "Audiodeskription oder Medienalternative (aufgezeichnet)",
    },
    En301549Clause {
        wcag: "1.2.4",
        en_clause: "9.1.2.4",
        wcag_level: "AA",
        title_en: "Captions (Live)",
        title_de: "Untertitel (live)",
    },
    En301549Clause {
        wcag: "1.2.5",
        en_clause: "9.1.2.5",
        wcag_level: "AA",
        title_en: "Audio Description (Prerecorded)",
        title_de: "Audiodeskription (aufgezeichnet)",
    },
    En301549Clause {
        wcag: "1.3.1",
        en_clause: "9.1.3.1",
        wcag_level: "A",
        title_en: "Info and Relationships",
        title_de: "Informationen und Beziehungen",
    },
    En301549Clause {
        wcag: "1.3.2",
        en_clause: "9.1.3.2",
        wcag_level: "A",
        title_en: "Meaningful Sequence",
        title_de: "Sinnvolle Reihenfolge",
    },
    En301549Clause {
        wcag: "1.3.3",
        en_clause: "9.1.3.3",
        wcag_level: "A",
        title_en: "Sensory Characteristics",
        title_de: "Sensorische Eigenschaften",
    },
    En301549Clause {
        wcag: "1.3.4",
        en_clause: "9.1.3.4",
        wcag_level: "AA",
        title_en: "Orientation",
        title_de: "Ausrichtung",
    },
    En301549Clause {
        wcag: "1.3.5",
        en_clause: "9.1.3.5",
        wcag_level: "AA",
        title_en: "Identify Input Purpose",
        title_de: "Eingabezweck erkennen",
    },
    En301549Clause {
        wcag: "1.4.1",
        en_clause: "9.1.4.1",
        wcag_level: "A",
        title_en: "Use of Color",
        title_de: "Verwendung von Farbe",
    },
    En301549Clause {
        wcag: "1.4.2",
        en_clause: "9.1.4.2",
        wcag_level: "A",
        title_en: "Audio Control",
        title_de: "Kontrolle des Tons",
    },
    En301549Clause {
        wcag: "1.4.3",
        en_clause: "9.1.4.3",
        wcag_level: "AA",
        title_en: "Contrast (Minimum)",
        title_de: "Kontrast (Minimum)",
    },
    En301549Clause {
        wcag: "1.4.4",
        en_clause: "9.1.4.4",
        wcag_level: "AA",
        title_en: "Resize Text",
        title_de: "Textgröße ändern",
    },
    En301549Clause {
        wcag: "1.4.5",
        en_clause: "9.1.4.5",
        wcag_level: "AA",
        title_en: "Images of Text",
        title_de: "Als Bild dargestellter Text",
    },
    En301549Clause {
        wcag: "1.4.10",
        en_clause: "9.1.4.10",
        wcag_level: "AA",
        title_en: "Reflow",
        title_de: "Textumfluss",
    },
    En301549Clause {
        wcag: "1.4.11",
        en_clause: "9.1.4.11",
        wcag_level: "AA",
        title_en: "Non-text Contrast",
        title_de: "Kontraste von Nicht-Text-Inhalten",
    },
    En301549Clause {
        wcag: "1.4.12",
        en_clause: "9.1.4.12",
        wcag_level: "AA",
        title_en: "Text Spacing",
        title_de: "Abstände von Text",
    },
    En301549Clause {
        wcag: "1.4.13",
        en_clause: "9.1.4.13",
        wcag_level: "AA",
        title_en: "Content on Hover or Focus",
        title_de: "Inhalt bei Hover oder Fokus",
    },
    En301549Clause {
        wcag: "2.1.1",
        en_clause: "9.2.1.1",
        wcag_level: "A",
        title_en: "Keyboard",
        title_de: "Tastatur",
    },
    En301549Clause {
        wcag: "2.1.2",
        en_clause: "9.2.1.2",
        wcag_level: "A",
        title_en: "No Keyboard Trap",
        title_de: "Keine Tastaturfalle",
    },
    En301549Clause {
        wcag: "2.1.4",
        en_clause: "9.2.1.4",
        wcag_level: "A",
        title_en: "Character Key Shortcuts",
        title_de: "Zeichenbasierte Tastenkombinationen",
    },
    En301549Clause {
        wcag: "2.2.1",
        en_clause: "9.2.2.1",
        wcag_level: "A",
        title_en: "Timing Adjustable",
        title_de: "Zeitlimits anpassbar",
    },
    En301549Clause {
        wcag: "2.2.2",
        en_clause: "9.2.2.2",
        wcag_level: "A",
        title_en: "Pause, Stop, Hide",
        title_de: "Pausieren, Beenden, Ausblenden",
    },
    En301549Clause {
        wcag: "2.3.1",
        en_clause: "9.2.3.1",
        wcag_level: "A",
        title_en: "Three Flashes or Below Threshold",
        title_de: "Schwellenwert von drei Blitzen oder darunter",
    },
    En301549Clause {
        wcag: "2.4.1",
        en_clause: "9.2.4.1",
        wcag_level: "A",
        title_en: "Bypass Blocks",
        title_de: "Bereiche überspringen",
    },
    En301549Clause {
        wcag: "2.4.2",
        en_clause: "9.2.4.2",
        wcag_level: "A",
        title_en: "Page Titled",
        title_de: "Seite hat Titel",
    },
    En301549Clause {
        wcag: "2.4.3",
        en_clause: "9.2.4.3",
        wcag_level: "A",
        title_en: "Focus Order",
        title_de: "Fokus-Reihenfolge",
    },
    En301549Clause {
        wcag: "2.4.4",
        en_clause: "9.2.4.4",
        wcag_level: "A",
        title_en: "Link Purpose (In Context)",
        title_de: "Linkzweck (im Kontext)",
    },
    En301549Clause {
        wcag: "2.4.5",
        en_clause: "9.2.4.5",
        wcag_level: "AA",
        title_en: "Multiple Ways",
        title_de: "Mehrere Wege",
    },
    En301549Clause {
        wcag: "2.4.6",
        en_clause: "9.2.4.6",
        wcag_level: "AA",
        title_en: "Headings and Labels",
        title_de: "Überschriften und Beschriftungen",
    },
    En301549Clause {
        wcag: "2.4.7",
        en_clause: "9.2.4.7",
        wcag_level: "AA",
        title_en: "Focus Visible",
        title_de: "Fokus sichtbar",
    },
    En301549Clause {
        wcag: "2.4.11",
        en_clause: "9.2.4.11",
        wcag_level: "AA",
        title_en: "Focus Not Obscured (Minimum)",
        title_de: "Fokus nicht verdeckt (Minimum)",
    },
    En301549Clause {
        wcag: "2.5.1",
        en_clause: "9.2.5.1",
        wcag_level: "A",
        title_en: "Pointer Gestures",
        title_de: "Zeigergesten",
    },
    En301549Clause {
        wcag: "2.5.2",
        en_clause: "9.2.5.2",
        wcag_level: "A",
        title_en: "Pointer Cancellation",
        title_de: "Abbruch von Zeigerfunktionen",
    },
    En301549Clause {
        wcag: "2.5.3",
        en_clause: "9.2.5.3",
        wcag_level: "A",
        title_en: "Label in Name",
        title_de: "Beschriftung im Namen",
    },
    En301549Clause {
        wcag: "2.5.4",
        en_clause: "9.2.5.4",
        wcag_level: "A",
        title_en: "Motion Actuation",
        title_de: "Bewegungsaktivierung",
    },
    En301549Clause {
        wcag: "2.5.7",
        en_clause: "9.2.5.7",
        wcag_level: "AA",
        title_en: "Dragging Movements",
        title_de: "Ziehbewegungen",
    },
    En301549Clause {
        wcag: "2.5.8",
        en_clause: "9.2.5.8",
        wcag_level: "AA",
        title_en: "Target Size (Minimum)",
        title_de: "Zielgröße (Minimum)",
    },
    En301549Clause {
        wcag: "3.1.1",
        en_clause: "9.3.1.1",
        wcag_level: "A",
        title_en: "Language of Page",
        title_de: "Sprache der Seite",
    },
    En301549Clause {
        wcag: "3.1.2",
        en_clause: "9.3.1.2",
        wcag_level: "AA",
        title_en: "Language of Parts",
        title_de: "Sprache von Teilen",
    },
    En301549Clause {
        wcag: "3.2.1",
        en_clause: "9.3.2.1",
        wcag_level: "A",
        title_en: "On Focus",
        title_de: "Bei Fokus",
    },
    En301549Clause {
        wcag: "3.2.2",
        en_clause: "9.3.2.2",
        wcag_level: "A",
        title_en: "On Input",
        title_de: "Bei Eingabe",
    },
    En301549Clause {
        wcag: "3.2.3",
        en_clause: "9.3.2.3",
        wcag_level: "AA",
        title_en: "Consistent Navigation",
        title_de: "Konsistente Navigation",
    },
    En301549Clause {
        wcag: "3.2.4",
        en_clause: "9.3.2.4",
        wcag_level: "AA",
        title_en: "Consistent Identification",
        title_de: "Konsistente Identifikation",
    },
    En301549Clause {
        wcag: "3.2.6",
        en_clause: "9.3.2.6",
        wcag_level: "A",
        title_en: "Consistent Help",
        title_de: "Konsistente Hilfe",
    },
    En301549Clause {
        wcag: "3.3.1",
        en_clause: "9.3.3.1",
        wcag_level: "A",
        title_en: "Error Identification",
        title_de: "Fehlererkennung",
    },
    En301549Clause {
        wcag: "3.3.2",
        en_clause: "9.3.3.2",
        wcag_level: "A",
        title_en: "Labels or Instructions",
        title_de: "Beschriftungen oder Anweisungen",
    },
    En301549Clause {
        wcag: "3.3.3",
        en_clause: "9.3.3.3",
        wcag_level: "AA",
        title_en: "Error Suggestion",
        title_de: "Fehlerhinweis",
    },
    En301549Clause {
        wcag: "3.3.4",
        en_clause: "9.3.3.4",
        wcag_level: "AA",
        title_en: "Error Prevention (Legal, Financial, Data)",
        title_de: "Fehlervermeidung (rechtlich, finanziell, Daten)",
    },
    En301549Clause {
        wcag: "3.3.7",
        en_clause: "9.3.3.7",
        wcag_level: "A",
        title_en: "Redundant Entry",
        title_de: "Redundante Eingabe",
    },
    En301549Clause {
        wcag: "3.3.8",
        en_clause: "9.3.3.8",
        wcag_level: "AA",
        title_en: "Accessible Authentication (Minimum)",
        title_de: "Barrierefreie Authentifizierung (Minimum)",
    },
    En301549Clause {
        wcag: "4.1.2",
        en_clause: "9.4.1.2",
        wcag_level: "A",
        title_en: "Name, Role, Value",
        title_de: "Name, Rolle, Wert",
    },
    En301549Clause {
        wcag: "4.1.3",
        en_clause: "9.4.1.3",
        wcag_level: "AA",
        title_en: "Status Messages",
        title_de: "Statusmeldungen",
    },
];

/// EN 301 549 chapters outside "Web" (clause 9) — never assessed by this
/// tool, which audits web content only. Listed by chapter number so the
/// annex names the boundary of its own scope instead of implying full
/// EN 301 549 coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfScopeChapter {
    pub chapter: &'static str,
    pub title_en: &'static str,
    pub title_de: &'static str,
}

pub const OUT_OF_SCOPE_CHAPTERS: &[OutOfScopeChapter] = &[
    OutOfScopeChapter {
        chapter: "5",
        title_en: "Generic requirements",
        title_de: "Allgemeine Anforderungen",
    },
    OutOfScopeChapter {
        chapter: "6",
        title_en: "ICT supporting real-time bidirectional communication",
        title_de: "IKT zur Unterstützung bidirektionaler Echtzeitkommunikation",
    },
    OutOfScopeChapter {
        chapter: "7",
        title_en: "ICT with video capabilities",
        title_de: "IKT mit Videofunktionen",
    },
    OutOfScopeChapter {
        chapter: "8",
        title_en: "Hardware",
        title_de: "Hardware",
    },
    OutOfScopeChapter {
        chapter: "10",
        title_en: "Non-web documents",
        title_de: "Nicht-Web-Dokumente",
    },
    OutOfScopeChapter {
        chapter: "11",
        title_en: "Non-web software",
        title_de: "Nicht-Web-Software",
    },
    OutOfScopeChapter {
        chapter: "12",
        title_en: "Information about products and services",
        title_de: "Informationen zu Produkten und Dienstleistungen",
    },
    OutOfScopeChapter {
        chapter: "13",
        title_en: "ICT providing relay or emergency service access",
        title_de: "IKT, die Relay- oder Notfalldienste bereitstellt",
    },
];
