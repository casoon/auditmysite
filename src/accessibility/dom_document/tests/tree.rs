use crate::accessibility::dom_document::*;

use a11y_dom::{elements, NodeKind};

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

fn ax_knoten(backend: i64, role: &str, name: Option<&str>, ignored: bool) -> super::super::AXNode {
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
