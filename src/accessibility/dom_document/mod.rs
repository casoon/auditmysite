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
//!
//! # Aufteilung
//!
//! - `mod.rs`: [`CdpDocument`] mit [`Document`] und [`Semantics`] über die
//!   nativen AX-Werte, dazu die öffentlichen Abrufe ([`fetch_dom_document`],
//!   [`fetch_dom_capture`], [`DomCapture`]).
//! - `tree.rs`: das Umkopieren des CDP-Baums in die Arena (flacher Baum,
//!   Shadow Roots, Slots, Leerraum-Textknoten).
//! - `snapshot.rs`: der `DOMSnapshot` als [`LayoutStyles`] (berechnete Stile,
//!   Geometrie, Hintergrund, Farbpaare, optisch verborgen).
//! - `passes.rs`: was in der laufenden Seite gemessen wird (Skriptdurchgänge,
//!   Hintergrund-Abtastung, Stylesheets).
//! - `rendering.rs`: [`RenderedCdpDocument`], Tier 3 ([`Rendering`](a11y_dom::Rendering)).

mod passes;
mod rendering;
mod snapshot;
mod tree;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use a11y_dom::{
    Arena, ArenaNode, Document, NameSource as SharedNameSource, Node, NodeKind, Semantics,
};
use chromiumoxide::cdp::browser_protocol::dom::{GetDocumentParams, Node as CdpNode};
use chromiumoxide::Page;
use tracing::warn;

use super::extractor::ChromeNameSources;
use super::probes::{ProbeNote, ProbeSelection, Probes};
use crate::error::{AuditError, Result};
use a11y_perception::{AXNode, AXTree, NameSource};

pub use passes::fetch_stylesheets;
use passes::{fetch_layout_styles, fetch_snapshot_styles};
pub use rendering::RenderedCdpDocument;
pub use snapshot::LayoutStyles;
use snapshot::BROWSER_SHADOW_HOSTS;
use tree::build;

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

    /// Writes the names of [`Self::with_spec_names_for_figure_links`] into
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
    pub(super) fn with_spec_names_for_figure_links(mut self) -> Self {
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

/// Baut ein [`CdpDocument`] aus einem CDP-Dokumentknoten und dem AXTree.
///
/// Getrennt von [`fetch_dom_document`], damit der Umbau ohne laufenden Browser
/// geprüft werden kann.
pub fn build_document(root: &CdpNode, ax_tree: &AXTree) -> Result<CdpDocument> {
    build(root, ax_tree, None)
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
mod tests;
