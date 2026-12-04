//! Brücke vom CDP-DOM auf das geteilte Dokumentmodell aus `a11y-dom`.
//!
//! # Warum nicht direkt über den AXTree
//!
//! Das `Document`-Trait ist **DOM-förmig**, nicht AX-Tree-förmig, und das ist
//! kein Zufall: Die Mehrzahl der Tier-1-Regeln entscheidet über Tags und
//! Attribute — `lang`, `tabindex`, `id`, `role`, `alt`, `content`. Der native
//! Accessibility-Tree gibt die gar nicht her. auditmysite hat das bisher
//! umschifft, indem einzelne Regeln sich ihre Attribute per eingespritztem
//! JavaScript nachgeholt haben (`apply_lang_attribute_check` in
//! `audit::pipeline` ist der deutlichste Fall: „the AX tree does not expose
//! `html[lang]`"). Dieses Modul holt den DOM einmal am Stück und macht ihn den
//! geteilten Regeln zugänglich, statt pro Regel einen Sonderweg zu bauen.
//!
//! # Was auditmysite besser kann als die anderen Oberflächen
//!
//! Rolle und Accessible Name kommen hier aus Chromes echtem
//! Accessibility-Tree, nicht aus einer Nachrechnung. [`CdpDocument`] erfüllt
//! [`Semantics`] deshalb über die nativen Werte; das `accname`-Crate ist der
//! Ersatz für Hosts *ohne* nativen Tree. Hier springt es an genau einer Stelle
//! ein: Chrome lässt beim Namen eines Links aus seinem Inhalt ein `<figure>`
//! darin aus (siehe `CdpDocument::with_spec_names_for_figure_links`).
//!
//! # Wie die beiden Bäume zusammenfinden
//!
//! Der Arena-Index eines Knotens ist seine [`a11y_dom::NodeId`]; die Backend-Node-ID des
//! CDP-DOM wird beim Bauen in derselben Reihenfolge mitgeschrieben. Der AXTree
//! führt zu jedem Knoten dieselbe Backend-ID. Über diese ID werden beide Bäume
//! verbunden — nicht über Position oder Tagnamen, die bei Shadow DOM und
//! ignorierten Knoten auseinanderlaufen.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use a11y_dom::{
    Arena, ArenaNode, Backdrop, BoxTransform, Color, ColorPairs, ComputedStyle, Document,
    FocusCover, Layout, MediaPlayback, NameSource as SharedNameSource, Node, NodeKind, PasteProbe,
    Rect, Rendering, Semantics, SpacingClip,
};
use chromiumoxide::cdp::browser_protocol::dom::{
    DescribeNodeParams, GetDocumentParams, Node as CdpNode, ShadowRootType,
};
use chromiumoxide::cdp::browser_protocol::dom_snapshot::{
    CaptureSnapshotParams, CaptureSnapshotReturns, Rectangle,
};
use chromiumoxide::cdp::browser_protocol::page::{CaptureScreenshotFormat, Viewport};
use chromiumoxide::cdp::js_protocol::runtime::{
    EvaluateParams, GetPropertiesParams, ReleaseObjectGroupParams,
};
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::Page;
use tracing::{debug, warn};

use super::extractor::ChromeNameSources;
use super::probes::{run_probes, ProbeNote, ProbeSelection, Probes};
use crate::error::{AuditError, Result};
use a11y_perception::{AXNode, AXTree, NameSource};

/// DOM-Knotentypen, die hier vorkommen. Die Zahlen sind die des DOM-Standards,
/// die CDP unverändert durchreicht.
const ELEMENT_NODE: i64 = 1;
const TEXT_NODE: i64 = 3;

/// Was der native Accessibility-Tree über einen Knoten weiß.
#[derive(Debug, Clone, Default)]
struct AxFacts {
    /// Kennung des Knotens im AXTree — der Schluessel, den
    /// `enrichment`/`element_capture` erwarten.
    ax_node_id: String,
    role: Option<String>,
    name: Option<String>,
    name_source: Option<SharedNameSource>,
    /// Chromes Accessible Description (`aria-describedby`, `aria-description`,
    /// `title` als Rückfall), für `names/description-duplicates-name`.
    description: Option<String>,
    /// Chromes eigene, feinere Angabe der Namensquelle, sofern mitgegeben
    /// (siehe [`CdpDocument::with_chrome_name_sources`]).
    chrome_name_source: Option<String>,
    /// The accname 1.2 name where Chrome leaves a link with a `<figure>`
    /// inside nameless (see [`CdpDocument::with_spec_names_for_figure_links`]).
    spec_name: Option<String>,
    ignored: bool,
    /// Ignored together with everything below it (`inert`, a modal dialog,
    /// `aria-hidden`, not rendered) — not merely a node Chrome leaves out
    /// itself, like a generic `div` whose content stays exposed (#783).
    excludes_subtree: bool,
}

/// Chrome's ignored reasons that take the whole subtree out of the tree.
const SUBTREE_EXCLUDING_REASONS: &[&str] = &[
    "activeModalDialog",
    "ariaModalDialog",
    "ariaHiddenElement",
    "ariaHiddenSubtree",
    "inertElement",
    "inertSubtree",
    "notRendered",
    "notVisible",
];

/// Ein über CDP geholtes Dokument, das [`Document`] und [`Semantics`] erfüllt.
///
/// Damit laufen die geteilten Regeln aus `a11y-rules` unverändert gegen eine
/// per Chrome gerenderte Seite — mit denselben Kennungen, die
/// astro-post-audit zur Build-Zeit und LiveAudit in der laufenden Seite
/// vergeben.
pub struct CdpDocument {
    arena: Arena,
    /// Backend-Node-ID je Arena-Index. Gleiche Reihenfolge wie beim Bauen,
    /// deshalb ist der Index identisch mit [`a11y_dom::NodeId`].
    backend_ids: Vec<Option<i64>>,
    /// Native AX-Werte, über die Backend-Node-ID verschlüsselt.
    ax: HashMap<i64, AxFacts>,
    /// Berechnete Layout-Stile, sofern mit [`fetch_dom_document_with_layout`]
    /// gebaut. Nur dann erfüllt [`CdpDocument::rendered`] Tier 3. Geteilt,
    /// weil ein Snapshot alle Dokumente der Seite abdeckt und jedes
    /// iframe-Dokument daraus sein eigenes [`CdpDocument`] baut.
    layout: Option<Arc<LayoutStyles>>,
}

impl CdpDocument {
    /// Die Backend-Node-ID zu einem Knoten — der Rückweg in auditmysites
    /// bestehende Anreicherung (`enrichment`, `element_capture`), die über
    /// Backend-IDs arbeitet.
    pub fn backend_node_id(&self, node: ArenaNode<'_>) -> Option<i64> {
        self.backend_ids
            .get(node.id().0 as usize)
            .copied()
            .flatten()
    }

    /// Anzahl der Knoten im materialisierten Baum.
    pub fn len(&self) -> usize {
        self.arena.len()
    }

    pub fn is_empty(&self) -> bool {
        self.arena.is_empty()
    }

    /// Der Knoten zu einer [`a11y_dom::NodeId`] — der Rueckweg von einem
    /// Befund (der nur den Arena-Index kennt) auf das Element.
    pub fn node_at(&self, id: a11y_dom::NodeId) -> Option<ArenaNode<'_>> {
        self.arena.get(id)
    }

    /// Die Backend-IDs der Elemente, die der AX-Baum führt und dieses Dokument
    /// nicht: Inhalt, der nach dem DOM-Abzug entstanden ist (#1180). Gezählt
    /// werden nur nicht ignorierte Elementknoten, nicht die Textläufe, die
    /// Wurzel und die Listenmarken: Sie hängen an Textknoten, erzeugtem Inhalt
    /// und dem Dokumentknoten, die der DOM-Abzug anders führt. Auch nicht, was
    /// unter einem Element mit eigenem Browser-Schattenbaum hängt (Datums- und
    /// Zahlenfelder, Medienleisten, das Popup eines `<select>`): Dessen
    /// Knoten kennt der DOM-Abzug nie.
    pub fn ax_elements_missing(&self, ax_tree: &AXTree) -> BTreeSet<i64> {
        let known: HashMap<i64, usize> = self
            .backend_ids
            .iter()
            .enumerate()
            .filter_map(|(index, id)| Some((((*id)?), index)))
            .collect();
        let under_shadow_host = |node: &AXNode| {
            let mut parent = node.parent_id.as_deref();
            while let Some(ancestor) = parent.and_then(|id| ax_tree.get_node(id)) {
                if let Some(index) = ancestor.backend_dom_node_id.and_then(|id| known.get(&id)) {
                    return self
                        .arena
                        .get(a11y_dom::NodeId(*index as u32))
                        .is_some_and(|host| BROWSER_SHADOW_HOSTS.contains(&host.local_name()));
                }
                parent = ancestor.parent_id.as_deref();
            }
            false
        };
        ax_tree
            .iter_all()
            .filter(|n| !n.ignored)
            .filter(|n| {
                !matches!(
                    n.role.as_deref(),
                    None | Some(
                        "RootWebArea" | "StaticText" | "InlineTextBox" | "LineBreak" | "ListMarker"
                    )
                )
            })
            .filter(|n| {
                n.backend_dom_node_id
                    .is_some_and(|id| !known.contains_key(&id))
            })
            .filter(|n| !under_shadow_host(n))
            .filter_map(|n| n.backend_dom_node_id)
            .collect()
    }

    /// Die AXTree-Knotenkennung zu einem Knoten, sofern er im
    /// Accessibility-Tree ueberhaupt vorkommt. Ignorierte und rein
    /// praesentationale Elemente haben dort kein Gegenstueck.
    pub fn ax_node_id(&self, node: ArenaNode<'_>) -> Option<&str> {
        Some(self.facts(node)?.ax_node_id.as_str())
    }

    /// Übernimmt Chromes feine Namensquellen (Backend-Node-ID -> Kennung aus
    /// `extractor::name_source_label`). Danach
    /// liefert [`Semantics::name_source`] auch `aria-label`, `alt`,
    /// `aria-labelledby`, `label` und `value`, die der AXTree allein nicht
    /// mehr unterscheidet, und [`Self::chrome_name_source`] die Kennung selbst.
    pub fn with_chrome_name_sources(mut self, sources: &ChromeNameSources) -> Self {
        for (backend, facts) in &mut self.ax {
            if let Some(label) = sources.get(backend) {
                facts.name_source = shared_name_source(label);
                facts.chrome_name_source = Some(label.clone());
            }
        }
        self
    }

    /// Chromes Namensquelle als Kennung (`aria-label`, `alt`, `label`,
    /// `legend`, …), sofern sie über [`Self::with_chrome_name_sources`]
    /// mitgegeben wurde.
    pub fn chrome_name_source(&self, node: ArenaNode<'_>) -> Option<&str> {
        self.facts(node)?.chrome_name_source.as_deref()
    }

    /// Das Dokument mit Tier 3 ([`Rendering`]), wenn es mit Layout-Stilen
    /// gebaut wurde ([`fetch_dom_document_with_layout`]). Eine eigene Sicht
    /// statt einer Implementierung auf `CdpDocument` selbst: Ohne Snapshot
    /// gibt es weder Stile noch Geometrie, und Regeln auf Tier 3 sollen daran
    /// nicht stillschweigend laufen.
    pub fn rendered(&self) -> Option<RenderedCdpDocument<'_>> {
        Some(RenderedCdpDocument {
            doc: self,
            styles: self.layout.as_deref()?,
        })
    }

    /// Vermerke zu Messungen, die nicht oder nicht ganz liefen (gescheitert,
    /// Deckel). Leer ohne Layout-Stile.
    pub fn probe_notes(&self) -> &[ProbeNote] {
        self.layout.as_deref().map_or(&[], |l| l.probes.notes())
    }

    /// Chromes Rolle, wie der AX-Baum sie meldet — ohne die Übersetzung, die
    /// [`Semantics::role`] vornimmt. Für den Vergleich mit Chrome
    /// (`accname_diff`), nicht für Regeln.
    pub fn chrome_role(&self, node: ArenaNode<'_>) -> Option<&str> {
        self.facts(node)?.role.as_deref()
    }

    fn facts(&self, node: ArenaNode<'_>) -> Option<&AxFacts> {
        self.ax.get(&self.backend_node_id(node)?)
    }

    /// Chrome's own accessible name, without the accname fallback that
    /// [`Semantics::accessible_name`] applies. For the comparison with Chrome
    /// (`accname_diff`), not for rules.
    pub fn chrome_name(&self, node: ArenaNode<'_>) -> Option<String> {
        self.facts(node)?.name.clone()
    }

    /// Writes the names of `with_spec_names_for_figure_links` into
    /// the AX tree this document was built from, so every reader of the
    /// tree (AX rules, screen-reader view, cached snapshot) gets the same
    /// name as the shared rules. The name source becomes `contents`.
    pub fn write_spec_names_into(&self, tree: &mut AXTree) {
        for facts in self.ax.values() {
            let Some(name) = &facts.spec_name else {
                continue;
            };
            if let Some(node) = tree.nodes.get_mut(&facts.ax_node_id) {
                node.name = Some(name.clone());
                node.name_source = Some(NameSource::Contents);
            }
        }
    }

    /// Gives a link that Chrome leaves without a name the accname 1.2 name
    /// when a `<figure>` inside it carries the name.
    ///
    /// Chrome computes the name from content of a link without descending into
    /// a `<figure>`: `<a href><figure><img alt="Home"></figure></a>` has an
    /// empty name in Chrome's tree, so `links/name-missing` reported a
    /// critical violation (kth.se logo link, the auto-birne.de tiles).
    /// accname 1.2 step 2F computes the text alternative of every child,
    /// whatever its role, and names the link "Home". Only this verified
    /// divergence is replaced: any other empty Chrome name stays as it is, and
    /// without layout styles nothing is replaced, since the name would then
    /// include content hidden by CSS.
    fn with_spec_names_for_figure_links(mut self) -> Self {
        let names: Vec<(i64, String)> = {
            let Some(rendered) = self.rendered() else {
                return self;
            };
            let ids = accname::IdIndex::build(self.root());
            let mut names = Vec::new();
            let mut stack = vec![self.root()];
            while let Some(node) = stack.pop() {
                stack.extend(node.children());
                if node.kind() != NodeKind::Element
                    || self.role(node).as_deref() != Some("link")
                    || self
                        .facts(node)
                        .is_none_or(|f| f.name.as_deref().is_some_and(|n| !n.trim().is_empty()))
                    || !has_figure_descendant(node)
                {
                    continue;
                }
                let Some(name) =
                    accname::name_rendered(&rendered, node, &ids).filter(|n| !n.trim().is_empty())
                else {
                    continue;
                };
                names.extend(self.backend_node_id(node).map(|b| (b, name)));
            }
            names
        };
        for (backend, name) in names {
            if let Some(facts) = self.ax.get_mut(&backend) {
                facts.spec_name = Some(name);
            }
        }
        self
    }
}

fn has_figure_descendant(node: ArenaNode<'_>) -> bool {
    node.children().any(|child| {
        child.kind() == NodeKind::Element
            && (child.local_name() == "figure" || has_figure_descendant(child))
    })
}

/// Chromes Rolle als ARIA-Rolle, wie die geteilten Regeln sie erwarten.
///
/// Chrome meldet im AX-Baum neben den ARIA-Rollen eigene Namen. `image` ist
/// ARIA `img`. Die groß geschriebenen (`LayoutTable`, `LayoutTableRow`,
/// `LayoutTableCell`, `DescriptionList`, `Figcaption`, `LabelText`,
/// `DisclosureTriangle`, `StaticText`, …) haben kein Gegenstück in ARIA 1.2:
/// Es sind Elemente, denen HTML-AAM keine Rolle gibt, oder — bei `Layout*` —
/// eine Tabelle, die Chrome nach eigener Heuristik als Layouttabelle einstuft,
/// also als präsentational. Sie werden zu „keine Rolle“. `a11y-rules` sieht
/// darin einen durchlässigen Zwischenknoten und urteilt nicht über seine
/// Attribute; als unbekannte Rolle hätte sie jede Kontextprüfung über ihm
/// abgebrochen (ein `role="tab"` in einer Layouttabellenzelle blieb ohne
/// Befund).
fn aria_role(chrome: &str) -> Option<&str> {
    match chrome {
        "image" => Some("img"),
        r if r.starts_with(|c: char| c.is_ascii_uppercase()) => None,
        r => Some(r),
    }
}

/// Berechnete Stile und Geometrie je Backend-Node-ID.
///
/// Aus einem `DOMSnapshot`: Elemente mit Layout-Objekt tragen ihre
/// berechneten Werte und ihren Rahmen. Ein Element **ohne** Layout-Objekt ist
/// entweder `display: none` (oder liegt darunter) oder `display: contents` —
/// Letzteres genau dann, wenn darunter etwas gerendert wird.
///
/// Dazu die Leerraum-Textknoten, die `DOM.getDocument` auslässt, der Snapshot
/// aber führt: Zwischen `<span>a</span> <span>b</span>` trennt nur dieser
/// Knoten die Wörter, sobald Inline-Elemente direkt anschließen.
#[derive(Debug, Clone, Default)]
pub struct LayoutStyles {
    by_backend: HashMap<i64, LayoutStyle>,
    /// Knoten, deren vorheriges Geschwister ein reiner Leerraum-Textknoten ist.
    whitespace_before: HashSet<i64>,
    /// Knoten, deren letztes Kind ein reiner Leerraum-Textknoten ist.
    whitespace_last: HashSet<i64>,
    /// Backend-IDs der überdeckten Textelemente aus [`OBSCURED_JS`]; `None`,
    /// wenn der Durchgang nicht lief oder scheiterte.
    obscured: Option<HashSet<i64>>,
    /// Backend-IDs der Elemente mit einer laufenden endlichen Animation aus
    /// [`ANIMATING_JS`]; `None`, wenn der Durchgang nicht lief oder scheiterte.
    animating: Option<HashSet<i64>>,
    /// Paint order from [`TOP_NODES_JS`]: per candidate element (backend id) the
    /// backend ids topmost at its sample points; `None` when the pass did not
    /// run or failed (then `visual/fixed-obscures-content` is not run).
    top_hits: Option<HashMap<i64, Vec<i64>>>,
    /// Abgetastete Leuchtdichten hinter dem Text, je Backend-ID, aus
    /// [`sample_backdrops`]. Fehlt ein Eintrag, ist nichts abgetastet.
    backdrops: HashMap<i64, Vec<f64>>,
    /// Messungen an der laufenden Seite (`probes.rs`): Rahmen, Drehung der
    /// Wurzel, Einfügen, Fokus, Textabstand. Leer, wo der Lauf sie nicht
    /// angefordert hat -- dann sind die Regeln darauf `CapabilityMissing`.
    probes: Probes,
}

/// Elements whose own shadow tree the browser builds (input controls, media
/// bars, the popup of a `select`): the DOM capture does not list its nodes,
/// the AX tree does.
const BROWSER_SHADOW_HOSTS: &[&str] = &[
    "input", "textarea", "select", "video", "audio", "meter", "progress", "img", "object", "embed",
];

#[derive(Debug, Clone, PartialEq)]
struct LayoutStyle {
    style: ComputedStyle,
    /// Der Rahmen des Layout-Objekts; `None` ohne Layout-Objekt.
    bounds: Option<Rect>,
    /// Siehe [`Rendering::scroll_overflow_px`]; `None` ohne Layout-Objekt.
    scroll_overflow_px: Option<f32>,
    /// Siehe [`Rendering::visually_hidden`]; `None` ohne Layout-Objekt.
    visually_hidden: Option<bool>,
    /// Ob das Element selbst nicht leeren Text trägt — nur daran misst der
    /// Durchgang für [`Layout::obscured`](a11y_dom::Layout::obscured).
    own_text: bool,
    /// Ob das Element im Hauptdokument liegt — nur dort laufen die
    /// Skriptdurchgänge (`obscured`, `animating`).
    main_document: bool,
    /// Die Layout-Angaben aus dem Snapshot, ohne `obscured`; `None` ohne
    /// Layout-Objekt.
    layout: Option<Layout>,
    /// Siehe [`Rendering::color_pairs`]; aus [`color_pairs`].
    color_pairs: Option<ColorPairs>,
    /// `position: fixed` oder `sticky` (für `visual_boxes`).
    fixed_or_sticky: bool,
    /// `overflow-x` oder `-y` ist `hidden`, `clip` — nicht `auto`/`scroll`
    /// (für `visual_boxes`).
    overflow_clips: bool,
}

/// Die berechneten Werte, die der `DOMSnapshot` je Layout-Objekt liefert.
const SNAPSHOT_STYLES: &[&str] = &[
    "display",
    "visibility",
    "color",
    "-webkit-text-fill-color",
    "background-color",
    "background-image",
    "font-size",
    "font-weight",
    "font-style",
    "font-family",
    "list-style-type",
    "text-decoration-line",
    "border-bottom-style",
    "appearance",
    "border-top-style",
    "border-top-width",
    "border-top-color",
    "overflow-x",
    "overflow-y",
    "clip",
    "clip-path",
    "text-indent",
    "position",
    "opacity",
    "flex-direction",
    "order",
    "min-width",
    "cursor",
    "animation-name",
    "animation-duration",
    "animation-iteration-count",
    "animation-play-state",
    "top",
    "scroll-padding-top",
    "pointer-events",
    "text-shadow",
];

/// Die Werte eines Layout-Objekts in der Reihenfolge von [`SNAPSHOT_STYLES`].
struct SnapshotValues(Vec<Option<String>>);

impl SnapshotValues {
    fn get(&self, property: &str) -> Option<&str> {
        let i = SNAPSHOT_STYLES.iter().position(|p| *p == property)?;
        self.0.get(i)?.as_deref()
    }
}

const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};

/// Eine berechnete Farbe, wie Chrome sie serialisiert: `rgb(r, g, b)` oder
/// `rgba(r, g, b, a)`. Andere Schreibweisen (`color(srgb …)`, `oklch(…)`)
/// ergeben `None` — die Farbe gilt dann als nicht bestimmt, nicht als
/// geraten.
fn parse_color(css: &str) -> Option<Color> {
    let css = css.trim();
    let inner = css
        .strip_prefix("rgba(")
        .or_else(|| css.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let channel = |s: &str| {
        s.parse::<f32>()
            .ok()
            .map(|v| v.round().clamp(0.0, 255.0) as u8)
    };
    let (r, g, b) = match parts.as_slice() {
        [r, g, b] | [r, g, b, _] => (channel(r)?, channel(g)?, channel(b)?),
        _ => return None,
    };
    let a = match parts.get(3) {
        Some(a) => (a.parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8,
        None => 255,
    };
    Some(Color { r, g, b, a })
}

/// Legt eine teildurchsichtige Farbe über eine deckende.
fn composite(top: Color, below: Color) -> Color {
    let a = f32::from(top.a) / 255.0;
    let mix = |t: u8, b: u8| (f32::from(t) * a + f32::from(b) * (1.0 - a)).round() as u8;
    Color {
        r: mix(top.r, below.r),
        g: mix(top.g, below.g),
        b: mix(top.b, below.b),
        a: 255,
    }
}

/// Die Farbe, die hinter dem Inhalt des Knotens `i` liegt: die eigene
/// Hintergrundfarbe, durchscheinend über die der Vorfahren gelegt, zuunterst
/// die weiße Leinwand. `None`, sobald auf dem Weg ein Hintergrundbild oder ein
/// Verlauf liegt oder eine Farbe nicht lesbar ist — dann ist die Farbe nicht
/// aus den Stilen bestimmbar.
///
/// Nur über die Vorfahren im flachen Baum (Shadow DOM aufgelöst, wie der
/// Snapshot ihn führt). Was ein positioniertes Geschwister darüber- oder
/// darunterlegt, prüft [`Overlap`].
fn backdrop(
    i: usize,
    values: &[Option<SnapshotValues>],
    parents: &[i64],
    memo: &mut [Option<Option<Color>>],
) -> Option<Color> {
    if let Some(known) = memo[i] {
        return known;
    }
    let below = match parents.get(i).and_then(|p| usize::try_from(*p).ok()) {
        Some(parent) => backdrop(parent, values, parents, memo),
        None => Some(WHITE),
    };
    let result = match &values[i] {
        // Ohne eigenen Kasten (`display: contents`, das Dokument) scheint
        // durch, was darunter liegt.
        None => below,
        Some(v) if v.get("background-image").is_some_and(|img| img != "none") => None,
        Some(v) => match v.get("background-color").and_then(parse_color) {
            Some(c) if c.a == 255 => Some(c),
            Some(c) => below.map(|b| composite(c, b)),
            None => None,
        },
    };
    memo[i] = Some(result);
    result
}

/// Die Farbpaare hinter dem Text von `i`, wenn ein Verlauf, `opacity` oder
/// ein `text-shadow` im Spiel ist (ACT afw4f7, 09o5cg): die Kette vom Element
/// nach außen als Schichten, verrechnet von
/// [`style_cascade::compose_color_pairs`] wie in barrierlab-cli. `None`,
/// wenn nichts davon im Spiel ist oder ein Hintergrundbild kein reiner
/// Verlauf ist -- dann gelten Hintergrundfarbe oder Abtastung.
fn color_pairs(
    i: usize,
    values: &[Option<SnapshotValues>],
    text: Option<&SnapshotValues>,
    parents: &[i64],
) -> Option<ColorPairs> {
    let mut layers = Vec::new();
    let mut at = Some(i);
    while let Some(k) = at {
        if let Some(v) = &values[k] {
            let gradient = match v.get("background-image") {
                Some(img) if img != "none" => Some(style_cascade::gradient_stops(img, false)?),
                _ => None,
            };
            let opacity = v
                .get("opacity")
                .and_then(|o| o.trim().parse::<f64>().ok())
                .map_or(1.0, |o| o.clamp(0.0, 1.0));
            layers.push(style_cascade::PaintLayer {
                background_color: v.get("background-color").and_then(parse_color),
                gradient,
                opacity,
            });
        }
        at = parents.get(k).and_then(|p| usize::try_from(*p).ok());
    }
    let color = text.and_then(painted_color);
    let halo = match (text.and_then(|t| t.get("text-shadow")), color) {
        (None, _) => Some(Vec::new()),
        (Some(shadow), Some(c)) => style_cascade::shadow_colors(shadow, c, false),
        (Some(shadow), None) => (shadow.trim() == "none").then(Vec::new),
    };
    style_cascade::compose_color_pairs(color, &layers, Some(WHITE), halo)
}

/// Ob sich zwei Rechtecke mit Fläche überschneiden; bloßes Berühren zählt
/// nicht.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Geschwister, die eine Fläche oder ein Bild über oder unter fremden Text
/// legen können (#716 Fall 6). Gezählt wird ein Geschwister, dessen Kasten
/// den des Textelements überschneidet, das etwas malt — eine deckende
/// Hintergrundfarbe, ein Hintergrundbild oder ein `<img>`, `<picture>`,
/// `<video>`, `<canvas>` irgendwo darunter — und bei dem einer von beiden
/// absolut oder fest positioniert ist, sie also übereinanderliegen können:
/// das positionierte Aufmacherbild hinter einer Überschrift (wetter.com
/// `h4.newsCarousel__headline`) wie der absolut positionierte Bildnachweis
/// über dem Bild im Fluss (spiegel.de `figcaption > p`). Welches von beiden
/// oben liegt, sagt der Snapshot nicht; der aus den Vorfahren aufgelöste
/// Hintergrund ist dann jedenfalls nicht der gezeichnete. Geprüft werden die
/// Geschwister des Elements und seiner Vorfahren, ohne Tiefengrenze (#1194:
/// Text in einem Kartenbaum von mehr als sechs Ebenen unter dem Abschnitt mit
/// dem Bild und der Abdeckung), aber nur bis zum ersten deckenden Hintergrund
/// auf dem Weg — der Dialog eines
/// Cookie-Banners hat seine eigene Fläche, die halbdurchsichtige Abdeckung
/// daneben liegt darunter (wetter.com). Ein Bild im
/// Fluss neben dem Text — etwa umflossen (`float`) — zählt nicht: Der Kasten
/// des Absatzes reicht dort unter das Bild, sein Text nicht.
/// Ein ganz durchsichtiges Geschwister (`opacity: 0`) malt nichts und zählt
/// nicht.
struct Overlap<'s> {
    values: &'s [Option<SnapshotValues>],
    bounds: &'s [Option<Rect>],
    parents: &'s [i64],
    children: Vec<Vec<usize>>,
    /// Je Knoten, ob er absolut oder fest positioniert ist.
    lifted: Vec<bool>,
    /// Je Knoten, ob er sichtbar ist und etwas malt, er selbst oder darunter.
    paints: Vec<bool>,
}

impl<'s> Overlap<'s> {
    fn new(
        values: &'s [Option<SnapshotValues>],
        bounds: &'s [Option<Rect>],
        parents: &'s [i64],
        names: &[&str],
    ) -> Self {
        let n = parents.len();
        let parent = |i: usize| parents.get(i).and_then(|p| usize::try_from(*p).ok());
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
        for i in 0..n {
            if let Some(list) = parent(i).and_then(|p| children.get_mut(p)) {
                list.push(i);
            }
        }
        let lifted = (0..n)
            .map(|i| {
                values[i]
                    .as_ref()
                    .is_some_and(|v| matches!(v.get("position"), Some("absolute" | "fixed")))
            })
            .collect();
        // Ganz durchsichtig (`opacity: 0` am Knoten oder einem Vorfahren): Er
        // malt nichts, auch wenn er eine Fläche oder ein Bild trägt — das
        // Hover-Leuchten oder der erst später eingeblendete Hintergrund eines
        // Pseudo-Elements. Von oben nach unten: Eltern stehen vor ihren
        // Kindern.
        let mut faded = vec![false; n];
        for i in 0..n {
            let own = values[i]
                .as_ref()
                .and_then(|v| v.get("opacity"))
                .and_then(|o| o.trim().parse::<f32>().ok())
                .is_some_and(|o| o <= 0.0);
            faded[i] = own || parent(i).filter(|p| *p < i).is_some_and(|p| faded[p]);
        }
        // Ein Bild unter einem Knoten, von unten nach oben: Der Snapshot
        // steht in Dokumentreihenfolge, Kinder also hinter ihren Eltern.
        let mut image_below = vec![false; n];
        for i in (0..n).rev() {
            let own = !faded[i]
                && values[i].as_ref().is_some_and(|v| {
                    matches!(names[i], "IMG" | "PICTURE" | "VIDEO" | "CANVAS")
                        || v.get("background-image").is_some_and(|img| img != "none")
                });
            if own {
                image_below[i] = true;
            }
            if image_below[i] {
                if let Some(p) = parent(i).filter(|p| *p < i) {
                    image_below[p] = true;
                }
            }
        }
        let paints = (0..n)
            .map(|i| {
                let Some(v) = &values[i] else {
                    return false;
                };
                bounds[i].is_some_and(|b| !b.is_empty())
                    && !faded[i]
                    && v.get("visibility") != Some("hidden")
                    && (image_below[i]
                        || v.get("background-color")
                            .and_then(parse_color)
                            .is_some_and(|c| c.a > 0))
            })
            .collect();
        Self {
            values,
            bounds,
            parents,
            children,
            lifted,
            paints,
        }
    }

    fn parent(&self, i: usize) -> Option<usize> {
        self.parents.get(i).and_then(|p| usize::try_from(*p).ok())
    }

    /// Ob ein malendes Geschwister von `i` oder eines seiner Vorfahren den
    /// Kasten von `i` überschneidet.
    fn covers(&self, i: usize) -> bool {
        let Some(rect) = self.bounds[i].filter(|b| !b.is_empty()) else {
            return false;
        };
        let mut current = i;
        loop {
            // Ab einem deckenden Hintergrund auf dem Weg steht der
            // aufgelöste Hintergrund fest; was daneben liegt, liegt darunter
            // oder deckt den Text ganz ab (`Layout::obscured`).
            if self.values[current].as_ref().is_some_and(|v| {
                v.get("background-image").is_some_and(|img| img != "none")
                    || v.get("background-color")
                        .and_then(parse_color)
                        .is_some_and(|c| c.a == 255)
            }) {
                return false;
            }
            let Some(parent) = self.parent(current) else {
                return false;
            };
            let hit = self.children[parent].iter().any(|&s| {
                s != current
                    && self.paints[s]
                    && (self.lifted[s] || self.lifted[current])
                    && self.bounds[s].is_some_and(|b| overlaps(b, rect))
            });
            if hit {
                return true;
            }
            current = parent;
        }
    }

    /// Siehe [`Rendering::visually_hidden`]: durchsichtig (`opacity: 0` am
    /// Element oder einem Vorfahren), abgeschnitten (`clip` an einem
    /// absolut positionierten Kasten, `clip-path: inset(≥ 50 %)`), per
    /// `text-indent` um mindestens 999 px verschoben, in einem Kasten von
    /// höchstens 1 px mit `overflow: hidden`/`clip` — am Element oder an
    /// einem Vorfahren bis zwölf Ebenen hinauf, wie `__amsIsVisuallyHidden`.
    /// Dazu ganz links oder oberhalb des Dokuments (`left: -9999px`): Dorthin
    /// lässt sich nicht scrollen.
    fn visually_hidden(&self, i: usize) -> bool {
        if self.bounds[i].is_some_and(|b| b.x + b.width <= 0.0 || b.y + b.height <= 0.0) {
            return true;
        }
        // `opacity: 0` irgendwo darüber: ein ausgeblendetes Hover-Menü
        // (wetter.com, Megamenü). Die Deckkraft vervielfacht sich über den
        // ganzen Weg, deshalb ohne Ebenengrenze.
        let mut current = Some(i);
        while let Some(c) = current {
            let transparent = self.values[c]
                .as_ref()
                .and_then(|v| v.get("opacity"))
                .and_then(|o| o.trim().parse::<f32>().ok())
                .is_some_and(|o| o <= 0.0);
            if transparent {
                return true;
            }
            current = self.parent(c);
        }
        // `overflow` schneidet einen absolut positionierten Nachfahren nur ab,
        // wenn der Kasten dessen Containing Block ist oder darüber liegt —
        // ein 0 px breites, statisches `<nav>` mit `overflow: hidden` lässt
        // die absolut positionierte Liste darin sichtbar (bundesregierung.de,
        // Metanavigation). Einen fixierten Nachfahren schneidet keiner ab.
        let mut escaped = false;
        let mut fixed = false;
        let mut current = Some(i);
        for _ in 0..12 {
            let Some(c) = current else {
                break;
            };
            if let Some(v) = &self.values[c] {
                let position = v.get("position").unwrap_or("static");
                if c != i && escaped && position != "static" {
                    escaped = false;
                }
                let positioned = matches!(position, "absolute" | "fixed");
                let clipped = positioned && v.get("clip").is_some_and(clip_rect_is_empty);
                let clip_path = v.get("clip-path").is_some_and(clip_path_hides);
                let indented = v
                    .get("text-indent")
                    .and_then(parse_px)
                    .is_some_and(|px| px.abs() >= 999.0);
                let clips_overflow = ["overflow-x", "overflow-y"]
                    .iter()
                    .any(|axis| matches!(v.get(axis), Some("hidden" | "clip")));
                let tiny = self.bounds[c].is_some_and(|b| b.width <= 1.0 || b.height <= 1.0);
                let clips_here = clips_overflow && tiny && (c == i || !(escaped || fixed));
                if clipped || clip_path || indented || clips_here {
                    return true;
                }
                match position {
                    "absolute" => escaped = true,
                    "fixed" => fixed = true,
                    _ => {}
                }
            }
            current = self.parent(c);
        }
        false
    }
}

/// `clip: rect(…)` mit Kanten von höchstens 1 px — das `.sr-only`-Muster
/// `rect(0 0 0 0)` oder `rect(1px, 1px, 1px, 1px)`.
fn clip_rect_is_empty(clip: &str) -> bool {
    let Some(inner) = clip
        .trim()
        .strip_prefix("rect(")
        .and_then(|r| r.strip_suffix(')'))
    else {
        return false;
    };
    let edges: Vec<Option<f32>> = inner
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|p| p.trim_end_matches("px").parse::<f32>().ok())
        .collect();
    edges.len() == 4 && edges.iter().all(|e| e.is_some_and(|v| v.abs() <= 1.0))
}

/// `clip-path: inset(50%)` und mehr schneidet den ganzen Kasten weg.
fn clip_path_hides(clip_path: &str) -> bool {
    clip_path
        .trim()
        .strip_prefix("inset(")
        .and_then(|r| r.split(|c: char| c.is_whitespace() || c == ')').next())
        .and_then(|first| first.strip_suffix('%'))
        .and_then(|pct| pct.parse::<f32>().ok())
        .is_some_and(|pct| pct >= 50.0)
}

fn parse_px(value: &str) -> Option<f32> {
    value.trim().strip_suffix("px")?.parse().ok()
}

/// Die Textfarbe, mit der tatsächlich gezeichnet wird. `-webkit-text-fill-color`
/// geht `color` vor; ist sie durchsichtig, malt meist ein Hintergrund durch
/// den Text (`background-clip: text`, #640) — dann gibt es keine bestimmbare
/// Farbe.
fn painted_color(values: &SnapshotValues) -> Option<Color> {
    values
        .get("-webkit-text-fill-color")
        .or_else(|| values.get("color"))
        .and_then(parse_color)
        .filter(|c| c.a > 0)
}

fn computed_style(
    display: String,
    values: Option<&SnapshotValues>,
    background: Option<Color>,
) -> ComputedStyle {
    let get = |p: &str| values.and_then(|v| v.get(p));
    let owned = |p: &str| get(p).map(str::to_string);
    ComputedStyle {
        color: values.and_then(painted_color),
        background_color: background,
        font_size_px: get("font-size").and_then(parse_px),
        font_weight: get("font-weight").and_then(|w| w.trim().parse().ok()),
        display: Some(display),
        visibility: owned("visibility"),
        list_style_type: owned("list-style-type"),
        text_decoration_line: owned("text-decoration-line"),
        font_style: owned("font-style"),
        font_family: owned("font-family"),
        border_bottom_style: owned("border-bottom-style"),
        appearance: owned("appearance"),
        border_top_style: owned("border-top-style"),
        border_top_width_px: get("border-top-width").and_then(parse_px),
        border_top_color: get("border-top-color").and_then(parse_color),
        own_background_color: get("background-color").and_then(parse_color),
    }
}

/// Um wie viel der Inhalt über den Kasten hinausreicht, auf den Achsen, deren
/// `overflow` Scrollen zulässt (`auto`, `scroll`): `scrollWidth −
/// clientWidth` und `scrollHeight − clientHeight` aus den DOM-Rechtecken des
/// Snapshots, das Größere von beiden. `0` bei `visible`, `hidden`, `clip`.
fn scroll_overflow(values: &SnapshotValues, scroll: Option<Rect>, client: Option<Rect>) -> f32 {
    let (Some(scroll), Some(client)) = (scroll, client) else {
        return 0.0;
    };
    let scrolls = |axis: &str| matches!(values.get(axis), Some("auto" | "scroll"));
    let mut overflow: f32 = 0.0;
    if scrolls("overflow-x") {
        overflow = overflow.max(scroll.width - client.width);
    }
    if scrolls("overflow-y") {
        overflow = overflow.max(scroll.height - client.height);
    }
    overflow
}

/// Eine berechnete Dauer in Sekunden: `1.5s` oder `200ms`. `auto` gilt bei
/// CSS-Animationen als `0s`.
fn parse_seconds(value: &str) -> Option<f32> {
    let value = value.trim();
    if value == "auto" {
        return Some(0.0);
    }
    if let Some(ms) = value.strip_suffix("ms") {
        return ms.parse::<f32>().ok().map(|ms| ms / 1000.0);
    }
    value.strip_suffix('s')?.parse().ok()
}

/// Ob auf dem Element eine Animation endlos läuft: Name nicht `none`, Dauer
/// über 0, `infinite` und nicht `paused`. Die Listen der `animation-*`-Werte
/// gehören paarweise zusammen; eine kürzere wiederholt sich wie in CSS.
fn runs_infinite_animation(values: &SnapshotValues) -> bool {
    let list = |p: &str| -> Vec<String> {
        values
            .get(p)
            .unwrap_or_default()
            .split(',')
            .map(|v| v.trim().to_string())
            .collect()
    };
    let names = list("animation-name");
    let durations = list("animation-duration");
    let counts = list("animation-iteration-count");
    let states = list("animation-play-state");
    let at = |l: &[String], i: usize| l.get(i % l.len().max(1)).cloned().unwrap_or_default();
    names.iter().enumerate().any(|(i, name)| {
        !name.is_empty()
            && name != "none"
            && at(&counts, i) == "infinite"
            && at(&states, i) != "paused"
            && parse_seconds(&at(&durations, i)).is_some_and(|d| d > 0.0)
    })
}

/// Die Layout-Angaben eines Elements mit Layout-Objekt, bis auf `obscured`
/// und `animating` (eigene Durchgänge) und `hides_focus` (braucht die Leisten
/// der Seite, siehe [`focus_hiding_bars`]); `focus_visible` misst dieser Abruf
/// nicht — dafür
/// müsste der Fokus wandern.
fn layout_facts(values: &SnapshotValues) -> Layout {
    let flex = matches!(values.get("display"), Some("flex" | "inline-flex"));
    let min_width_px = match values.get("min-width") {
        Some("auto") => Some(0.0),
        Some(v) => parse_px(v),
        None => None,
    };
    Layout {
        flex_reversed: Some(
            flex && values
                .get("flex-direction")
                .is_some_and(|d| d.ends_with("-reverse")),
        ),
        order: values.get("order").and_then(|o| o.trim().parse().ok()),
        min_width_px,
        cursor_pointer: values.get("cursor").map(|c| c == "pointer"),
        pointer_events_none: values.get("pointer-events").map(|p| p == "none"),
        infinite_animation: Some(runs_infinite_animation(values)),
        ..Layout::default()
    }
}

/// Fixierte und klebende Leisten am oberen Rand, die tiefer reichen als
/// `scroll-padding-top` des Wurzelelements (`Layout::hides_focus`), als
/// Knotenindizes; je Leiste nur die äußerste. `None`, wenn das
/// Wurzelelement, sein Client-Kasten oder ein `scroll-padding-top` in Pixeln
/// fehlt.
///
/// Eine Leiste ist mindestens 20 px hoch und halb so breit wie das
/// Wurzelelement (wie die Überlagerungen in `focus_not_obscured_*`), niedriger
/// als der sichtbare Bereich, sichtbar und beginnt oberhalb von
/// `scroll-padding-top`: fixiert an ihrer Lage im
/// sichtbaren Bereich, klebend an ihrem berechneten `top`.
fn focus_hiding_bars(
    values: &[Option<SnapshotValues>],
    bounds: &[Option<Rect>],
    client: &[Option<Rect>],
    parents: &[i64],
    names: &[&str],
    scroll_y: f32,
) -> Option<HashSet<usize>> {
    let root = (0..names.len()).find(|&i| names[i] == "HTML" && values[i].is_some())?;
    let root_values = values[root].as_ref()?;
    let padding = match root_values.get("scroll-padding-top") {
        Some("auto") => 0.0,
        Some(v) => parse_px(v)?,
        None => return None,
    };
    let width = bounds[root]?.width;
    // Der Client-Kasten des Wurzelelements ist der sichtbare Bereich.
    let viewport_height = client[root]?.height;
    let mut bars = HashSet::new();
    for i in 0..values.len() {
        let (Some(v), Some(b)) = (&values[i], bounds[i]) else {
            continue;
        };
        let top = match v.get("position") {
            Some("fixed") => b.y - scroll_y,
            Some("sticky") => match v.get("top").and_then(parse_px) {
                Some(top) => top,
                None => continue,
            },
            _ => continue,
        };
        let visible = v.get("visibility") != Some("hidden")
            && v.get("opacity").and_then(|o| o.parse::<f32>().ok()) != Some(0.0);
        // Was den ganzen sichtbaren Bereich füllt, ist keine Leiste, sondern
        // eine Überlagerung (Einwilligungsdialog) oder die Seite selbst.
        if !visible || b.height < 20.0 || b.width < width / 2.0 || b.height >= viewport_height {
            continue;
        }
        if top > padding + 1.0 || top + b.height <= padding + 1.0 {
            continue;
        }
        let mut current = parents.get(i).copied().unwrap_or(-1);
        let mut nested = false;
        while let Ok(parent) = usize::try_from(current) {
            if bars.contains(&parent) {
                nested = true;
                break;
            }
            current = parents.get(parent).copied().unwrap_or(-1);
        }
        if !nested {
            bars.insert(i);
        }
    }
    Some(bars)
}

fn rect(r: &Rectangle) -> Option<Rect> {
    match r.inner().as_slice() {
        [x, y, width, height] => Some(Rect {
            x: *x as f32,
            y: *y as f32,
            width: *width as f32,
            height: *height as f32,
        }),
        _ => None,
    }
}

impl LayoutStyles {
    pub fn len(&self) -> usize {
        self.by_backend.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_backend.is_empty()
    }

    /// Aus der Antwort von `DOMSnapshot.captureSnapshot` mit
    /// `computedStyles = SNAPSHOT_STYLES`.
    pub fn from_snapshot(snapshot: &CaptureSnapshotReturns) -> Self {
        let string = |i: i64| {
            usize::try_from(i)
                .ok()
                .and_then(|i| snapshot.strings.get(i))
        };
        let mut by_backend = HashMap::new();
        let mut whitespace_before = HashSet::new();
        let mut whitespace_last = HashSet::new();
        for (document_index, document) in snapshot.documents.iter().enumerate() {
            let nodes = &document.nodes;
            let (Some(backend), Some(types), Some(parents)) = (
                nodes.backend_node_id.as_ref(),
                nodes.node_type.as_ref(),
                nodes.parent_index.as_ref(),
            ) else {
                continue;
            };
            // Werte und Rahmen des ersten Layout-Objekts je Knoten. Elemente
            // und Textknoten getrennt: Ein Textknoten trägt die Werte seines
            // Elternelements, auch dessen Hintergrund, und darf deshalb nicht
            // als eigene Schicht zählen.
            let mut element_values: Vec<Option<SnapshotValues>> =
                (0..backend.len()).map(|_| None).collect();
            let mut text_values: Vec<Option<SnapshotValues>> =
                (0..backend.len()).map(|_| None).collect();
            let mut bounds: Vec<Option<Rect>> = vec![None; backend.len()];
            let mut overflow: Vec<Option<f32>> = vec![None; backend.len()];
            let mut client: Vec<Option<Rect>> = vec![None; backend.len()];
            let rect_at = |rects: &Option<Vec<Rectangle>>, i: usize| {
                rects.as_ref().and_then(|r| r.get(i)).and_then(rect)
            };
            let mut renders_below = vec![false; backend.len()];
            for (layout_index, &node_index) in document.layout.node_index.iter().enumerate() {
                let Ok(node_index) = usize::try_from(node_index) else {
                    continue;
                };
                let slot = if types.get(node_index) == Some(&ELEMENT_NODE) {
                    &mut element_values[node_index]
                } else {
                    &mut text_values[node_index]
                };
                if slot.is_none() {
                    if let Some(values) = document.layout.styles.get(layout_index) {
                        let values = SnapshotValues(
                            values
                                .inner()
                                .iter()
                                .map(|v| string(*v.inner()).cloned())
                                .collect(),
                        );
                        bounds[node_index] =
                            document.layout.bounds.get(layout_index).and_then(rect);
                        client[node_index] = rect_at(&document.layout.client_rects, layout_index);
                        overflow[node_index] = Some(scroll_overflow(
                            &values,
                            rect_at(&document.layout.scroll_rects, layout_index),
                            client[node_index],
                        ));
                        *slot = Some(values);
                    }
                }
                // Jeder Vorfahre eines gerenderten Knotens hat etwas
                // Gerendertes unter sich.
                let mut current = parents.get(node_index).copied().unwrap_or(-1);
                while let Ok(parent) = usize::try_from(current) {
                    if renders_below[parent] {
                        break;
                    }
                    renders_below[parent] = true;
                    current = parents.get(parent).copied().unwrap_or(-1);
                }
            }
            // Der Snapshot steht in Dokumentreihenfolge; je Elternknoten wird
            // vermerkt, ob zuletzt ein Leerraum-Textknoten kam. Nebenbei: der
            // erste gerenderte Textknoten je Element.
            let values = nodes.node_value.as_ref();
            let mut pending = vec![false; backend.len()];
            let mut first_text: Vec<Option<usize>> = vec![None; backend.len()];
            let mut own_text = vec![false; backend.len()];
            for (i, id) in backend.iter().enumerate() {
                let Some(parent) = parents.get(i).and_then(|p| usize::try_from(*p).ok()) else {
                    continue;
                };
                if text_values[i].is_some() && first_text[parent].is_none() {
                    first_text[parent] = Some(i);
                }
                let text = (types.get(i) == Some(&TEXT_NODE))
                    .then(|| {
                        values
                            .and_then(|v| v.get(i))
                            .and_then(|v| string(*v.inner()))
                    })
                    .flatten();
                let blank = text.is_some_and(|t| t.trim().is_empty());
                if text.is_some_and(|t| !t.trim().is_empty()) {
                    own_text[parent] = true;
                }
                if blank {
                    pending[parent] = true;
                    continue;
                }
                if std::mem::take(&mut pending[parent]) {
                    whitespace_before.insert(*id.inner());
                }
            }
            for (i, open) in pending.into_iter().enumerate() {
                if open {
                    whitespace_last.insert(*backend[i].inner());
                }
            }
            let names: Vec<&str> = (0..backend.len())
                .map(|i| {
                    nodes
                        .node_name
                        .as_ref()
                        .and_then(|n| n.get(i))
                        .and_then(|v| string(*v.inner()))
                        .map_or("", String::as_str)
                })
                .collect();
            let overlap = Overlap::new(&element_values, &bounds, parents, &names);
            // Leisten über dem Fokus nur im Hauptdokument: Ein Frame hat
            // eigene Koordinaten und einen eigenen Scrollbereich.
            let hiding_bars = (document_index == 0)
                .then(|| {
                    focus_hiding_bars(
                        &element_values,
                        &bounds,
                        &client,
                        parents,
                        &names,
                        document.scroll_offset_y.unwrap_or(0.0) as f32,
                    )
                })
                .flatten();
            let mut memo: Vec<Option<Option<Color>>> = vec![None; backend.len()];
            for (i, id) in backend.iter().enumerate() {
                if types.get(i) != Some(&ELEMENT_NODE) {
                    continue;
                }
                let background =
                    backdrop(i, &element_values, parents, &mut memo).filter(|_| !overlap.covers(i));
                let style = match &element_values[i] {
                    Some(v) => computed_style(
                        v.get("display").unwrap_or_default().to_string(),
                        Some(v),
                        background,
                    ),
                    // Ein Element ohne eigenen Kasten: `display: contents`
                    // (etwa ein `<slot>`) zeichnet seinen Text mit den
                    // eigenen vererbten Werten, und die führt der Textknoten.
                    None if renders_below[i] => computed_style(
                        "contents".to_string(),
                        first_text[i].and_then(|t| text_values[t].as_ref()),
                        background,
                    ),
                    None => computed_style("none".to_string(), None, None),
                };
                let pairs = if overlap.covers(i) {
                    None
                } else {
                    let text = element_values[i]
                        .as_ref()
                        .or_else(|| first_text[i].and_then(|t| text_values[t].as_ref()));
                    color_pairs(i, &element_values, text, parents)
                };
                let visually_hidden =
                    (style.display.as_deref() != Some("none")).then(|| overlap.visually_hidden(i));
                let layout = element_values[i].as_ref().map(|v| {
                    let mut layout = layout_facts(v);
                    layout.hides_focus = hiding_bars.as_ref().map(|bars| bars.contains(&i));
                    layout
                });
                by_backend.insert(
                    *id.inner(),
                    LayoutStyle {
                        style,
                        bounds: bounds[i],
                        scroll_overflow_px: overflow[i],
                        visually_hidden,
                        // Der Durchgang misst nur im Hauptdokument.
                        own_text: document_index == 0 && own_text[i],
                        main_document: document_index == 0,
                        layout,
                        color_pairs: pairs,
                        fixed_or_sticky: element_values[i]
                            .as_ref()
                            .is_some_and(|v| matches!(v.get("position"), Some("fixed" | "sticky"))),
                        overflow_clips: element_values[i].as_ref().is_some_and(|v| {
                            ["overflow-x", "overflow-y"]
                                .iter()
                                .any(|p| matches!(v.get(p), Some("hidden" | "clip")))
                        }),
                    },
                );
            }
        }
        Self {
            by_backend,
            whitespace_before,
            whitespace_last,
            obscured: None,
            animating: None,
            top_hits: None,
            backdrops: HashMap::new(),
            probes: Probes::default(),
        }
    }
}

/// Elemente mit eigenem Text, deren Mitte im sichtbaren Bereich liegt und
/// dort von einem fremden fixierten oder klebenden Element überdeckt wird —
/// etwa einem Cookie-Banner (#716 Fall 7). `elementFromPoint` an der Mitte,
/// durch offene Shadow Roots hinab wie in der lokalen Kontrastregel; ein
/// Element mit `pointer-events: none` trifft es nicht.
const OBSCURED_JS: &str = include_str!("js/obscured.js");

/// Elemente, auf denen eine *endliche* Animation oder ein Übergang noch läuft
/// (`document.getAnimations()`, `playState` `running`, endliches `endTime`) —
/// ihre Größe ist noch nicht die endgültige (#706). Endlose Animationen
/// zählen nicht, sie kommen nie zur Ruhe. Höchstens 200, die Zahl der
/// `describeNode`-Aufrufe bleibt begrenzt.
const ANIMATING_JS: &str = include_str!("js/animating.js");

/// Paint order for the visual audit: for each text or interactive element in
/// the viewport the elements topmost at five sample points (centre and four
/// inset corners). One script call returns the elements plus an index table
/// as the last, string-valued item; one `describeNode` per distinct element
/// maps them to backend ids. Result: candidate backend id -> hit backend ids.
const TOP_NODES_JS: &str = include_str!("js/top_nodes.js");

async fn fetch_top_hits(page: &Page) -> Result<HashMap<i64, Vec<i64>>> {
    let group = "ams-top-nodes";
    let failed = |what: &str, e: String| AuditError::AXTreeExtractionFailed {
        reason: format!("Paint-Reihenfolge: {what}: {e}"),
    };
    let params = EvaluateParams::builder()
        .expression(TOP_NODES_JS)
        .object_group(group)
        .return_by_value(false)
        .build()
        .map_err(|e| failed("Parameter", e))?;
    let result = async {
        let evaluated = page
            .execute(params)
            .await
            .map_err(|e| failed("Skript", e.to_string()))?;
        if let Some(exception) = &evaluated.result.exception_details {
            return Err(failed("Skript", exception.text.clone()));
        }
        let Some(list) = evaluated.result.result.object_id.clone() else {
            return Err(failed("Skript", "keine Liste".to_string()));
        };
        let properties = page
            .execute(
                GetPropertiesParams::builder()
                    .object_id(list)
                    .own_properties(true)
                    .build()
                    .map_err(|e| failed("Parameter", e))?,
            )
            .await
            .map_err(|e| failed("Liste", e.to_string()))?;
        let mut indexed: Vec<(usize, &_)> = properties
            .result
            .result
            .iter()
            .filter_map(|p| Some((p.name.parse::<usize>().ok()?, p)))
            .collect();
        indexed.sort_by_key(|(i, _)| *i);
        let table = indexed
            .last()
            .and_then(|(_, p)| {
                p.value
                    .as_ref()?
                    .value
                    .as_ref()?
                    .as_str()
                    .map(str::to_owned)
            })
            .ok_or_else(|| failed("Skript", "keine Tabelle".to_string()))?;
        let table: Vec<(usize, Vec<usize>)> =
            serde_json::from_str(&table).map_err(|e| failed("Tabelle", e.to_string()))?;
        let describes = indexed
            .iter()
            .take(indexed.len() - 1)
            .filter_map(|(_, p)| p.value.as_ref()?.object_id.clone())
            .map(|id| page.execute(DescribeNodeParams::builder().object_id(id).build()));
        let mut backend = Vec::new();
        for described in futures::future::join_all(describes).await {
            let described = described.map_err(|e| failed("describeNode", e.to_string()))?;
            backend.push(*described.result.node.backend_node_id.inner());
        }
        let mut hits = HashMap::new();
        for (candidate, tops) in table {
            let Some(candidate) = backend.get(candidate) else {
                continue;
            };
            let tops = tops
                .iter()
                .filter_map(|i| backend.get(*i).copied())
                .collect();
            hits.insert(*candidate, tops);
        }
        Ok(hits)
    }
    .await;
    if let Err(e) = page.execute(ReleaseObjectGroupParams::new(group)).await {
        debug!("Objektgruppe {group} nicht freigegeben: {e}");
    }
    result
}

/// Backend-IDs der Elemente, die `expression` als Array liefert: ein
/// Skriptaufruf, ein Aufruf für die Liste, dann je Element ein
/// `describeNode` — die Durchgänge liefern meist keines oder eine Handvoll,
/// nicht eines je Element der Seite. Die Verweise liegen in der Objektgruppe
/// `group` und werden gesammelt freigegeben.
async fn fetch_element_ids(
    page: &Page,
    pass: &str,
    expression: &str,
    group: &str,
) -> Result<HashSet<i64>> {
    let failed = |what: &str, e: String| AuditError::AXTreeExtractionFailed {
        reason: format!("{pass}: {what}: {e}"),
    };
    let params = EvaluateParams::builder()
        .expression(expression)
        .object_group(group)
        .return_by_value(false)
        .build()
        .map_err(|e| failed("Parameter", e))?;
    let result = async {
        let evaluated = page
            .execute(params)
            .await
            .map_err(|e| failed("Skript", e.to_string()))?;
        if let Some(exception) = &evaluated.result.exception_details {
            return Err(failed("Skript", exception.text.clone()));
        }
        let Some(list) = evaluated.result.result.object_id.clone() else {
            return Err(failed("Skript", "keine Liste".to_string()));
        };
        let properties = page
            .execute(
                GetPropertiesParams::builder()
                    .object_id(list)
                    .own_properties(true)
                    .build()
                    .map_err(|e| failed("Parameter", e))?,
            )
            .await
            .map_err(|e| failed("Liste", e.to_string()))?;
        let describes = properties
            .result
            .result
            .iter()
            .filter(|p| p.name.parse::<usize>().is_ok())
            .filter_map(|p| p.value.as_ref()?.object_id.clone())
            .map(|id| page.execute(DescribeNodeParams::builder().object_id(id).build()));
        let mut ids = HashSet::new();
        for described in futures::future::join_all(describes).await {
            let described = described.map_err(|e| failed("describeNode", e.to_string()))?;
            ids.insert(*described.result.node.backend_node_id.inner());
        }
        Ok(ids)
    }
    .await;
    if let Err(e) = page.execute(ReleaseObjectGroupParams::new(group)).await {
        debug!("Objektgruppe {group} nicht freigegeben: {e}");
    }
    result
}

/// Der `DOMSnapshot` der ganzen Seite als [`LayoutStyles`], ohne die
/// Durchgänge und Messungen, die [`fetch_layout_styles`] danach ergänzt.
async fn fetch_snapshot_styles(page: &Page) -> Result<LayoutStyles> {
    let mut params =
        CaptureSnapshotParams::new(SNAPSHOT_STYLES.iter().map(|p| p.to_string()).collect());
    // `scrollRects` und `clientRects` für den Scroll-Überhang.
    params.include_dom_rects = Some(true);
    let response = page
        .execute(params)
        .await
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("DOMSnapshot.captureSnapshot fehlgeschlagen: {e}"),
        })?;
    Ok(LayoutStyles::from_snapshot(&response.result))
}

/// Holt [`LayoutStyles`] für die ganze Seite in einem CDP-Aufruf.
async fn fetch_layout_styles(page: &Page, selection: ProbeSelection) -> Result<LayoutStyles> {
    // Vor dem Snapshot, damit alle denselben Stand sehen. Scheitert ein
    // Durchgang, bleibt sein Feld ungemessen statt „nein".
    let pass = |result: Result<HashSet<i64>>| match result {
        Ok(ids) => Some(ids),
        Err(e) => {
            warn!("{e}");
            None
        }
    };
    let obscured =
        pass(fetch_element_ids(page, "Überdeckungsdurchgang", OBSCURED_JS, "ams-obscured").await);
    let animating =
        pass(fetch_element_ids(page, "Animationsdurchgang", ANIMATING_JS, "ams-animating").await);
    let top_hits = match fetch_top_hits(page).await {
        Ok(hits) => Some(hits),
        Err(e) => {
            warn!("{e}");
            None
        }
    };
    let mut styles = fetch_snapshot_styles(page).await?;
    styles.top_hits = top_hits;
    styles.obscured = obscured;
    styles.animating = animating;
    styles.backdrops = backdrops_or_none(
        tokio::time::timeout(SAMPLE_TIMEOUT, sample_backdrops(page, &styles)).await,
    );
    // Zuletzt: Die berührenden Messungen stellen Fokus, Scrollposition und
    // Wert wieder her, ehe etwas anderes die Seite liest; der Snapshot und die
    // Abtastung oben sahen die Seite unberührt.
    styles.probes = run_probes(page, selection).await;
    Ok(styles)
}

/// Obergrenze für die ganze Abtastung — Bildschirmfoto und Dekodierung. Eine
/// Seite, die das Foto nie liefert, hielte sonst den ganzen Audit an.
const SAMPLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Scheitert die Abtastung oder läuft sie in [`SAMPLE_TIMEOUT`], bekommt
/// kein Element einen abgetasteten Hintergrund — der Text bleibt `UNTESTED`,
/// der Audit läuft weiter.
fn backdrops_or_none(
    sampled: std::result::Result<Result<HashMap<i64, Vec<f64>>>, tokio::time::error::Elapsed>,
) -> HashMap<i64, Vec<f64>> {
    match sampled {
        Ok(Ok(backdrops)) => backdrops,
        Ok(Err(e)) => {
            warn!("{e}");
            HashMap::new()
        }
        Err(_) => {
            warn!(
                "Hintergrund-Abtastung nach {} s abgebrochen; Text ohne bestimmbaren Hintergrund bleibt ungeprueft",
                SAMPLE_TIMEOUT.as_secs()
            );
            HashMap::new()
        }
    }
}

/// Höchstens so viele Elemente werden je Abzug abgetastet, die größten zuerst
/// — wie die frühere lokale Kontrastregel (#527).
const MAX_SAMPLED: usize = 150;

/// Bis zu dieser Tiefe (CSS-Pixel ab Dokumentanfang) wird abgetastet. Das
/// Foto deckt die Kandidaten bis hierhin ab; was tiefer liegt, bleibt
/// `UNTESTED`. Begrenzt Speicher und Zeit auf sehr langen Seiten — ein
/// Canvas in Chrome ist ohnehin höchstens 32767 px hoch.
const MAX_SAMPLE_DEPTH: f32 = 30000.0;

/// Obergrenze für das dekodierte Foto (RGBA), 256 MiB: Ein Foto bis
/// [`MAX_SAMPLE_DEPTH`] Tiefe überschreitet die 64 MiB des Standards schon bei
/// einer Seite von 800 px Breite.
const MAX_SAMPLE_IMAGE_BYTES: usize = 256 * 1024 * 1024;

/// Höchstens so viele Pixel je Element gehen in die Stichprobe; größere Kästen
/// werden auf einem gleichmäßigen Raster ausgedünnt.
const SAMPLES_PER_ELEMENT: usize = 2500;

/// Tastet die Pixel hinter Text ab, dessen Hintergrund sich aus den Stilen
/// nicht bestimmen lässt (Bild, Verlauf, positioniertes Bild darunter): ein
/// Bildschirmfoto über den sichtbaren Bereich hinaus (`captureBeyondViewport`),
/// zugeschnitten auf die Kandidaten, in CSS-Pixeln (`scale = 1 /
/// devicePixelRatio`), einmal in Rust dekodiert (`pixel_diff::png_codec`); je
/// Element die Leuchtdichten im Kasten über `visual_audit::sample_backdrop`,
/// Alpha gegen Weiß verrechnet.
/// Glyphenpixel liegen mit in der Stichprobe; die Regel urteilt deshalb über
/// Median und 40. Perzentil.
/// Die Kandidaten der Abtastung ([`sample_backdrops`]): Elemente mit eigenem Text im
/// Hauptdokument, dargestellt, mit Textfarbe, aber ohne bestimmbaren
/// Hintergrund, weder optisch verborgen noch überdeckt, ganz im Dokument
/// bis `(Breite, Tiefe)` in Dokumentkoordinaten wie die Rahmen des
/// Snapshots. Überdeckt heißt: beim Messen im sichtbaren Bereich verdeckt
/// (`OBSCURED_JS`); was darunter liegt, gilt nicht als verdeckt. Die
/// größten zuerst, seitenweit höchstens [`MAX_SAMPLED`]; je Kandidat
/// Backend-ID und Rahmen.
fn sample_candidates(styles: &LayoutStyles, area: (f32, f32)) -> Vec<(i64, Rect)> {
    let (width, depth) = area;
    let obscured = |id: &i64| styles.obscured.as_ref().is_some_and(|o| o.contains(id));
    let mut candidates: Vec<(i64, Rect)> = styles
        .by_backend
        .iter()
        .filter(|(id, e)| {
            e.own_text
                && e.style.color.is_some()
                && e.style.background_color.is_none()
                && e.style.display.as_deref() != Some("none")
                && e.style.visibility.as_deref() != Some("hidden")
                && e.visually_hidden != Some(true)
                && !obscured(id)
        })
        .filter_map(|(id, e)| {
            let r = e.bounds.filter(|b| !b.is_empty())?;
            (r.x >= 0.0 && r.y >= 0.0 && r.x + r.width <= width && r.y + r.height <= depth)
                .then_some((*id, r))
        })
        .collect();
    candidates.sort_by(|a, b| b.1.area().total_cmp(&a.1.area()).then(a.0.cmp(&b.0)));
    candidates.truncate(MAX_SAMPLED);
    candidates
}

/// Das kleinste Rechteck um alle Kandidaten, auf ganze CSS-Pixel gerundet —
/// der Zuschnitt des Bildschirmfotos.
fn clip_around(candidates: &[(i64, Rect)]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0.0f32, 0.0f32);
    for (_, r) in candidates {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.width);
        y1 = y1.max(r.y + r.height);
    }
    let (x0, y0) = (x0.floor(), y0.floor());
    Rect {
        x: x0,
        y: y0,
        width: x1.ceil() - x0,
        height: y1.ceil() - y0,
    }
}

/// Siehe oben. Ohne Kandidaten kein Bildschirmfoto.
async fn sample_backdrops(page: &Page, styles: &LayoutStyles) -> Result<HashMap<i64, Vec<f64>>> {
    let failed = |what: &str, e: String| AuditError::AXTreeExtractionFailed {
        reason: format!("Hintergrund-Abtastung: {what}: {e}"),
    };
    let document: Vec<f64> = page
        .evaluate(
            "[document.documentElement.scrollWidth, document.documentElement.scrollHeight, window.devicePixelRatio || 1]",
        )
        .await
        .map_err(|e| failed("Dokumentgröße", e.to_string()))?
        .into_value()
        .map_err(|e| failed("Dokumentgröße", e.to_string()))?;
    let [width, height, dpr] = document[..] else {
        return Err(failed("Dokumentgröße", format!("{document:?}")));
    };
    let candidates = sample_candidates(
        styles,
        (width as f32, (height as f32).min(MAX_SAMPLE_DEPTH)),
    );
    if candidates.is_empty() {
        return Ok(HashMap::new());
    }
    let clip = clip_around(&candidates);
    let shot = page
        .screenshot(
            ScreenshotParams::builder()
                .format(CaptureScreenshotFormat::Png)
                .clip(Viewport {
                    x: f64::from(clip.x),
                    y: f64::from(clip.y),
                    width: f64::from(clip.width),
                    height: f64::from(clip.height),
                    scale: 1.0 / dpr.max(0.1),
                })
                .capture_beyond_viewport(true)
                .build(),
        )
        .await
        .map_err(|e| failed("Bildschirmfoto", e.to_string()))?;
    let image = pixel_diff::png_codec::decode_png_with_limit(&shot, MAX_SAMPLE_IMAGE_BYTES)
        .map_err(|e| failed("Bildschirmfoto dekodieren", e.to_string()))?;
    Ok(sample_from_image(image.as_view(), &candidates, &clip))
}

/// Die Leuchtdichten hinter jedem Kandidaten aus dem zugeschnittenen Foto.
/// Das Foto liegt in CSS-Pixeln (`scale = 1 / devicePixelRatio`), sein Ursprung
/// ist die linke obere Ecke von `clip`; ein Kandidat ohne bestimmbare Probe
/// (außerhalb des Bilds, leer) fehlt im Ergebnis.
fn sample_from_image(
    view: pixel_diff::RgbaView<'_>,
    candidates: &[(i64, Rect)],
    clip: &Rect,
) -> HashMap<i64, Vec<f64>> {
    let white = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    let options = visual_audit::SampleOptions {
        max_samples: SAMPLES_PER_ELEMENT,
        ..Default::default()
    };
    candidates
        .iter()
        .filter_map(|(id, r)| {
            let local = Rect {
                x: r.x - clip.x,
                y: r.y - clip.y,
                width: r.width,
                height: r.height,
            };
            let backdrop = visual_audit::sample_backdrop_with(view, local, 1.0, white, &options)?;
            (!backdrop.luminance.is_empty()).then_some((*id, backdrop.luminance))
        })
        .collect()
}

/// [`CdpDocument`] mit Tier 3, siehe [`CdpDocument::rendered`].
pub struct RenderedCdpDocument<'d> {
    doc: &'d CdpDocument,
    styles: &'d LayoutStyles,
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

impl Document for CdpDocument {
    type N<'a>
        = ArenaNode<'a>
    where
        Self: 'a;

    fn root(&self) -> Self::N<'_> {
        self.arena.root()
    }

    fn node_count(&self) -> Option<usize> {
        self.arena.node_count()
    }
}

impl Semantics for CdpDocument {
    fn role<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        self.chrome_role(node)
            .and_then(aria_role)
            .map(str::to_string)
    }

    fn accessible_name<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        let facts = self.facts(node)?;
        facts.spec_name.clone().or_else(|| facts.name.clone())
    }

    fn name_source<'n>(&'n self, node: Self::N<'n>) -> Option<SharedNameSource> {
        let facts = self.facts(node)?;
        if facts.spec_name.is_some() {
            return Some(SharedNameSource::Contents);
        }
        facts.name_source
    }

    /// Chromes berechnete Beschreibung aus dem AX-Baum, wie zuvor die lokale
    /// Regel sie las (#919).
    fn accessible_description<'n>(&'n self, node: Self::N<'n>) -> Option<String> {
        self.facts(node)?.description.clone()
    }

    /// Ein Element ohne Gegenstück im Accessibility-Tree hat Chrome gar nicht
    /// erst exponiert — etwa der Inhalt eines geschlossenen `<details>`, den
    /// Chrome über `content-visibility` ausblendet, während der DOMSnapshot
    /// `display` und `visibility` unverändert meldet. Ohne diese Regel bekam
    /// jeder Link darin einen leeren Namen und einen `FAIL` (geographia.eu:
    /// 22 Karten in `details.more`). Gilt nur, wenn der Baum überhaupt Fakten
    /// trägt; ein gescheiterter Abgleich soll nicht alles verschwinden lassen.
    ///
    /// A text node without its own entry is ignored when an ancestor element
    /// is excluded together with its subtree; text in a generic container
    /// Chrome merely leaves out stays exposed (#783).
    fn is_ignored<'n>(&'n self, node: Self::N<'n>) -> bool {
        match self.facts(node) {
            Some(f) => f.ignored,
            None if node.kind() == NodeKind::Text => {
                a11y_dom::ancestors(node).any(|a| self.facts(a).is_some_and(|f| f.excludes_subtree))
            }
            None => !self.ax.is_empty() && node.kind() == NodeKind::Element,
        }
    }
}

/// Übersetzt auditmysites `NameSource` in die geteilte Fassung.
///
/// Bewusst unvollständig: auditmysites Extractor fasst `aria-label`, `alt` und
/// andere Attributquellen zu `Attribute` zusammen und `aria-labelledby` wie
/// `<label for>` zu `RelatedElement`. Diese Information ist an der Stelle schon
/// verloren, und sie hier zu raten hieße, eine Tatsache zu behaupten, die der
/// Baum nicht hergibt. Für die mehrdeutigen Fälle bleibt es deshalb bei `None`
/// — das Trait sieht genau das als Vorgabe vor. Die feine Angabe kommt getrennt
/// über [`CdpDocument::with_chrome_name_sources`].
fn map_name_source(src: NameSource) -> Option<SharedNameSource> {
    match src {
        NameSource::Contents => Some(SharedNameSource::Contents),
        NameSource::Placeholder => Some(SharedNameSource::Placeholder),
        NameSource::Title => Some(SharedNameSource::Title),
        NameSource::Attribute | NameSource::RelatedElement => None,
    }
}

/// Übersetzt Chromes feine Kennung in die geteilte Fassung. Quellen ohne
/// Gegenstück dort (`legend`, `tablecaption`, `figcaption`, `title-element`,
/// …) bleiben `None`.
fn shared_name_source(label: &str) -> Option<SharedNameSource> {
    Some(match label {
        "aria-label" => SharedNameSource::AriaLabel,
        "aria-labelledby" => SharedNameSource::AriaLabelledBy,
        "label" => SharedNameSource::Label,
        "title" => SharedNameSource::Title,
        "alt" => SharedNameSource::Alt,
        "placeholder" => SharedNameSource::Placeholder,
        "contents" => SharedNameSource::Contents,
        "value" => SharedNameSource::Value,
        _ => return None,
    })
}

/// Baut die Nachschlagetabelle Backend-Node-ID -> AX-Werte.
fn index_ax_tree(ax_tree: &AXTree) -> HashMap<i64, AxFacts> {
    let mut map = HashMap::new();
    for node in ax_tree.iter_all() {
        let Some(backend) = node.backend_dom_node_id else {
            continue;
        };
        map.insert(
            backend,
            AxFacts {
                ax_node_id: node.node_id.clone(),
                role: node.role.clone(),
                name: node.name.clone(),
                name_source: node.name_source.and_then(map_name_source),
                description: node.description.clone(),
                chrome_name_source: None,
                spec_name: None,
                ignored: node.ignored,
                excludes_subtree: node.ignored
                    && node
                        .ignored_reasons
                        .iter()
                        .any(|r| SUBTREE_EXCLUDING_REASONS.contains(&r.name.as_str())),
            },
        );
    }
    map
}

/// Der lesbare Tagname eines CDP-Knotens, kleingeschrieben und ohne Präfix.
fn local_name_of(node: &CdpNode) -> String {
    if !node.local_name.is_empty() {
        node.local_name.to_ascii_lowercase()
    } else {
        node.node_name.to_ascii_lowercase()
    }
}

/// Zustand beim Umkopieren des CDP-Baums in die Arena.
struct Walk<'l, 'n> {
    builder: Option<a11y_dom::ArenaBuilder>,
    backend_ids: Vec<Option<i64>>,
    /// Wenn gesetzt, werden die Leerraum-Textknoten ergänzt, die
    /// `DOM.getDocument` auslässt (siehe [`LayoutStyles`]).
    layout: Option<&'l LayoutStyles>,
    /// Jeder Knoten nach Backend-ID, damit ein `<slot>` die ihm zugewiesenen
    /// Light-DOM-Knoten findet.
    by_backend: HashMap<i64, &'n CdpNode>,
}

/// Merkt sich jeden Knoten des Dokuments einschließlich der Shadow-Roots
/// nach seiner Backend-ID.
fn index_nodes<'n>(node: &'n CdpNode, map: &mut HashMap<i64, &'n CdpNode>) {
    map.insert(*node.backend_node_id.inner(), node);
    for child in node.shadow_roots.iter().flatten() {
        index_nodes(child, map);
    }
    for child in node.children.iter().flatten() {
        index_nodes(child, map);
    }
}

impl<'n> Walk<'_, 'n> {
    /// Jeder Push in die Arena wird hier gespiegelt, damit Arena-Index und
    /// `backend_ids`-Index nicht auseinanderlaufen.
    fn record(&mut self, backend: Option<i64>) {
        self.backend_ids.push(backend);
    }

    fn with<F>(&mut self, f: F)
    where
        F: FnOnce(a11y_dom::ArenaBuilder) -> a11y_dom::ArenaBuilder,
    {
        let b = self.builder.take().expect("builder liegt immer vor");
        self.builder = Some(f(b));
    }

    fn element(&mut self, node: &CdpNode) {
        let name = local_name_of(node);
        self.with(|b| b.open(&name));
        self.record(Some(*node.backend_node_id.inner()));

        if let Some(attrs) = &node.attributes {
            for pair in attrs.as_chunks::<2>().0 {
                let (k, v) = (pair[0].to_ascii_lowercase(), pair[1].clone());
                self.with(move |b| b.attr(&k, &v));
            }
        }

        // Der flache Baum, wie ihn Browser und Assistenztechnik sehen: Die
        // Kinder eines Shadow-Roots hängen unter dem Host, der Fragment-Knoten
        // selbst bekommt kein Gegenstück. Die Light-DOM-Kinder des Hosts
        // erscheinen nur dort, wo ein `<slot>` sie aufnimmt; ohne Slot werden
        // sie nicht dargestellt. Hingen sie neben dem Shadow-Inhalt, stand auf
        // einer realen Behördenseite jede `<ul><slot>` leer da und jedes per Slot
        // gelieferte `role="listitem"` ausserhalb einer Liste.
        //
        // User-Agent-Shadow-Roots bleiben aussen vor: Die Tag-/Monat-/Jahr-
        // Felder eines `<input type=date>` sind `role="spinbutton"` ohne
        // `aria-valuenow` -- aber sie gehoeren dem Browser, nicht dem Autor,
        // und kein Autor kann sie beheben. Die frueheren DOM-Regeln kamen per
        // Skript gar nicht an sie heran (#656); ohne diesen Filter meldete
        // `aria/required-attribute-missing` jedes Datumsfeld (#690).
        let mut is_host = false;
        for shadow in node
            .shadow_roots
            .iter()
            .flatten()
            .filter(|s| s.shadow_root_type != Some(ShadowRootType::UserAgent))
        {
            is_host = true;
            // Eigener Baumbereich: IDs darin gelten nur dort (#700).
            self.with(|b| b.shadow_root());
            self.children(shadow);
            self.with(|b| b.end_scope());
        }

        let assigned: Vec<&'n CdpNode> = if name == "slot" {
            node.distributed_nodes
                .iter()
                .flatten()
                .filter_map(|b| self.by_backend.get(b.backend_node_id.inner()).copied())
                .collect()
        } else {
            Vec::new()
        };
        if !assigned.is_empty() {
            // Eingesetzter Inhalt gehört zum Bereich außen um die Shadow Root,
            // auch wenn er im flachen Baum unter dem Slot hängt.
            self.with(|b| b.slotted());
            for child in assigned {
                self.node(child);
            }
            self.with(|b| b.end_scope());
        } else if !is_host {
            // Ein Slot ohne Zuweisung zeigt seinen Ersatzinhalt.
            self.children(node);
        }
        self.with(|b| b.close());
    }

    fn children(&mut self, node: &CdpNode) {
        let layout = self.layout;
        let blank_before = |n: &CdpNode| {
            layout.is_some_and(|l| l.whitespace_before.contains(n.backend_node_id.inner()))
        };
        for child in node.children.iter().flatten() {
            if blank_before(child) {
                self.blank();
            }
            self.node(child);
        }
        if layout.is_some_and(|l| l.whitespace_last.contains(node.backend_node_id.inner())) {
            self.blank();
        }
    }

    /// Ein ergänzter Leerraum-Textknoten, ohne Backend-ID.
    fn blank(&mut self) {
        self.with(|b| b.text(" "));
        self.record(None);
    }

    fn node(&mut self, node: &CdpNode) {
        match node.node_type {
            ELEMENT_NODE => self.element(node),
            TEXT_NODE => {
                let text = node.node_value.clone();
                self.with(move |b| b.text(&text));
                self.record(Some(*node.backend_node_id.inner()));
            }
            // Kommentare, Doctype, Processing Instructions: für
            // Accessibility-Regeln ohne Bedeutung, siehe `a11y_dom::NodeKind`.
            //
            // `content_document` (Inhalt von iframes) und `template_content`
            // werden bewusst nicht betreten: Ein iframe bringt ein eigenes
            // Dokument mit eigenem `lang` und `title` mit, das als Teil dieses
            // Baums falsche Befunde erzeugen würde. Jedes iframe-Dokument
            // bekommt ein eigenes `CdpDocument` (`audit::frames`, #715).
            _ => {}
        }
    }
}

/// Findet das `<html>`-Element unter dem Dokumentknoten.
///
/// Die Regeln erwarten `<html>` als Wurzel — `document/lang-missing` etwa
/// prüft `doc.root().attr("lang")` und tut gar nichts, wenn die Wurzel kein
/// `html` ist. Ein Baum, der am `#document`-Knoten hängt, liefe also still
/// ins Leere statt einen Befund zu melden.
fn find_html(root: &CdpNode) -> Option<&CdpNode> {
    if root.node_type == ELEMENT_NODE && local_name_of(root) == "html" {
        return Some(root);
    }
    root.children
        .iter()
        .flatten()
        .find_map(|child| find_html(child))
}

/// Baut ein [`CdpDocument`] aus einem CDP-Dokumentknoten und dem AXTree.
///
/// Getrennt von [`fetch_dom_document`], damit der Umbau ohne laufenden Browser
/// geprüft werden kann.
pub fn build_document(root: &CdpNode, ax_tree: &AXTree) -> Result<CdpDocument> {
    build(root, ax_tree, None)
}

fn build(
    root: &CdpNode,
    ax_tree: &AXTree,
    layout: Option<Arc<LayoutStyles>>,
) -> Result<CdpDocument> {
    let html = find_html(root).ok_or_else(|| AuditError::AXTreeExtractionFailed {
        reason: "DOM enthält kein <html>-Element".to_string(),
    })?;

    let mut by_backend = HashMap::new();
    index_nodes(root, &mut by_backend);
    let mut walk = Walk {
        builder: Some(Arena::builder()),
        backend_ids: Vec::new(),
        layout: layout.as_deref(),
        by_backend,
    };
    walk.node(html);

    let arena = walk
        .builder
        .take()
        .expect("builder liegt immer vor")
        .build();
    debug!(
        nodes = arena.len(),
        "DOM für die geteilten Regeln materialisiert"
    );

    Ok(CdpDocument {
        arena,
        backend_ids: walk.backend_ids,
        ax: index_ax_tree(ax_tree),
        layout,
    }
    .with_spec_names_for_figure_links())
}

/// Holt den vollständigen DOM über CDP und verbindet ihn mit dem AXTree.
pub async fn fetch_dom_document(page: &Page, ax_tree: &AXTree) -> Result<CdpDocument> {
    let root = get_document(page).await?;
    let doc = build_document(&root, ax_tree)?;
    if doc.is_empty() {
        warn!("DOM für die geteilten Regeln ist leer");
    }
    Ok(doc)
}

/// Wie [`fetch_dom_document`], dazu berechnete Stile, Geometrie und die
/// Leerraum-Textknoten aus einem `DOMSnapshot` — die Grundlage für
/// [`CdpDocument::rendered`]. Für den accname-Differentiallauf und die
/// geteilten Regeln (`wcag::shared::run_shared_rules`).
pub async fn fetch_dom_document_with_layout(page: &Page, ax_tree: &AXTree) -> Result<CdpDocument> {
    let root = get_document(page).await?;
    let layout = fetch_layout_styles(page, ProbeSelection::NONE).await?;
    build(&root, ax_tree, Some(Arc::new(layout)))
}

/// Der rohe CDP-Dokumentbaum der Seite samt Layout-Stilen, einmal geholt.
///
/// Aus demselben Abruf entstehen das [`CdpDocument`] des Hauptdokuments und
/// je eines für jedes im Prozess der Seite gerenderte iframe: Dessen Inhalt
/// steht als `content_document` am iframe-Element, und der `DOMSnapshot`
/// deckt alle Dokumente ab (über die Backend-ID verschlüsselt).
pub struct DomCapture {
    pub root: CdpNode,
    /// `None`, wenn der `DOMSnapshot` scheiterte -- dann laufen die Regeln
    /// ohne Stile statt gar nicht.
    layout: Option<Arc<LayoutStyles>>,
}

impl DomCapture {
    /// Die Messungen an der laufenden Seite (`probes.rs`); `None`, wenn der
    /// `DOMSnapshot` scheiterte und es deshalb keine Layout-Stile gibt.
    pub fn probes(&self) -> Option<&Probes> {
        self.layout.as_deref().map(|l| &l.probes)
    }

    /// Ein frischer Abzug von DOM und Layout derselben Seite, für ein iframe,
    /// das nach dem ersten Abzug weitergerendert hat (#1180). Es sind nur der
    /// `DOM.getDocument` und der `DOMSnapshot` neu; die Durchgänge und
    /// Messungen an der laufenden Seite (überdeckt, animiert, abgetastete
    /// Hintergründe, `probes`) bleiben die des ersten Abzugs, sie berühren die
    /// Seite oder gelten dem Hauptdokument.
    pub async fn refreshed(&self, page: &Page) -> Result<DomCapture> {
        let root = get_document(page).await?;
        let layout = match fetch_snapshot_styles(page).await {
            Ok(mut fresh) => {
                if let Some(old) = &self.layout {
                    fresh.obscured = old.obscured.clone();
                    fresh.animating = old.animating.clone();
                    fresh.top_hits = old.top_hits.clone();
                    fresh.backdrops = old.backdrops.clone();
                    fresh.probes = old.probes.clone();
                }
                Some(Arc::new(fresh))
            }
            Err(e) => {
                warn!("DOMSnapshot fuer den erneuten Abzug fehlgeschlagen: {e}");
                None
            }
        };
        Ok(DomCapture { root, layout })
    }

    /// Das Hauptdokument, verbunden mit dessen AXTree.
    pub fn document(&self, ax_tree: &AXTree) -> Result<CdpDocument> {
        self.document_at(&self.root, ax_tree)
    }

    /// Das Dokument unter `root` -- etwa der `content_document` eines
    /// iframes --, verbunden mit dem AXTree genau dieses Dokuments.
    pub fn document_at(&self, root: &CdpNode, ax_tree: &AXTree) -> Result<CdpDocument> {
        build(root, ax_tree, self.layout.clone())
    }
}

/// Holt [`DomCapture`] ohne Messungen an der Seite. Scheitert nur der
/// Snapshot, fehlen die Stile.
pub async fn fetch_dom_capture(page: &Page) -> Result<DomCapture> {
    fetch_dom_capture_with_probes(page, ProbeSelection::NONE).await
}

/// Wie [`fetch_dom_capture`], dazu die gewählten Messungen an der laufenden
/// Seite (`ProbeSelection`). Die berührenden Messungen verändern die Seite
/// für einen Moment und stellen sie wieder her.
pub async fn fetch_dom_capture_with_probes(
    page: &Page,
    selection: ProbeSelection,
) -> Result<DomCapture> {
    let root = get_document(page).await?;
    let layout = match fetch_layout_styles(page, selection).await {
        Ok(layout) => Some(Arc::new(layout)),
        Err(e) => {
            warn!("DOMSnapshot fuer die geteilten Regeln fehlgeschlagen: {e}");
            None
        }
    };
    Ok(DomCapture { root, layout })
}

/// Der Text jedes lesbaren Stylesheets der Seite, in Dokumentreihenfolge
/// (`document.styleSheets`). Ein fremdes Sheet ohne lesbare `cssRules` fehlt
/// -- wie in den früheren JavaScript-Regeln, die dieselbe Liste lasen.
const STYLESHEETS_JS: &str = include_str!("js/stylesheets.js");

/// Holt und parst die Stylesheets der Seite für die geteilten Regeln über
/// Stylesheets (`a11y_rules::run_stylesheets`).
pub async fn fetch_stylesheets(page: &Page) -> Result<Vec<stylesheet_parse::Stylesheet>> {
    let texts: Vec<String> = page
        .evaluate(STYLESHEETS_JS)
        .await
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("document.styleSheets nicht lesbar: {e}"),
        })?
        .into_value()
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("document.styleSheets ohne Wert: {e}"),
        })?;
    Ok(texts
        .iter()
        .map(|css| stylesheet_parse::parse_stylesheet(css))
        .collect())
}

async fn get_document(page: &Page) -> Result<CdpNode> {
    let params = GetDocumentParams {
        // -1 = gesamter Teilbaum. Ein flacher Abruf mit Nachladen je Ebene
        // wäre ein CDP-Roundtrip pro Knoten.
        depth: Some(-1),
        // Shadow-Roots mitliefern; ohne das fehlen ganze Komponentenbäume.
        pierce: Some(true),
    };

    let response = page
        .execute(params)
        .await
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("DOM.getDocument fehlgeschlagen: {e}"),
        })?;
    Ok(response.result.root.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use a11y_dom::{elements, NodeKind};

    /// Snapshot: `<div>` (block, gerendert) mit `<span>` ohne Layout-Objekt
    /// über gerendertem Text (`display: contents`), einem Leerraum-Textknoten,
    /// einem `<span>` ohne Gerendertes darunter (`none`) und einem
    /// abschließenden Leerraum-Textknoten.
    #[test]
    fn layout_styles_leiten_contents_none_und_leerraum_ab() {
        let snapshot: CaptureSnapshotReturns = serde_json::from_value(serde_json::json!({
            "strings": ["block", "visible", "hidden", " ", "a"],
            "documents": [{
                "documentURL": 0, "title": 0, "baseURL": 0, "contentLanguage": 0,
                "encodingName": 0, "publicId": 0, "systemId": 0, "frameId": 0,
                "nodes": {
                    "parentIndex": [-1, 0, 1, 2, 1, 1, 5, 1],
                    "nodeType": [9, 1, 1, 3, 3, 1, 3, 3],
                    "nodeValue": [-1, -1, -1, 4, 3, -1, 4, 3],
                    "backendNodeId": [1, 2, 3, 4, 5, 6, 7, 8]
                },
                "layout": {
                    "nodeIndex": [1, 3],
                    "styles": [[0, 2], []],
                    "bounds": [[0, 0, 1, 1], [0, 0, 1, 1]],
                    "text": [-1, -1],
                    "stackingContexts": {"index": []}
                },
                "textBoxes": {"layoutIndex": [], "bounds": [], "start": [], "length": []}
            }]
        }))
        .unwrap();
        let styles = LayoutStyles::from_snapshot(&snapshot);
        let get = |id| styles.by_backend.get(&id).map(|s| s.style.clone());
        let div = get(2).unwrap();
        assert_eq!(div.display.as_deref(), Some("block"));
        assert_eq!(div.visibility.as_deref(), Some("hidden"));
        assert_eq!(get(3).and_then(|s| s.display), Some("contents".into()));
        assert_eq!(get(6).and_then(|s| s.display), Some("none".into()));
        assert_eq!(get(4), None, "Textknoten tragen keinen Stil");
        assert_eq!(styles.whitespace_before, HashSet::from([6]));
        assert_eq!(styles.whitespace_last, HashSet::from([2]));
    }

    /// Ein Snapshot mit den Werten aus [`SNAPSHOT_STYLES`] je Layout-Objekt.
    /// `layout` sind `(Knotenindex, Werte, Rahmen)`; die Werte stehen als
    /// Text und werden zu Indizes in `strings`.
    fn snapshot_mit_stilen(
        parents: &[i64],
        types: &[i64],
        layout: &[(i64, &[&str], [f64; 4])],
    ) -> CaptureSnapshotReturns {
        snapshot_mit_namen(parents, types, &[], layout)
    }

    /// Wie [`snapshot_mit_stilen`], mit Knotennamen (`""` für keinen).
    fn snapshot_mit_namen(
        parents: &[i64],
        types: &[i64],
        names: &[&str],
        layout: &[(i64, &[&str], [f64; 4])],
    ) -> CaptureSnapshotReturns {
        let mut strings: Vec<String> = Vec::new();
        let mut index = |s: &str| -> i64 {
            if let Some(i) = strings.iter().position(|x| x == s) {
                return i as i64;
            }
            strings.push(s.to_string());
            (strings.len() - 1) as i64
        };
        let styles: Vec<Vec<i64>> = layout
            .iter()
            .map(|(_, values, _)| values.iter().map(|v| index(v)).collect())
            .collect();
        let backend: Vec<i64> = (1..=parents.len() as i64).collect();
        let node_names: Vec<i64> = (0..parents.len())
            .map(|i| match names.get(i) {
                Some(n) if !n.is_empty() => index(n),
                _ => -1,
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "strings": strings,
            "documents": [{
                "documentURL": 0, "title": 0, "baseURL": 0, "contentLanguage": 0,
                "encodingName": 0, "publicId": 0, "systemId": 0, "frameId": 0,
                "nodes": {
                    "parentIndex": parents,
                    "nodeType": types,
                    "nodeValue": vec![-1; parents.len()],
                    "nodeName": node_names,
                    "backendNodeId": backend
                },
                "layout": {
                    "nodeIndex": layout.iter().map(|(i, _, _)| *i).collect::<Vec<_>>(),
                    "styles": styles,
                    "bounds": layout.iter().map(|(_, _, b)| b.to_vec()).collect::<Vec<_>>(),
                    "clientRects": layout.iter().map(|(_, _, b)| b.to_vec()).collect::<Vec<_>>(),
                    "text": vec![-1; layout.len()],
                    "stackingContexts": {"index": []}
                },
                "textBoxes": {"layoutIndex": [], "bounds": [], "start": [], "length": []}
            }]
        }))
        .unwrap()
    }

    /// Werte in der Reihenfolge von [`SNAPSHOT_STYLES`].
    fn werte<'a>(
        display: &'a str,
        color: &'a str,
        bg: &'a str,
        bg_image: &'a str,
    ) -> [&'a str; 35] {
        [
            display,
            "visible",
            color,
            color,
            bg,
            bg_image,
            "16px",
            "400",
            "normal",
            "Arial",
            "disc",
            "none",
            "none",
            "none",
            "none",
            "0px",
            "rgb(0, 0, 0)",
            "visible",
            "visible",
            "auto",
            "none",
            "0px",
            "static",
            "1",
            "row",
            "0",
            "auto",
            "auto",
            "none",
            "0s",
            "1",
            "running",
            "auto",
            "auto",
            "auto",
        ]
    }

    /// Setzt einen Wert aus [`SNAPSHOT_STYLES`] beim Namen.
    fn mit<'a>(mut v: [&'a str; 35], property: &str, value: &'a str) -> [&'a str; 35] {
        v[SNAPSHOT_STYLES.iter().position(|p| *p == property).unwrap()] = value;
        v
    }

    /// Die Layout-Angaben für die Heuristiken: `html` > fixierte Kopfleiste,
    /// umgekehrter Flex-Container > Kind mit `order`, Zeiger und
    /// Endlos-Animation, ein Kasten mit `min-width`, eine fixierte
    /// Überlagerung über den ganzen sichtbaren Bereich.
    #[test]
    fn layout_felder_aus_dem_snapshot() {
        let block = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        let html = mit(block, "scroll-padding-top", "40px");
        let leiste = mit(block, "position", "fixed");
        let flex = mit(
            werte("flex", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none"),
            "flex-direction",
            "row-reverse",
        );
        let kind = mit(
            mit(
                mit(
                    mit(mit(block, "order", "2"), "cursor", "pointer"),
                    "animation-name",
                    "spin, fade",
                ),
                "animation-iteration-count",
                "1, infinite",
            ),
            "animation-duration",
            "1s",
        );
        let breit = mit(mit(block, "min-width", "400px"), "pointer-events", "none");
        let snapshot = snapshot_mit_namen(
            &[-1, 0, 1, 1, 3, 1, 1],
            &[9, 1, 1, 1, 1, 1, 1],
            &["", "HTML", "DIV", "DIV", "DIV", "DIV", "DIV"],
            &[
                (1, &html, [0.0, 0.0, 800.0, 600.0]),
                (6, &leiste, [0.0, 0.0, 800.0, 600.0]),
                (2, &leiste, [0.0, 0.0, 800.0, 60.0]),
                (3, &flex, [0.0, 100.0, 800.0, 40.0]),
                (4, &kind, [0.0, 100.0, 100.0, 40.0]),
                (5, &breit, [0.0, 200.0, 400.0, 40.0]),
            ],
        );
        let styles = LayoutStyles::from_snapshot(&snapshot);
        let layout = |id: i64| styles.by_backend[&id].layout.clone().unwrap();

        assert_eq!(
            layout(3).hides_focus,
            Some(true),
            "60 px über 40 px Abstand"
        );
        assert_eq!(layout(2).hides_focus, Some(false));
        assert_eq!(
            layout(7).hides_focus,
            Some(false),
            "eine Überlagerung über den ganzen sichtbaren Bereich ist keine Leiste"
        );
        assert_eq!(layout(4).flex_reversed, Some(true));
        assert_eq!(layout(5).flex_reversed, Some(false));
        let kind = layout(5);
        assert_eq!(kind.order, Some(2));
        assert_eq!(kind.cursor_pointer, Some(true));
        assert_eq!(
            kind.infinite_animation,
            Some(true),
            "zweite Animation endlos"
        );
        assert_eq!(layout(6).min_width_px, Some(400.0));
        assert_eq!(layout(6).pointer_events_none, Some(true));
        assert_eq!(layout(4).pointer_events_none, Some(false));
        assert_eq!(layout(4).min_width_px, Some(0.0), "auto");
        assert_eq!(layout(4).infinite_animation, Some(false));
        assert_eq!(layout(4).focus_visible, None);
    }

    /// `body` > `div` je Muster > `span` mit Text. Gemeldet wird, ob der
    /// `span` als optisch verborgen gilt.
    fn verborgen(div: [&str; 35], div_rect: [f64; 4], span_rect: [f64; 4]) -> Option<bool> {
        let span = werte("inline", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        verborgen_mit(div, div_rect, span, span_rect)
    }

    /// Wie [`verborgen`], der `span` absolut positioniert.
    fn verborgen_absolut(div: [&str; 35], div_rect: [f64; 4], span_rect: [f64; 4]) -> Option<bool> {
        let span = mit(
            werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none"),
            "position",
            "absolute",
        );
        verborgen_mit(div, div_rect, span, span_rect)
    }

    fn verborgen_mit(
        div: [&str; 35],
        div_rect: [f64; 4],
        span: [&str; 35],
        span_rect: [f64; 4],
    ) -> Option<bool> {
        let body = werte("block", "rgb(0, 0, 0)", "rgb(255, 255, 255)", "none");
        let snapshot = snapshot_mit_stilen(
            &[-1, 0, 1, 2, 3],
            &[9, 1, 1, 1, 3],
            &[
                (1, &body, [0.0, 0.0, 800.0, 600.0]),
                (2, &div, div_rect),
                (3, &span, span_rect),
                (4, &span, span_rect),
            ],
        );
        LayoutStyles::from_snapshot(&snapshot).by_backend[&4].visually_hidden
    }

    /// Die `.sr-only`-Muster, Beleg gov.uk `button.gem-c-search__submit`
    /// (`text-indent: -5000px`).
    #[test]
    fn optisch_verborgener_text_wird_erkannt() {
        let block = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        let normal = [8.0, 8.0, 200.0, 20.0];
        assert_eq!(verborgen(block, normal, normal), Some(false));
        assert_eq!(
            verborgen(mit(block, "opacity", "0"), normal, normal),
            Some(true),
            "ausgeblendetes Hover-Menü"
        );
        assert_eq!(
            verborgen(mit(block, "opacity", "0.5"), normal, normal),
            Some(false)
        );
        let indent = mit(block, "text-indent", "-5000px");
        assert_eq!(verborgen(indent, normal, normal), Some(true));
        let clip = mit(
            mit(block, "position", "absolute"),
            "clip",
            "rect(0px, 0px, 0px, 0px)",
        );
        assert_eq!(verborgen(clip, [8.0, 8.0, 1.0, 1.0], normal), Some(true));
        assert_eq!(
            verborgen(
                mit(block, "clip", "rect(0px, 0px, 0px, 0px)"),
                normal,
                normal
            ),
            Some(false),
            "clip wirkt nur an absolut positionierten Kästen"
        );
        assert_eq!(
            verborgen(mit(block, "clip-path", "inset(50%)"), normal, normal),
            Some(true)
        );
        let klein = mit(block, "overflow-x", "hidden");
        assert_eq!(verborgen(klein, [8.0, 8.0, 1.0, 1.0], normal), Some(true));
        assert_eq!(
            verborgen(block, [8.0, 8.0, 200.0, 0.0], normal),
            Some(false),
            "ein 0 px hoher Kasten ohne overflow: hidden zeigt seinen Inhalt (#716)"
        );
        assert_eq!(verborgen(klein, [8.0, 8.0, 0.0, 20.0], normal), Some(true));
        assert_eq!(
            verborgen_absolut(klein, [8.0, 8.0, 0.0, 20.0], normal),
            Some(false),
            "ein statischer Kasten schneidet den absolut positionierten Nachfahren nicht ab"
        );
        assert_eq!(
            verborgen(block, normal, [-10008.0, 8.0, 100.0, 20.0]),
            Some(true),
            "links außerhalb des Dokuments"
        );
    }

    /// `body` > `figure` > (`img`-Wrapper, positioniert, mit Hintergrundbild;
    /// `figcaption` > `p` mit Text). Überschneidet der Wrapper den Text, ist
    /// der Hintergrund nicht bestimmbar (#716 Fall 6, spiegel.de
    /// Bildnachweis).
    fn hintergrund_neben(wrapper: [&str; 35], wrapper_rect: [f64; 4]) -> Option<Color> {
        let figure = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        hintergrund_unter(wrapper, wrapper_rect, figure)
    }

    fn hintergrund_unter(
        wrapper: [&str; 35],
        wrapper_rect: [f64; 4],
        caption: [&str; 35],
    ) -> Option<Color> {
        let body = werte("block", "rgb(0, 0, 0)", "rgb(255, 255, 255)", "none");
        let figure = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        let p = werte("block", "rgb(255, 255, 255)", "rgba(0, 0, 0, 0)", "none");
        let snapshot = snapshot_mit_stilen(
            &[-1, 0, 1, 2, 2, 4, 5],
            &[9, 1, 1, 1, 1, 1, 3],
            &[
                (1, &body, [0.0, 0.0, 800.0, 600.0]),
                (2, &figure, [0.0, 0.0, 400.0, 300.0]),
                (3, &wrapper, wrapper_rect),
                (4, &caption, [0.0, 280.0, 400.0, 20.0]),
                (5, &p, [0.0, 280.0, 400.0, 20.0]),
                (6, &p, [0.0, 280.0, 100.0, 20.0]),
            ],
        );
        LayoutStyles::from_snapshot(&snapshot).by_backend[&6]
            .style
            .background_color
    }

    #[test]
    fn positioniertes_bild_unter_dem_text_macht_den_hintergrund_unbestimmbar() {
        let bild = mit(
            werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "url(a.jpg)"),
            "position",
            "absolute",
        );
        let ganz = [0.0, 0.0, 400.0, 300.0];
        assert_eq!(hintergrund_neben(bild, ganz), None);
        assert!(
            hintergrund_neben(bild, [0.0, 0.0, 400.0, 200.0]).is_some(),
            "ohne Überschneidung gilt der Hintergrund der Vorfahren"
        );
        let im_fluss = mit(bild, "position", "static");
        assert!(
            hintergrund_neben(im_fluss, ganz).is_some(),
            "ein Geschwister im Fluss liegt neben dem Text, nicht darunter"
        );
        let unsichtbar = mit(bild, "visibility", "hidden");
        assert!(hintergrund_neben(unsichtbar, ganz).is_some());
        let durchsichtig = mit(bild, "opacity", "0");
        assert!(
            hintergrund_neben(durchsichtig, ganz).is_some(),
            "ein Geschwister mit opacity: 0 malt nichts"
        );
        // Umgekehrt: der Bildnachweis absolut positioniert über dem Bild im
        // Fluss (spiegel.de `figcaption > p`).
        let caption = mit(
            werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none"),
            "position",
            "absolute",
        );
        assert_eq!(hintergrund_unter(im_fluss, ganz, caption), None);
        let deckend = mit(caption, "background-color", "rgb(0, 0, 0)");
        assert!(
            hintergrund_unter(im_fluss, ganz, deckend).is_some(),
            "eine eigene deckende Fläche bestimmt den Hintergrund"
        );
    }

    /// Abgetastet wird nur Text ohne bestimmbaren Hintergrund, der ganz im
    /// Dokument bis zur Tiefengrenze liegt, weder verborgen noch überdeckt ist
    /// — die größten Kästen zuerst; das Foto umschließt genau sie.
    #[test]
    fn abtastung_nur_fuer_unbestimmten_sichtbaren_text() {
        let style = |bg: Option<Color>| ComputedStyle {
            color: Some(Color {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            }),
            background_color: bg,
            display: Some("block".into()),
            visibility: Some("visible".into()),
            ..ComputedStyle::default()
        };
        let entry = |bg, rect: [f32; 4], hidden| LayoutStyle {
            style: style(bg),
            bounds: Some(Rect {
                x: rect[0],
                y: rect[1],
                width: rect[2],
                height: rect[3],
            }),
            scroll_overflow_px: Some(0.0),
            visually_hidden: Some(hidden),
            own_text: true,
            main_document: true,
            layout: None,
            color_pairs: None,
            fixed_or_sticky: false,
            overflow_clips: false,
        };
        let weiss = Some(Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        });
        let mut styles = LayoutStyles::default();
        styles
            .by_backend
            .insert(1, entry(None, [10.0, 10.0, 100.0, 20.0], false));
        styles
            .by_backend
            .insert(2, entry(None, [10.0, 50.0, 300.0, 20.0], false));
        styles
            .by_backend
            .insert(3, entry(weiss, [10.0, 90.0, 100.0, 20.0], false));
        styles
            .by_backend
            .insert(4, entry(None, [10.0, 130.0, 100.0, 20.0], true));
        styles
            .by_backend
            .insert(5, entry(None, [10.0, 900.0, 100.0, 20.0], false));
        styles
            .by_backend
            .insert(7, entry(None, [10.0, 35000.0, 100.0, 20.0], false));
        styles
            .by_backend
            .insert(6, entry(None, [10.0, 170.0, 100.0, 20.0], false));
        styles.obscured = Some(HashSet::from([6]));
        let kandidaten = sample_candidates(&styles, (800.0, MAX_SAMPLE_DEPTH));
        let ids: Vec<i64> = kandidaten.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            [2, 1, 5],
            "auch unterhalb des sichtbaren Bereichs, bis zur Tiefengrenze"
        );
        assert_eq!(
            clip_around(&kandidaten),
            Rect {
                x: 10.0,
                y: 10.0,
                width: 300.0,
                height: 910.0
            }
        );
    }

    /// Läuft die Abtastung in die Zeitgrenze oder scheitert sie, bekommt
    /// kein Element einen Hintergrund — der Audit läuft weiter.
    #[tokio::test]
    async fn abtastung_ohne_ergebnis_bei_zeitueberschreitung_oder_fehler() {
        let haengt = tokio::time::timeout(
            std::time::Duration::from_millis(1),
            std::future::pending::<Result<HashMap<i64, Vec<f64>>>>(),
        )
        .await;
        assert!(backdrops_or_none(haengt).is_empty());
        let fehler: Result<HashMap<i64, Vec<f64>>> =
            Err(AuditError::AXTreeExtractionFailed { reason: "x".into() });
        assert!(backdrops_or_none(Ok(fehler)).is_empty());
        let gut = HashMap::from([(1, vec![0.5])]);
        assert_eq!(backdrops_or_none(Ok(Ok(gut.clone()))), gut);
    }

    /// Die Abtastung liest das Foto im Ursprung des Zuschnitts: links schwarz,
    /// rechts weiß; ein Kandidat außerhalb des Bilds fehlt im Ergebnis.
    #[test]
    fn abtastung_liest_das_foto_relativ_zum_zuschnitt() {
        let (w, h) = (20u32, 10u32);
        let mut rgba = Vec::new();
        for _ in 0..h {
            for x in 0..w {
                let v = if x < 10 { 0 } else { 255 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let view = pixel_diff::RgbaView::new(w, h, &rgba).expect("view");
        let clip = Rect {
            x: 100.0,
            y: 50.0,
            width: 20.0,
            height: 10.0,
        };
        let rect = |x: f32, y: f32| Rect {
            x,
            y,
            width: 8.0,
            height: 8.0,
        };
        let candidates = [
            (1, rect(101.0, 51.0)),
            (2, rect(111.0, 51.0)),
            (3, rect(500.0, 51.0)),
        ];
        let sampled = sample_from_image(view, &candidates, &clip);
        assert!(sampled[&1].iter().all(|l| *l < 1e-9), "{:?}", sampled[&1]);
        assert!(
            sampled[&2].iter().all(|l| (*l - 1.0).abs() < 1e-9),
            "{:?}",
            sampled[&2]
        );
        assert!(!sampled.contains_key(&3));
    }

    /// `visual_boxes`: Elternkette, Flags und Ausfilterung aus Layout-Stilen.
    /// `<p>` mit eigenem Text enthält einen inline gesetzten Link (im Satz),
    /// danach ein Link allein, ein deaktivierter Button, ein verborgenes
    /// Element, ein fixiertes Banner mit `pointer-events: none` und ein Bild
    /// unterhalb des sichtbaren Bereichs.
    #[test]
    fn visual_boxes_bilden_kaesten_mit_flags_und_filtern() {
        let el = |id: i64, name: &str, attrs: &[&str], children: serde_json::Value| {
            serde_json::json!({
                "nodeId": id, "backendNodeId": id, "nodeType": 1,
                "nodeName": name.to_uppercase(), "localName": name, "nodeValue": "",
                "attributes": attrs, "children": children
            })
        };
        let root: CdpNode = serde_json::from_value(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": [el(2, "html", &[], serde_json::json!([
                el(3, "body", &[], serde_json::json!([
                    el(4, "p", &[], serde_json::json!([
                        el(5, "a", &["href", "/ziel#teil"], serde_json::json!([]))
                    ])),
                    el(6, "a", &["href", "#oben"], serde_json::json!([])),
                    el(7, "button", &["disabled", ""], serde_json::json!([])),
                    el(8, "div", &[], serde_json::json!([])),
                    el(9, "div", &["class", "banner"], serde_json::json!([])),
                    el(10, "img", &[], serde_json::json!([]))
                ]))
            ]))]
        }))
        .unwrap();
        let rect = |x: f32, y: f32, w: f32, h: f32| Rect {
            x,
            y,
            width: w,
            height: h,
        };
        let entry = |bounds: Rect, display: &str, own_text: bool| LayoutStyle {
            style: ComputedStyle {
                display: Some(display.into()),
                visibility: Some("visible".into()),
                ..ComputedStyle::default()
            },
            bounds: Some(bounds),
            scroll_overflow_px: Some(0.0),
            visually_hidden: Some(false),
            own_text,
            main_document: true,
            layout: None,
            color_pairs: None,
            fixed_or_sticky: false,
            overflow_clips: false,
        };
        let mut styles = LayoutStyles::default();
        styles
            .by_backend
            .insert(3, entry(rect(0.0, 0.0, 400.0, 3000.0), "block", false));
        styles
            .by_backend
            .insert(4, entry(rect(0.0, 0.0, 400.0, 40.0), "block", true));
        styles
            .by_backend
            .insert(5, entry(rect(10.0, 5.0, 60.0, 16.0), "inline", true));
        styles
            .by_backend
            .insert(6, entry(rect(0.0, 50.0, 80.0, 20.0), "inline", true));
        styles
            .by_backend
            .insert(7, entry(rect(0.0, 80.0, 80.0, 20.0), "block", true));
        let mut hidden = entry(rect(0.0, 100.0, 50.0, 20.0), "block", true);
        hidden.visually_hidden = Some(true);
        styles.by_backend.insert(8, hidden);
        let mut banner = entry(rect(0.0, 700.0, 400.0, 100.0), "block", true);
        banner.fixed_or_sticky = true;
        banner.layout = Some(Layout {
            pointer_events_none: Some(true),
            ..Layout::default()
        });
        styles.by_backend.insert(9, banner);
        styles
            .by_backend
            .insert(10, entry(rect(0.0, 1500.0, 100.0, 100.0), "inline", false));
        // Paint order: hits map to their boxes; an unmeasured box stays `None`.
        styles.top_hits = Some(HashMap::from([(4, vec![4, 5]), (5, vec![5]), (6, vec![])]));
        let doc = build(&root, &AXTree::new(), Some(Arc::new(styles))).unwrap();
        let rendered = doc.rendered().unwrap();
        let base = url::Url::parse("https://example.com/seite/").unwrap();
        let boxes = rendered.visual_boxes(rect(0.0, 0.0, 400.0, 800.0), Some(&base));
        assert_eq!(
            boxes[0].top_nodes.as_deref(),
            Some(&["a (node 5)".to_string(), "p".to_string()][..])
        );
        assert_eq!(
            boxes[1].top_nodes.as_deref(),
            Some(&["a (node 5)".to_string()][..])
        );
        assert_eq!(boxes[2].top_nodes.as_deref(), Some(&[][..]));
        assert_eq!(boxes[3].top_nodes, None, "not measured");
        assert!(boxes.iter().all(|b| !b.two_dimensional));
        let ids: Vec<&str> = boxes.iter().map(|b| b.node_id.as_str()).collect();
        assert_eq!(
            ids,
            ["p", "a (node 5)", "a (node 6)", "button"],
            "verborgenes, durchlässiges fixiertes und unterhalb liegendes fehlen"
        );
        assert!(
            !boxes[3].is_interactive,
            "ein deaktivierter Button ist kein Ziel"
        );
        let by = |needle: &str| boxes.iter().find(|b| b.node_id.contains(needle)).unwrap();
        let p = by("p");
        assert!(p.is_text && !p.is_interactive && p.parent_id.is_none());
        let sentence = by("node 5");
        assert!(sentence.is_interactive && sentence.in_running_text && !sentence.inline_level);
        assert_eq!(sentence.parent_id.as_deref(), Some("p"));
        assert_eq!(
            sentence.destination.as_deref(),
            Some("https://example.com/ziel#teil")
        );
        let alone = by("node 6");
        assert!(alone.inline_level && !alone.in_running_text);
        assert_eq!(alone.destination, None, "nur Fragment");
    }

    #[test]
    fn clip_und_clip_path_werden_gelesen() {
        assert!(clip_rect_is_empty("rect(1px, 1px, 1px, 1px)"));
        assert!(clip_rect_is_empty("rect(0px 0px 0px 0px)"));
        assert!(!clip_rect_is_empty("rect(0px, 100px, 20px, 0px)"));
        assert!(!clip_rect_is_empty("auto"));
        assert!(clip_path_hides("inset(50%)"));
        assert!(clip_path_hides("inset(100% 0px 0px)"));
        assert!(!clip_path_hides("inset(10px)"));
        assert!(!clip_path_hides("none"));
    }

    /// `html` > `body` (#eeeeee) > `p` (halbdurchsichtiges Blau) > Text;
    /// `body` > `div` mit Verlauf > `span` > Text; `body` > `slot`
    /// (`display: contents`) > Text in Rot.
    #[test]
    fn stile_farben_und_rahmen_kommen_aus_dem_snapshot() {
        let parents = [-1, 0, 1, 2, 3, 2, 5, 6, 2, 8];
        let types = [9, 1, 1, 1, 3, 1, 1, 3, 1, 3];
        let html = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        let body = werte("block", "rgb(0, 0, 0)", "rgb(238, 238, 238)", "none");
        let p = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 255, 0.5)", "none");
        let p_text = p;
        let div = werte(
            "block",
            "rgb(0, 0, 0)",
            "rgba(0, 0, 0, 0)",
            "linear-gradient(red, blue)",
        );
        let span = werte("inline", "rgb(1, 2, 3)", "rgba(0, 0, 0, 0)", "none");
        let span_text = span;
        let slot_text = werte("inline", "rgb(255, 0, 0)", "rgba(0, 0, 0, 0)", "none");
        let snapshot = snapshot_mit_stilen(
            &parents,
            &types,
            &[
                (1, &html, [0.0, 0.0, 800.0, 600.0]),
                (2, &body, [8.0, 8.0, 784.0, 584.0]),
                (3, &p, [8.0, 8.0, 784.0, 18.0]),
                (4, &p_text, [8.0, 8.0, 30.0, 18.0]),
                (5, &div, [8.0, 30.0, 784.0, 18.0]),
                (6, &span, [8.0, 30.0, 40.0, 18.0]),
                (7, &span_text, [8.0, 30.0, 40.0, 18.0]),
                (9, &slot_text, [8.0, 50.0, 40.0, 18.0]),
            ],
        );
        let styles = LayoutStyles::from_snapshot(&snapshot);
        let get = |backend: i64| styles.by_backend.get(&backend).cloned().unwrap();

        let p = get(4);
        assert_eq!(
            p.style.background_color,
            Some(Color {
                r: 119,
                g: 119,
                b: 247,
                a: 255
            }),
            "halbdurchsichtig über #eeeeee"
        );
        assert_eq!(
            p.style.color,
            Some(Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            })
        );
        assert_eq!(p.style.font_size_px, Some(16.0));
        assert_eq!(p.style.font_weight, Some(400));
        assert_eq!(p.style.list_style_type.as_deref(), Some("disc"));
        assert_eq!(p.style.font_family.as_deref(), Some("Arial"));
        assert_eq!(
            p.bounds,
            Some(Rect {
                x: 8.0,
                y: 8.0,
                width: 784.0,
                height: 18.0
            })
        );

        let span = get(7);
        assert_eq!(
            span.style.color,
            Some(Color {
                r: 1,
                g: 2,
                b: 3,
                a: 255
            })
        );
        assert_eq!(
            span.style.background_color, None,
            "über einem Verlauf ist der Hintergrund nicht bestimmbar"
        );

        let slot = get(9);
        assert_eq!(slot.style.display.as_deref(), Some("contents"));
        assert_eq!(
            slot.style.color,
            Some(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255
            }),
            "Farbe aus dem gerenderten Text"
        );
        assert_eq!(slot.bounds, None);
        assert_eq!(
            slot.style.background_color,
            Some(Color {
                r: 238,
                g: 238,
                b: 238,
                a: 255
            })
        );
    }

    /// Werte für [`color_pairs`]: nur die gesetzten Eigenschaften.
    fn farbwerte(props: &[(&str, &str)]) -> Option<SnapshotValues> {
        let mut v: Vec<Option<String>> = vec![None; SNAPSHOT_STYLES.len()];
        for (p, wert) in props {
            v[SNAPSHOT_STYLES.iter().position(|q| q == p).unwrap()] = Some(wert.to_string());
        }
        Some(SnapshotValues(v))
    }

    /// ACT afw4f7 / 09o5cg in Chromes berechneter Schreibweise: `opacity`
    /// mischt Text und Hintergrund, ein Verlauf ergibt Paare je Stufe, ein
    /// Schatten kommt als Halo mit; ohne all das gelten die einfachen Farben.
    #[test]
    fn farbpaare_aus_verlauf_deckkraft_und_schatten() {
        let weiss = Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        };
        // <div style="background:#FFF"><p style="color:#000; opacity:.3">
        let werte = [
            farbwerte(&[("color", "rgb(0, 0, 0)"), ("opacity", "0.3")]),
            farbwerte(&[("background-color", "rgb(255, 255, 255)")]),
        ];
        let p = color_pairs(0, &werte, werte[0].as_ref(), &[1, -1]).unwrap();
        assert_eq!(
            p.pairs,
            vec![(
                Color {
                    r: 179,
                    g: 179,
                    b: 179,
                    a: 255
                },
                weiss
            )]
        );

        let werte = [farbwerte(&[
            ("color", "rgb(51, 51, 51)"),
            (
                "background-image",
                "linear-gradient(to right, rgb(255, 255, 255), rgb(0, 0, 255))",
            ),
        ])];
        let p = color_pairs(0, &werte, werte[0].as_ref(), &[-1]).unwrap();
        assert_eq!(p.pairs.len(), 3);

        let werte = [farbwerte(&[
            ("color", "rgb(0, 0, 0)"),
            ("background-color", "rgb(115, 115, 115)"),
            ("text-shadow", "rgb(255, 255, 255) 0px 0px 3px"),
        ])];
        let p = color_pairs(0, &werte, werte[0].as_ref(), &[-1]).unwrap();
        assert_eq!(p.halo, vec![weiss]);

        let werte = [farbwerte(&[
            ("color", "rgb(0, 0, 0)"),
            ("background-color", "rgb(255, 255, 255)"),
            ("text-shadow", "none"),
        ])];
        assert_eq!(color_pairs(0, &werte, werte[0].as_ref(), &[-1]), None);

        // Ein Bild ist kein Verlauf: Abtastung statt Paaren.
        let werte = [farbwerte(&[
            ("color", "rgb(0, 0, 0)"),
            ("background-image", "url(\"a.png\")"),
        ])];
        assert_eq!(color_pairs(0, &werte, werte[0].as_ref(), &[-1]), None);
    }

    /// Ein Kasten von 30px Höhe mit 152px Inhalt: Überhang 122px bei
    /// `overflow-y: auto`, keiner bei `hidden`.
    #[test]
    fn scroll_ueberhang_nur_auf_scrollbaren_achsen() {
        let values = |y: &str| {
            let mut v: Vec<Option<String>> =
                werte("block", "rgb(0, 0, 0)", "rgb(255, 255, 255)", "none")
                    .iter()
                    .map(|s| Some(s.to_string()))
                    .collect();
            v[SNAPSHOT_STYLES
                .iter()
                .position(|p| *p == "overflow-y")
                .unwrap()] = Some(y.to_string());
            SnapshotValues(v)
        };
        let scroll = Some(Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 152.0,
        });
        let client = Some(Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 30.0,
        });
        assert_eq!(scroll_overflow(&values("auto"), scroll, client), 122.0);
        assert_eq!(scroll_overflow(&values("scroll"), scroll, client), 122.0);
        assert_eq!(scroll_overflow(&values("hidden"), scroll, client), 0.0);
        assert_eq!(scroll_overflow(&values("auto"), None, client), 0.0);
    }

    #[test]
    fn durchsichtige_textfuellung_ist_keine_bestimmbare_farbe() {
        let mut v = werte("block", "rgb(0, 0, 0)", "rgb(255, 255, 255)", "none");
        v[3] = "rgba(0, 0, 0, 0)";
        let snapshot = snapshot_mit_stilen(&[-1, 0], &[9, 1], &[(1, &v, [0.0, 0.0, 10.0, 10.0])]);
        let styles = LayoutStyles::from_snapshot(&snapshot);
        assert_eq!(styles.by_backend[&2].style.color, None);
    }

    #[test]
    fn farben_werden_aus_chromes_schreibweise_gelesen() {
        assert_eq!(
            parse_color("rgb(10, 20, 30)"),
            Some(Color {
                r: 10,
                g: 20,
                b: 30,
                a: 255
            })
        );
        assert_eq!(
            parse_color("rgba(10, 20, 30, 0.5)"),
            Some(Color {
                r: 10,
                g: 20,
                b: 30,
                a: 128
            })
        );
        assert_eq!(parse_color("oklch(0.5 0.1 200)"), None);
        assert_eq!(parse_color("color(srgb 1 0 0)"), None);
    }

    /// Baut einen CDP-Knotenbaum aus JSON. `Node` ist `Deserialize`, damit
    /// laesst sich der Umbau ohne laufenden Chrome pruefen.
    fn cdp(json: serde_json::Value) -> CdpNode {
        serde_json::from_value(json).expect("CDP-Knoten")
    }

    fn element(
        backend: i64,
        name: &str,
        attrs: &[&str],
        children: serde_json::Value,
    ) -> serde_json::Value {
        serde_json::json!({
            "nodeId": backend,
            "backendNodeId": backend,
            "nodeType": 1,
            "nodeName": name.to_uppercase(),
            "localName": name,
            "nodeValue": "",
            "attributes": attrs,
            "children": children,
        })
    }

    fn text(backend: i64, value: &str) -> serde_json::Value {
        serde_json::json!({
            "nodeId": backend,
            "backendNodeId": backend,
            "nodeType": 3,
            "nodeName": "#text",
            "localName": "",
            "nodeValue": value,
        })
    }

    /// `#document` -> `<html lang="de">` mit `<head><title>` und `<body>`.
    fn beispielseite() -> CdpNode {
        cdp(serde_json::json!({
            "nodeId": 1,
            "backendNodeId": 1,
            "nodeType": 9,
            "nodeName": "#document",
            "localName": "",
            "nodeValue": "",
            "children": [
                element(2, "html", &["lang", "de"], serde_json::json!([
                    element(3, "head", &[], serde_json::json!([
                        element(4, "title", &[], serde_json::json!([text(5, "Beispiel")])),
                    ])),
                    element(6, "body", &[], serde_json::json!([
                        element(7, "img", &["src", "logo.png"], serde_json::json!([])),
                        element(8, "a", &["href", "/x"], serde_json::json!([text(9, "Mehr")])),
                    ])),
                ]))
            ]
        }))
    }

    fn leerer_ax() -> AXTree {
        AXTree::new()
    }

    #[test]
    fn wurzel_ist_das_html_element_nicht_der_dokumentknoten() {
        let doc = build_document(&beispielseite(), &leerer_ax()).unwrap();
        assert_eq!(doc.root().local_name(), "html");
        assert_eq!(doc.root().attr("lang"), Some("de"));
    }

    #[test]
    fn fehlendes_html_element_ist_ein_fehler() {
        let ohne_html = cdp(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": []
        }));
        assert!(build_document(&ohne_html, &leerer_ax()).is_err());
    }

    #[test]
    fn attribute_und_text_kommen_mit() {
        let doc = build_document(&beispielseite(), &leerer_ax()).unwrap();

        let img = elements(&doc).find(|n| n.is_element("img")).unwrap();
        assert_eq!(img.attr("src"), Some("logo.png"));
        assert!(img.attr("alt").is_none());

        let titel = elements(&doc).find(|n| n.is_element("title")).unwrap();
        assert_eq!(a11y_dom::subtree_text(titel).trim(), "Beispiel");
    }

    /// Der Rueckweg in die bestehende Anreicherung: Arena-Index -> Backend-ID.
    /// Laeuft das auseinander, zeigen alle Befunde auf falsche Elemente.
    #[test]
    fn backend_ids_bleiben_mit_den_arena_indizes_im_gleichschritt() {
        let doc = build_document(&beispielseite(), &leerer_ax()).unwrap();

        for (erwartet, name) in [(2, "html"), (3, "head"), (4, "title"), (7, "img"), (8, "a")] {
            let n = elements(&doc).find(|n| n.is_element(name)).unwrap();
            assert_eq!(
                doc.backend_node_id(n),
                Some(erwartet),
                "Backend-ID von <{name}>"
            );
        }

        // Auch Textknoten werden mitgezaehlt -- wuerden sie uebersprungen,
        // verschoeben sich alle spaeteren Indizes um eins.
        let text_knoten: Vec<_> = a11y_dom::self_and_descendants(doc.root())
            .filter(|n| n.kind() == NodeKind::Text)
            .collect();
        assert_eq!(text_knoten.len(), 2);
        assert_eq!(doc.backend_node_id(text_knoten[0]), Some(5));
        assert_eq!(doc.backend_node_id(text_knoten[1]), Some(9));
    }

    #[test]
    fn shadow_root_kinder_haengen_unter_dem_host() {
        let mit_shadow = cdp(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": [
                element(2, "html", &[], serde_json::json!([
                    element(3, "body", &[], serde_json::json!([
                        {
                            "nodeId": 4, "backendNodeId": 4, "nodeType": 1,
                            "nodeName": "MY-CARD", "localName": "my-card",
                            "nodeValue": "", "children": [],
                            "shadowRoots": [{
                                "nodeId": 5, "backendNodeId": 5, "nodeType": 11,
                                "nodeName": "#document-fragment", "localName": "",
                                "nodeValue": "",
                                "children": [element(6, "button", &[], serde_json::json!([]))]
                            }]
                        }
                    ]))
                ]))
            ]
        }));

        let doc = build_document(&mit_shadow, &leerer_ax()).unwrap();
        let button = elements(&doc).find(|n| n.is_element("button")).unwrap();
        assert_eq!(doc.backend_node_id(button), Some(6));
        assert_eq!(button.parent().unwrap().local_name(), "my-card");
    }

    /// Der User-Agent-Shadow-Root eines `<input type=date>` traegt die
    /// Datumsfelder als `role="spinbutton"`. Die gehoeren dem Browser; im
    /// Dokument erscheinen sie nicht, ein offener Shadow-Root daneben schon.
    #[test]
    fn user_agent_shadow_root_bleibt_aussen_vor() {
        let host = |id: i64, tag: &str, typ: &str, kind: serde_json::Value| {
            serde_json::json!({
                "nodeId": id, "backendNodeId": id, "nodeType": 1,
                "nodeName": tag.to_uppercase(), "localName": tag,
                "nodeValue": "", "children": [],
                "shadowRoots": [{
                    "nodeId": id + 1, "backendNodeId": id + 1, "nodeType": 11,
                    "nodeName": "#document-fragment", "localName": "",
                    "nodeValue": "", "shadowRootType": typ,
                    "children": [kind]
                }]
            })
        };
        let doc = build_document(
            &cdp(serde_json::json!({
                "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
                "nodeName": "#document", "localName": "", "nodeValue": "",
                "children": [
                    element(2, "html", &[], serde_json::json!([
                        element(3, "body", &[], serde_json::json!([
                            host(4, "input", "user-agent",
                                element(6, "span", &["role", "spinbutton"], serde_json::json!([]))),
                            host(7, "my-card", "open",
                                element(9, "button", &[], serde_json::json!([])))
                        ]))
                    ]))
                ]
            })),
            &leerer_ax(),
        )
        .unwrap();

        assert!(elements(&doc).all(|n| !n.is_element("span")));
        assert!(elements(&doc).any(|n| n.is_element("button")));
    }

    /// IDs gelten je Baumbereich (#700, casoon/barrierlab#23): zwei
    /// Instanzen derselben Komponente mit `id="hilfe"` sind kein Duplikat,
    /// ein Verweis aus dem Light DOM in eine Shadow Root trifft nichts, und
    /// per Slot eingesetzter Inhalt gehört zum äußeren Bereich.
    #[test]
    fn ids_gelten_je_baumbereich() {
        let komponente = |host: i64| {
            serde_json::json!({
                "nodeId": host, "backendNodeId": host, "nodeType": 1,
                "nodeName": "X-FELD", "localName": "x-feld", "nodeValue": "",
                "children": [],
                "shadowRoots": [{
                    "nodeId": host + 1, "backendNodeId": host + 1, "nodeType": 11,
                    "nodeName": "#document-fragment", "localName": "", "nodeValue": "",
                    "shadowRootType": "closed",
                    "children": [
                        element(host + 2, "input",
                            &["aria-describedby", "hilfe", "aria-label", "Name"],
                            serde_json::json!([])),
                        element(host + 3, "p", &["id", "hilfe"], serde_json::json!([]))
                    ]
                }]
            })
        };
        let slot = serde_json::json!({
            "nodeId": 32, "backendNodeId": 32, "nodeType": 1,
            "nodeName": "SLOT", "localName": "slot", "nodeValue": "", "children": [],
            "distributedNodes": [{"nodeType": 1, "nodeName": "INPUT", "backendNodeId": 33}]
        });
        let rahmen = serde_json::json!({
            "nodeId": 30, "backendNodeId": 30, "nodeType": 1,
            "nodeName": "X-RAHMEN", "localName": "x-rahmen", "nodeValue": "",
            "children": [element(33, "input",
                &["aria-label", "Ort", "aria-describedby", "aussen"],
                serde_json::json!([]))],
            "shadowRoots": [{
                "nodeId": 31, "backendNodeId": 31, "nodeType": 11,
                "nodeName": "#document-fragment", "localName": "", "nodeValue": "",
                "shadowRootType": "open",
                "children": [slot, element(34, "span", &["id", "innen"], serde_json::json!([]))]
            }]
        });
        let body = element(
            3,
            "body",
            &[],
            serde_json::json!([
                element(4, "p", &["id", "aussen"], serde_json::json!([])),
                element(
                    5,
                    "button",
                    &["aria-labelledby", "innen"],
                    serde_json::json!([])
                ),
                komponente(10),
                komponente(20),
                rahmen
            ]),
        );
        let doc = build_document(
            &cdp(serde_json::json!({
                "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
                "nodeName": "#document", "localName": "", "nodeValue": "",
                "children": [element(2, "html", &["lang", "de"], serde_json::json!([body]))]
            })),
            &leerer_ax(),
        )
        .unwrap();

        let report = a11y_rules::run(&doc);
        let verweise: Vec<_> = report
            .findings
            .iter()
            .filter(|f| f.rule_id == "aria/reference-missing")
            .map(|f| f.location.node.clone())
            .collect();
        let knopf = elements(&doc).find(|n| n.is_element("button")).unwrap();
        assert_eq!(verweise, [Some(knopf.id().to_string())]);
        assert!(report.findings.iter().all(|f| f.rule_id != "ids/duplicate"));

        let ort = elements(&doc)
            .find(|n| n.attr("aria-label") == Some("Ort"))
            .unwrap();
        assert_eq!(ort.tree_scope(), a11y_dom::TreeScope(0));
        assert_ne!(
            elements(&doc)
                .find(|n| n.is_element("slot"))
                .unwrap()
                .tree_scope(),
            a11y_dom::TreeScope(0)
        );
    }

    /// Muster einer realen Behördenseite: Die Liste liegt im Shadow-Root, die
    /// Eintraege kommen per Slot aus dem Light-DOM des Hosts. Im flachen Baum
    /// haengen sie unter dem `<slot>` in der `<ul>`; ein nicht zugewiesenes
    /// Light-Kind erscheint gar nicht.
    #[test]
    fn slot_nimmt_die_zugewiesenen_light_kinder_auf() {
        let slot = serde_json::json!({
            "nodeId": 7, "backendNodeId": 7, "nodeType": 1,
            "nodeName": "SLOT", "localName": "slot", "nodeValue": "", "children": [],
            "distributedNodes": [
                {"nodeType": 1, "nodeName": "MUSE-LINK", "backendNodeId": 10},
                {"nodeType": 1, "nodeName": "MUSE-LINK", "backendNodeId": 11}
            ]
        });
        let shadow = serde_json::json!({
            "nodeId": 5, "backendNodeId": 5, "nodeType": 11,
            "nodeName": "#document-fragment", "localName": "", "nodeValue": "",
            "children": [element(6, "ul", &[], serde_json::json!([slot]))]
        });
        let light = serde_json::json!([
            element(
                10,
                "muse-link",
                &["role", "listitem"],
                serde_json::json!([])
            ),
            element(
                11,
                "muse-link",
                &["role", "listitem"],
                serde_json::json!([])
            ),
            element(12, "span", &["slot", "unbenutzt"], serde_json::json!([]))
        ]);
        let list = serde_json::json!({
            "nodeId": 4, "backendNodeId": 4, "nodeType": 1,
            "nodeName": "MUSE-LINK-LIST", "localName": "muse-link-list", "nodeValue": "",
            "children": light, "shadowRoots": [shadow]
        });
        let body = element(3, "body", &[], serde_json::json!([list]));
        let host = cdp(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": [element(2, "html", &[], serde_json::json!([body]))]
        }));

        let doc = build_document(&host, &leerer_ax()).unwrap();
        let items: Vec<_> = elements(&doc)
            .filter(|n| n.is_element("muse-link"))
            .collect();
        assert_eq!(items.len(), 2);
        for item in items {
            assert_eq!(item.parent().unwrap().local_name(), "slot");
            assert_eq!(item.parent().unwrap().parent().unwrap().local_name(), "ul");
        }
        assert!(!elements(&doc).any(|n| n.is_element("span")));
    }

    /// Ein Slot ohne Zuweisung zeigt seinen Ersatzinhalt.
    #[test]
    fn slot_ohne_zuweisung_zeigt_ersatzinhalt() {
        let host = cdp(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": [
                element(2, "html", &[], serde_json::json!([
                    element(3, "body", &[], serde_json::json!([
                        {
                            "nodeId": 4, "backendNodeId": 4, "nodeType": 1,
                            "nodeName": "MY-CARD", "localName": "my-card",
                            "nodeValue": "", "children": [],
                            "shadowRoots": [{
                                "nodeId": 5, "backendNodeId": 5, "nodeType": 11,
                                "nodeName": "#document-fragment", "localName": "",
                                "nodeValue": "",
                                "children": [element(6, "slot", &[], serde_json::json!([
                                    element(8, "button", &[], serde_json::json!([]))
                                ]))]
                            }]
                        }
                    ]))
                ]))
            ]
        }));

        let doc = build_document(&host, &leerer_ax()).unwrap();
        let button = elements(&doc).find(|n| n.is_element("button")).unwrap();
        assert_eq!(button.parent().unwrap().local_name(), "slot");
    }

    fn ax_knoten(
        backend: i64,
        role: &str,
        name: Option<&str>,
        ignored: bool,
    ) -> super::super::AXNode {
        super::super::AXNode {
            node_id: format!("ax-{backend}"),
            ignored,
            ignored_reasons: Vec::new(),
            role: Some(role.to_string()),
            name: name.map(str::to_string),
            name_source: None,
            description: None,
            value: None,
            properties: Vec::new(),
            child_ids: Vec::new(),
            parent_id: None,
            backend_dom_node_id: Some(backend),
        }
    }

    /// Rolle und Name kommen aus dem nativen Baum, nicht aus einer
    /// Nachrechnung -- das ist der Grund, warum `accname` hier nicht gebraucht
    /// wird.
    #[test]
    fn semantics_liest_die_nativen_ax_werte() {
        let ax = AXTree::from_nodes(vec![
            ax_knoten(7, "image", Some("Firmenlogo"), false),
            ax_knoten(8, "link", None, false),
        ]);
        let doc = build_document(&beispielseite(), &ax).unwrap();

        let img = elements(&doc).find(|n| n.is_element("img")).unwrap();
        assert_eq!(doc.role(img).as_deref(), Some("img"));
        assert_eq!(doc.chrome_role(img), Some("image"));
        assert_eq!(doc.accessible_name(img).as_deref(), Some("Firmenlogo"));

        let link = elements(&doc).find(|n| n.is_element("a")).unwrap();
        assert_eq!(doc.role(link).as_deref(), Some("link"));
        assert!(doc.accessible_name(link).is_none());

        // Ein Knoten ohne AX-Eintrag behauptet nichts.
        let head = elements(&doc).find(|n| n.is_element("head")).unwrap();
        assert!(doc.role(head).is_none());
    }

    /// Chromes eigene Rollennamen erreichen die geteilten Regeln nicht:
    /// `LayoutTable*` und die übrigen groß geschriebenen haben keine
    /// ARIA-Rolle, `image` ist `img` (B1, auditmysite#691).
    #[test]
    fn chromes_eigene_rollen_werden_uebersetzt() {
        assert_eq!(aria_role("image"), Some("img"));
        assert_eq!(aria_role("tablist"), Some("tablist"));
        assert_eq!(aria_role("generic"), Some("generic"));
        for intern in [
            "LayoutTable",
            "LayoutTableRow",
            "LayoutTableCell",
            "DescriptionList",
            "Figcaption",
            "LabelText",
            "StaticText",
        ] {
            assert_eq!(aria_role(intern), None, "{intern}");
        }
    }

    #[test]
    fn ignorierte_knoten_werden_als_solche_gemeldet() {
        let ax = AXTree::from_nodes(vec![ax_knoten(8, "link", None, true)]);
        let doc = build_document(&beispielseite(), &ax).unwrap();
        let link = elements(&doc).find(|n| n.is_element("a")).unwrap();
        assert!(doc.is_ignored(link));
    }

    /// Ohne Gegenstueck im AX-Baum hat Chrome das Element nicht exponiert
    /// (geographia.eu: Links in einem geschlossenen `<details>`). Mit leerem
    /// AX-Baum bleibt dagegen alles sichtbar -- ein gescheiterter Abgleich
    /// darf nicht jeden Befund verschlucken.
    #[test]
    fn element_ohne_ax_gegenstueck_gilt_als_ignoriert() {
        let ax = AXTree::from_nodes(vec![ax_knoten(7, "image", Some("Firmenlogo"), false)]);
        let doc = build_document(&beispielseite(), &ax).unwrap();
        let link = elements(&doc).find(|n| n.is_element("a")).unwrap();
        assert!(doc.is_ignored(link));

        let ohne_ax = build_document(&beispielseite(), &leerer_ax()).unwrap();
        let link = elements(&ohne_ax).find(|n| n.is_element("a")).unwrap();
        assert!(!ohne_ax.is_ignored(link));
    }

    /// Der eigentliche Zweck des Umbaus: Die geteilten Regeln laufen
    /// unveraendert gegen eine per Chrome gerenderte Seite und vergeben
    /// dieselben Kennungen wie auf den anderen beiden Oberflaechen.
    #[test]
    fn geteilte_regeln_laufen_und_vergeben_die_geteilten_kennungen() {
        let ax = AXTree::from_nodes(vec![
            ax_knoten(7, "image", Some("Firmenlogo"), false),
            // Link ohne zugaenglichen Namen -> Tier-2-Befund.
            ax_knoten(8, "link", None, false),
        ]);
        let doc = build_document(&beispielseite(), &ax).unwrap();

        let report = a11y_rules::run_with_semantics(&doc);
        let ids: Vec<&str> = report.findings.iter().map(|f| f.rule_id.as_str()).collect();

        // Tier 1, allein aus dem DOM: <img> ohne alt.
        assert!(ids.contains(&"images/alt-missing"), "gefunden: {ids:?}");
        // Tier 2, nur mit nativem Accessible Name entscheidbar.
        assert!(ids.contains(&"links/name-missing"), "gefunden: {ids:?}");
        // `lang` und `<title>` sind gesetzt -- kein Befund dazu.
        assert!(!ids.iter().any(|id| id.starts_with("document/")), "{ids:?}");

        // Mit Semantics faellt keine Regel mehr mangels Namensberechnung aus.
        // Was uebrig bleibt, ist Tier 3: Ohne gerenderte Stile koennen
        // Kontrast- und Layoutregeln nichts sagen -- und sagen genau das,
        // statt zu schweigen. Die Liste kommt aus dem Crate selbst, damit eine
        // neue Tier-3-Regel diesen Test nicht bricht, eine fehlende Tier-1/2-
        // Regel aber schon.
        let mut nicht_gelaufen: Vec<&str> = report
            .rule_runs
            .iter()
            .filter(|r| r.not_run.is_some())
            .map(|r| r.rule_id.as_str())
            .collect();
        nicht_gelaufen.sort_unstable();
        // Seit a11y-rules 0.19 dazu die Stylesheet-Regeln: Ohne Sheets
        // (`run_stylesheets`) sind sie `CapabilityMissing`.
        let mut tier3: Vec<&str> = a11y_rules::rendering_metas()
            .iter()
            .chain(a11y_rules::stylesheet_metas())
            .flat_map(|m| m.ids.iter().copied())
            .collect();
        tier3.sort_unstable();
        assert_eq!(
            nicht_gelaufen, tier3,
            "unerwartet nicht gelaufen: {nicht_gelaufen:?}"
        );

        // `rule_runs` und `findings` teilen sich eine Namensmenge -- ein Join
        // ueber `rule_id` muss aufgehen.
        for f in &report.findings {
            assert!(
                report.rule_runs.iter().any(|r| r.rule_id == f.rule_id),
                "kein RuleRun zu {}",
                f.rule_id
            );
        }
    }

    /// Ein Befund zeigt ueber `location.node` auf den Arena-Index; der muss
    /// sich zurueck in eine Backend-Node-ID uebersetzen lassen, sonst laesst
    /// sich der Befund nicht anreichern.
    #[test]
    fn befund_laesst_sich_auf_eine_backend_id_zurueckfuehren() {
        let ax = AXTree::from_nodes(vec![ax_knoten(8, "link", None, false)]);
        let doc = build_document(&beispielseite(), &ax).unwrap();
        let report = a11y_rules::run_with_semantics(&doc);

        let befund = report
            .findings
            .iter()
            .find(|f| f.rule_id == "links/name-missing")
            .expect("Linkbefund");

        let idx: u32 = befund.location.node.as_deref().unwrap().parse().unwrap();
        let knoten = doc.arena.get(a11y_dom::NodeId(idx)).unwrap();
        assert_eq!(doc.backend_node_id(knoten), Some(8));
    }

    fn ax_mit_quelle(backend: i64, source: NameSource) -> AXTree {
        AXTree::from_nodes(vec![a11y_perception::AXNode {
            node_id: format!("ax{backend}"),
            ignored: false,
            ignored_reasons: Vec::new(),
            role: Some("image".into()),
            name: Some("Logo".into()),
            name_source: Some(source),
            description: None,
            value: None,
            properties: Vec::new(),
            child_ids: Vec::new(),
            parent_id: None,
            backend_dom_node_id: Some(backend),
        }])
    }

    /// Ohne feine Quellen bleibt `Attribute` unbestimmt; mit ihnen kommt die
    /// tatsächliche Quelle an, und unbekannte Kennungen bleiben `None`.
    #[test]
    fn feine_namensquellen_ersetzen_die_grobe_zuordnung() {
        let ax = ax_mit_quelle(7, NameSource::Attribute);
        let doc = build_document(&beispielseite(), &ax).unwrap();
        let img = elements(&doc).find(|n| n.is_element("img")).unwrap();
        assert_eq!(doc.name_source(img), None);
        assert_eq!(doc.chrome_name_source(img), None);

        for (label, erwartet) in [
            ("alt", Some(SharedNameSource::Alt)),
            ("aria-label", Some(SharedNameSource::AriaLabel)),
            ("aria-labelledby", Some(SharedNameSource::AriaLabelledBy)),
            ("label", Some(SharedNameSource::Label)),
            ("value", Some(SharedNameSource::Value)),
            ("figcaption", None),
        ] {
            let doc = build_document(&beispielseite(), &ax)
                .unwrap()
                .with_chrome_name_sources(&HashMap::from([(7, label.to_string())]));
            let img = elements(&doc).find(|n| n.is_element("img")).unwrap();
            assert_eq!(doc.name_source(img), erwartet, "{label}");
            assert_eq!(doc.chrome_name_source(img), Some(label));
        }
    }

    /// iframes bringen ein eigenes Dokument mit eigenem `lang`/`title` mit.
    /// Waere es Teil dieses Baums, meldete `document/title-missing` den
    /// falschen Titel bzw. gar keinen.
    #[test]
    fn iframe_inhalt_wird_nicht_betreten() {
        let mit_iframe = cdp(serde_json::json!({
            "nodeId": 1, "backendNodeId": 1, "nodeType": 9,
            "nodeName": "#document", "localName": "", "nodeValue": "",
            "children": [
                element(2, "html", &[], serde_json::json!([
                    element(3, "body", &[], serde_json::json!([
                        {
                            "nodeId": 4, "backendNodeId": 4, "nodeType": 1,
                            "nodeName": "IFRAME", "localName": "iframe",
                            "nodeValue": "", "children": [],
                            "contentDocument": {
                                "nodeId": 5, "backendNodeId": 5, "nodeType": 9,
                                "nodeName": "#document", "localName": "", "nodeValue": "",
                                "children": [element(6, "html", &[], serde_json::json!([
                                    element(7, "p", &[], serde_json::json!([]))
                                ]))]
                            }
                        }
                    ]))
                ]))
            ]
        }));

        let doc = build_document(&mit_iframe, &leerer_ax()).unwrap();
        assert!(elements(&doc).any(|n| n.is_element("iframe")));
        assert!(
            !elements(&doc).any(|n| n.is_element("p")),
            "Inhalt des iframe-Dokuments darf nicht im Baum stehen"
        );
    }

    /// Was der AX-Baum führt und der DOM-Abzug nicht, ist Inhalt, der nach dem
    /// Abzug entstand (#1180) -- bis auf das, was der Browser selbst unter
    /// einem Element baut (Schattenbaum) und die Knoten, die der Abzug
    /// anders führt.
    #[test]
    fn ax_elemente_ohne_dom_knoten_sind_nachgerenderter_inhalt() {
        let kind = |backend: i64, role: &str, parent: i64, ignored: bool| {
            let mut n = ax_knoten(backend, role, None, ignored);
            n.parent_id = Some(format!("ax-{parent}"));
            n
        };
        let mut wurzel = ax_knoten(1, "RootWebArea", None, false);
        wurzel.child_ids = vec!["ax-7".into(), "ax-8".into()];
        let mut bild = ax_knoten(7, "image", None, false);
        bild.parent_id = Some("ax-1".into());
        bild.child_ids = vec!["ax-60".into(), "ax-61".into()];
        let mut link = ax_knoten(8, "link", None, false);
        link.parent_id = Some("ax-1".into());
        link.child_ids = vec![
            "ax-50".into(),
            "ax-51".into(),
            "ax-52".into(),
            "ax-53".into(),
        ];
        let ax = AXTree::from_nodes(vec![
            wurzel,
            bild,
            link,
            // Neu unter dem Link: gezählt, außer Text, Listenmarke, Ignoriertes.
            kind(50, "button", 8, false),
            kind(51, "StaticText", 8, false),
            kind(52, "ListMarker", 8, false),
            kind(53, "generic", 8, true),
            // Unter dem Bild baut der Browser selbst: nicht gezählt.
            kind(60, "generic", 7, false),
            kind(61, "button", 60, false),
        ]);
        let doc = build_document(&beispielseite(), &ax).unwrap();
        assert_eq!(
            doc.ax_elements_missing(&ax).into_iter().collect::<Vec<_>>(),
            [50]
        );
        // Ein Dokument, das alles führt, hat nichts nachzuholen.
        assert!(doc
            .ax_elements_missing(&AXTree::from_nodes(vec![ax_knoten(
                7, "image", None, false
            )]))
            .is_empty());
    }
}
