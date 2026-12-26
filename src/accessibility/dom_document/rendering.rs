//! [`RenderedCdpDocument`]: ein [`CdpDocument`] mit Tier 3 ([`Rendering`])
//! aus den [`LayoutStyles`] des Snapshots, dazu die Kästen für den visuellen
//! Audit.

use std::collections::HashMap;

use a11y_dom::{
    ArenaNode, Backdrop, BoxTransform, ColorPairs, ComputedStyle, Document, FocusCover, Layout,
    MediaPlayback, NameSource as SharedNameSource, PasteProbe, Rect, Rendering, Semantics,
    SpacingClip,
};

use super::snapshot::{LayoutStyle, LayoutStyles};
use super::CdpDocument;

/// [`CdpDocument`] mit Tier 3, siehe [`CdpDocument::rendered`].
pub struct RenderedCdpDocument<'d> {
    pub(super) doc: &'d CdpDocument,
    pub(super) styles: &'d LayoutStyles,
}

impl Document for RenderedCdpDocument<'_> {
    type N<'a>
        = ArenaNode<'a>
    where
        Self: 'a;

    fn root(&self) -> Self::N<'_> {
        self.doc.root()
    }
}

/// Rolle und Name wie [`CdpDocument`] — damit die geteilten Regeln mit
/// Stilen laufen können (`a11y_rules::run_full`). Der Geltungsbereich der
/// Regeln sieht dann auch per CSS Verstecktes als verborgen, nicht nur das
/// `hidden`-Attribut.
impl Semantics for RenderedCdpDocument<'_> {
    fn role<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        self.doc.role(node)
    }

    fn accessible_name<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        self.doc.accessible_name(node)
    }

    fn name_source<'n>(&'n self, node: Self::N<'n>) -> Option<SharedNameSource> {
        self.doc.name_source(node)
    }

    fn accessible_description<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        self.doc.accessible_description(node)
    }

    fn is_ignored<'n>(&'n self, node: Self::N<'n>) -> bool {
        self.doc.is_ignored(node)
    }
}

impl RenderedCdpDocument<'_> {
    /// Die Kästen im sichtbaren Bereich `viewport` (Dokumentkoordinaten, CSS-Pixel)
    /// für `visual_audit::run`, in Dokumentreihenfolge. Nur Elemente des
    /// Hauptdokuments mit Layout-Objekt, ohne `display: none`, `visibility:
    /// hidden`, optisch Verborgenes, `inert` und ohne `html`/`body` (kein
    /// Inhalt, nur Träger). `node_id` ist der Kurzselektor, bei Mehrdeutigkeit
    /// mit der Backend-ID als Zusatz; `parent_id` der nächste Vorfahr mit Kasten.
    ///
    /// Die Flags für Zielgrößen-Ausnahmen sind Näherungen aus dem Markup: ein
    /// inline gesetzter Link in einem Element mit eigenem Text steht „im
    /// Satz“ (`in_running_text`), ein anderer inline gesetzter Link bleibt
    /// `inline_level` (offene Ausnahme, Befund wird `Review`); `essential`
    /// bleibt leer. `base` löst relative Linkziele auf.
    pub fn visual_boxes(
        &self,
        viewport: Rect,
        base: Option<&url::Url>,
    ) -> Vec<visual_audit::VisualBox> {
        use a11y_dom::Node;
        let mut selectors: HashMap<String, usize> = HashMap::new();
        for node in a11y_dom::elements(self.doc) {
            *selectors
                .entry(crate::wcag::shared::selector_for(node))
                .or_insert(0) += 1;
        }
        let mut emitted: HashMap<i64, String> = HashMap::new();
        let mut boxes = Vec::new();
        let mut owners: Vec<usize> = Vec::new();
        let mut owner_backends: Vec<i64> = Vec::new();
        for node in a11y_dom::elements(self.doc) {
            let Some(backend) = self.doc.backend_node_id(node) else {
                continue;
            };
            let Some(entry) = self.styles.by_backend.get(&backend) else {
                continue;
            };
            let tag = node.local_name();
            if !entry.main_document || matches!(tag, "html" | "body") {
                continue;
            }
            let Some(rect) = entry.bounds.filter(|b| !b.is_empty()) else {
                continue;
            };
            let on_screen = rect.y < viewport.y + viewport.height
                && rect.y + rect.height > viewport.y
                && rect.x + rect.width > viewport.x;
            if !on_screen
                || entry.style.display.as_deref() == Some("none")
                || entry.style.visibility.as_deref() == Some("hidden")
                || entry.visually_hidden == Some(true)
                || std::iter::once(node)
                    .chain(a11y_dom::ancestors(node))
                    .any(|n| n.has_attr("inert"))
            {
                continue;
            }
            // `pointer-events: none` lets clicks through: such a fixed layer
            // covers nothing, and such a control is no target (the rules do
            // not re-check this, see `VisualSnapshot`).
            let pointer_through =
                entry.layout.as_ref().and_then(|l| l.pointer_events_none) == Some(true);
            if pointer_through && entry.fixed_or_sticky {
                continue;
            }
            let selector = crate::wcag::shared::selector_for(node);
            let node_id = if selectors.get(&selector).copied().unwrap_or(0) > 1 {
                format!("{selector} (node {backend})")
            } else {
                selector
            };
            let mut b = visual_audit::VisualBox::new(node_id.clone(), rect);
            if let Some(parent) = a11y_dom::ancestors(node)
                .filter_map(|a| self.doc.backend_node_id(a))
                .find_map(|id| emitted.get(&id))
            {
                b = b.with_parent(parent.clone());
            }
            b.is_text = entry.own_text;
            b.is_image = tag == "img";
            b.is_fixed_or_sticky = entry.fixed_or_sticky;
            b.overflow_clips = entry.overflow_clips;
            b.text_color = entry.style.color;
            b.font_size_px = entry.style.font_size_px;
            b.font_weight = entry.style.font_weight;
            if is_interactive_element(node) && !pointer_through {
                b.is_interactive = true;
                b.native_control = is_native_control(node, entry);
                if entry.style.display.as_deref() == Some("inline") {
                    let in_sentence = node
                        .parent()
                        .and_then(|p| self.doc.backend_node_id(p))
                        .and_then(|id| self.styles.by_backend.get(&id))
                        .is_some_and(|p| p.own_text);
                    b.in_running_text = in_sentence;
                    b.inline_level = !in_sentence;
                }
                if tag == "a" {
                    b.destination = node
                        .attr("href")
                        .map(str::trim)
                        .filter(|h| !h.is_empty() && !h.starts_with('#'))
                        .and_then(|h| match base {
                            Some(base) => base.join(h).ok().map(String::from),
                            None => Some(h.to_string()),
                        });
                }
            }
            b.two_dimensional = is_data_table(node)
                || a11y_dom::ancestors(node).any(|a| is_data_table(a))
                || matches!(
                    tag,
                    "svg" | "canvas" | "video" | "iframe" | "object" | "embed" | "map"
                );
            emitted.insert(backend, node_id);
            owners.push(boxes.len());
            owner_backends.push(backend);
            boxes.push(b);
        }
        // Paint order (`top_nodes`): each hit maps to the nearest box at or
        // above it. Only for boxes the rule reads (text or interactive, not
        // fixed or sticky); without the pass nothing is set and the rule
        // reports `capability_missing`.
        if let Some(top_hits) = &self.styles.top_hits {
            let nodes: HashMap<i64, ArenaNode<'_>> = a11y_dom::elements(self.doc)
                .filter_map(|n| Some((self.doc.backend_node_id(n)?, n)))
                .collect();
            let box_of = |hit: i64| {
                let node = *nodes.get(&hit)?;
                std::iter::once(node)
                    .chain(a11y_dom::ancestors(node))
                    .filter_map(|n| self.doc.backend_node_id(n))
                    .find_map(|id| emitted.get(&id).cloned())
            };
            for (&i, backend) in owners.iter().zip(&owner_backends) {
                let b = &mut boxes[i];
                if b.is_fixed_or_sticky || !(b.is_text || b.is_interactive) {
                    continue;
                }
                if let Some(hits) = top_hits.get(backend) {
                    let mut ids: Vec<String> = hits.iter().filter_map(|h| box_of(*h)).collect();
                    ids.sort();
                    ids.dedup();
                    b.top_nodes = Some(ids);
                }
            }
        }
        boxes
    }
}

/// A `<table>` with data semantics: anything but `role="presentation"` or
/// `"none"` (layout tables). WCAG 1.4.10 allows two-dimensional scrolling for
/// data tables; the same holds for their cells (`VisualBox::two_dimensional`).
fn is_data_table(node: ArenaNode<'_>) -> bool {
    use a11y_dom::Node;
    node.local_name() == "table"
        && !matches!(
            node.attr("role").map(str::trim),
            Some("presentation" | "none")
        )
}

/// Ob das Element ein Bedienelement ist: Link mit `href`, Schaltfläche, Feld,
/// `summary` oder eine Widget-Rolle; ein deaktiviertes Element nicht (WCAG
/// 2.5.8 nimmt inaktive Steuerelemente aus).
fn is_interactive_element(node: ArenaNode<'_>) -> bool {
    use a11y_dom::Node;
    let disabled = node.has_attr("disabled") || node.attr("aria-disabled") == Some("true");
    let widget_role = node.attr("role").is_some_and(|r| {
        matches!(
            r.split_whitespace().next(),
            Some(
                "button"
                    | "link"
                    | "checkbox"
                    | "radio"
                    | "switch"
                    | "tab"
                    | "menuitem"
                    | "menuitemcheckbox"
                    | "menuitemradio"
                    | "option"
                    | "slider"
                    | "textbox"
                    | "combobox"
                    | "searchbox"
                    | "spinbutton"
            )
        )
    });
    let native = match node.local_name() {
        "a" => node.has_attr("href"),
        "button" | "select" | "textarea" | "summary" => true,
        "input" => node.attr("type").map(str::to_ascii_lowercase).as_deref() != Some("hidden"),
        _ => false,
    };
    (native || widget_role) && !disabled
}

/// Vom Browser gezeichnetes Bedienelement ohne Autorenstil (WCAG 2.5.8,
/// „User agent control“): Auswahl, Kontrollkästchen und ähnliche, solange
/// `appearance` nicht abgeschaltet ist.
fn is_native_control(node: ArenaNode<'_>, entry: &LayoutStyle) -> bool {
    use a11y_dom::Node;
    if entry.style.appearance.as_deref() == Some("none") {
        return false;
    }
    match node.local_name() {
        "select" => true,
        "input" => matches!(
            node.attr("type").map(str::to_ascii_lowercase).as_deref(),
            Some(
                "checkbox"
                    | "radio"
                    | "range"
                    | "color"
                    | "file"
                    | "date"
                    | "time"
                    | "datetime-local"
                    | "month"
                    | "week"
            )
        ),
        _ => false,
    }
}

impl Rendering for RenderedCdpDocument<'_> {
    fn computed_style<'n>(&'n self, node: Self::N<'n>) -> Option<ComputedStyle> {
        Some(self.entry(node)?.style.clone())
    }

    fn bounds<'n>(&'n self, node: Self::N<'n>) -> Option<Rect> {
        self.entry(node)?.bounds
    }

    /// Aus den DOM-Rechtecken des Snapshots, siehe `scroll_overflow`.
    fn scroll_overflow_px<'n>(&'n self, node: Self::N<'n>) -> Option<f32> {
        self.entry(node)?.scroll_overflow_px
    }

    /// Aus den berechneten Stilen und Rahmen des Snapshots, siehe
    /// `Overlap::visually_hidden`.
    fn visually_hidden<'n>(&'n self, node: Self::N<'n>) -> Option<bool> {
        self.entry(node)?.visually_hidden
    }

    /// Die Leuchtdichten aus `sample_backdrops`: nur für Text ohne
    /// bestimmbaren Hintergrund im sichtbaren Bereich.
    /// Aus dem Snapshot, siehe die freie Funktion `color_pairs` in diesem Modul.
    fn color_pairs<'n>(&'n self, node: Self::N<'n>) -> Option<ColorPairs> {
        self.entry(node)?.color_pairs.clone()
    }

    fn sampled_backdrop<'n>(&'n self, node: Self::N<'n>) -> Option<Backdrop> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles
            .backdrops
            .get(&backend)
            .map(|luminance| Backdrop {
                luminance: luminance.clone(),
            })
    }

    /// Aus dem Snapshot (`layout_facts`, `focus_hiding_bars`) an jedem
    /// Element mit Layout-Objekt. `obscured` nur an Elementen mit eigenem
    /// Text und Kasten im Hauptdokument: Daran misst `OBSCURED_JS`.
    /// `animating` im Hauptdokument, wenn das Element oder ein Vorfahre in
    /// `ANIMATING_JS` steht. `focus_visible` aus dem Fokusdurchgang
    /// (`probes.rs`), `None` ohne ihn.
    fn layout<'n>(&'n self, node: Self::N<'n>) -> Option<Layout> {
        let backend = self.doc.backend_node_id(node)?;
        let entry = self.styles.by_backend.get(&backend)?;
        let mut layout = entry.layout.clone()?;
        layout.obscured = self
            .styles
            .obscured
            .as_ref()
            .filter(|_| entry.own_text && entry.bounds.is_some())
            .map(|obscured| obscured.contains(&backend));
        layout.animating = self
            .styles
            .animating
            .as_ref()
            .filter(|_| entry.main_document)
            .map(|animating| {
                std::iter::once(node)
                    .chain(a11y_dom::ancestors(node))
                    .filter_map(|a| self.doc.backend_node_id(a))
                    .any(|id| animating.contains(&id))
            });
        layout.focus_visible = self
            .styles
            .probes
            .focus
            .as_ref()
            .and_then(|focus| focus.get(&backend))
            .and_then(|m| m.indicator);
        Some(layout)
    }

    /// Aus den berechneten `animation-*`-Werten des Snapshots, siehe die freie
    /// Funktion `finite_animation_s`.
    fn finite_animation_s<'n>(&'n self, node: Self::N<'n>) -> Option<f64> {
        self.entry(node)?.finite_animation_s
    }

    /// Aus dem Rahmendurchgang: ob das Dokument des Rahmens lesbar ist.
    fn frame_reachable<'n>(&'n self, node: Self::N<'n>) -> Option<bool> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles.probes.frames.as_ref()?.get(&backend).copied()
    }

    /// Aus dem Drehungsdurchgang, an `html` und `body`.
    fn box_transform<'n>(&'n self, node: Self::N<'n>) -> Option<BoxTransform> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles
            .probes
            .transforms
            .as_ref()?
            .get(&backend)
            .cloned()
    }

    /// Aus dem Wiedergabedurchgang, an `audio`/`video` mit `autoplay`.
    fn media_playback<'n>(&'n self, node: Self::N<'n>) -> Option<MediaPlayback> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles.probes.media.as_ref()?.get(&backend).copied()
    }

    /// Aus dem Einfügedurchgang, an Passwort- und Codefeldern.
    fn paste_probe<'n>(&'n self, node: Self::N<'n>) -> Option<PasteProbe> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles.probes.paste.as_ref()?.get(&backend).copied()
    }

    /// Aus dem Fokusdurchgang. Das blockierende Element kommt als Kennung im
    /// Arena-Baum dieses Dokuments; liegt es in einem anderen, bleibt sie leer.
    fn focus_cover<'n>(&'n self, node: Self::N<'n>) -> Option<FocusCover> {
        let backend = self.doc.backend_node_id(node)?;
        let mut cover = self.styles.probes.focus_cover(backend)?;
        cover.blocker = self
            .styles
            .probes
            .focus
            .as_ref()
            .and_then(|focus| focus.get(&backend))
            .and_then(|m| m.blocker)
            .and_then(|b| self.doc.backend_ids.iter().position(|id| *id == Some(b)))
            .map(|i| a11y_dom::NodeId(i as u32));
        Some(cover)
    }

    /// Aus dem Textabstandsdurchgang, Vorher/Nachher je Element.
    fn text_spacing_clip<'n>(&'n self, node: Self::N<'n>) -> Option<SpacingClip> {
        let backend = self.doc.backend_node_id(node)?;
        self.styles.probes.spacing.as_ref()?.get(&backend).copied()
    }
}

impl RenderedCdpDocument<'_> {
    fn entry(&self, node: ArenaNode<'_>) -> Option<&LayoutStyle> {
        self.styles.by_backend.get(&self.doc.backend_node_id(node)?)
    }
}
