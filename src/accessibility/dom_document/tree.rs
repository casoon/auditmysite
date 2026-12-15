//! Das Umkopieren des CDP-Dokumentbaums in die Arena: der flache Baum mit
//! aufgelösten Shadow Roots und Slots, die Backend-IDs im Gleichschritt mit
//! den Arena-Indizes.

use std::collections::HashMap;
use std::sync::Arc;

use a11y_dom::Arena;
use a11y_perception::AXTree;
use chromiumoxide::cdp::browser_protocol::dom::{Node as CdpNode, ShadowRootType};
use tracing::debug;

use super::snapshot::LayoutStyles;
use super::{index_ax_tree, CdpDocument, ELEMENT_NODE, TEXT_NODE};
use crate::error::{AuditError, Result};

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

pub(super) fn build(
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
