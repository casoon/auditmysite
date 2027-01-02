//! Accessibility analysis module
//!
//! Erhebung im Browser: AXTree über CDP einsammeln, Fokus und Stile dazu, und
//! die Aufnahme daraus bauen. Baum, Aufnahme, Differenz und Lesereihenfolge
//! selbst sind **Berechnung** und liegen im Crate
//! [`a11y_perception`](https://crates.io/crates/a11y-perception); hier stehen
//! nur noch die Wege, auf denen die Daten hereinkommen.

pub mod accname_diff;
pub(crate) mod code_gen;
pub mod dom_document;
mod element_capture;
mod enrichment;
mod extractor;
pub(crate) mod js_helpers;
pub mod probes;
pub mod readability;
pub mod snapshot;

pub use a11y_perception::{AXNode, AXProperty, AXTree, AXValue, NameSource, RelatedNode};
pub use a11y_perception::{AXSnapshot, FocusIndicatorStatus, FocusSnapshot, Rect};
pub use a11y_perception::{AXTreeDiff, FocusMove, PropertyChange};
pub use accname_diff::{
    case_only_candidates as accname_case_only_candidates, compare as compare_accname,
    compare_with_text_transform as compare_accname_with_text_transform, AccnameCorpus, AccnameDiff,
    PageFailure as AccnamePageFailure, DEFAULT_MAX_SAMPLES,
};
pub use dom_document::{
    build_document, fetch_dom_capture, fetch_dom_capture_with_probes, fetch_dom_document,
    fetch_dom_document_with_layout, fetch_stylesheets, CdpDocument, DomCapture, LayoutStyles,
    RenderedCdpDocument,
};
pub use element_capture::{capture_element_evidence, ElementEvidenceBudget, MAX_ELEMENT_CROPS};
pub use enrichment::enrich_violations_with_page;
pub(crate) use enrichment::{element_path, is_page_level_placeholder_node_id};
pub use extractor::{
    extract_ax_tree, extract_ax_tree_with_name_sources, extract_frame_ax_tree, ChromeNameSources,
};
pub use probes::{FocusMeasure, ProbeCounts, ProbeNote, ProbeSelection, Probes};
pub use snapshot::capture as capture_snapshot;
