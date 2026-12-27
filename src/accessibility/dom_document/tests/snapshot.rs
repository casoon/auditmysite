use std::collections::HashSet;

use a11y_dom::{Color, ColorPairs, ComputedStyle, Layout, Rect};
use chromiumoxide::cdp::browser_protocol::dom_snapshot::CaptureSnapshotReturns;

use crate::accessibility::dom_document::passes::{
    clip_around, narrow_pairs, sample_candidates, sample_from_image, samples_or_none, Samples,
    MAX_SAMPLE_DEPTH,
};
use crate::accessibility::dom_document::snapshot::{
    clip_path_hides, clip_rect_is_empty, color_pairs, parse_color, scroll_overflow, LayoutStyle,
    Overlap, SnapshotValues, SNAPSHOT_STYLES,
};
use crate::accessibility::dom_document::*;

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
fn werte<'a>(display: &'a str, color: &'a str, bg: &'a str, bg_image: &'a str) -> [&'a str; 37] {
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
        "none",
        "rgb(0, 0, 0)",
    ]
}

/// Setzt einen Wert aus [`SNAPSHOT_STYLES`] beim Namen.
fn mit<'a>(mut v: [&'a str; 37], property: &str, value: &'a str) -> [&'a str; 37] {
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

/// `finite_animation_s` (#1345): Dauer mal Wiederholungen der längsten
/// endlichen Animation; endlose, angehaltene und fehlende zählen nicht.
#[test]
fn finite_animation_ist_dauer_mal_wiederholungen() {
    let block = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
    let animiert = |name, dauer, anzahl, zustand| {
        mit(
            mit(
                mit(
                    mit(block, "animation-name", name),
                    "animation-duration",
                    dauer,
                ),
                "animation-iteration-count",
                anzahl,
            ),
            "animation-play-state",
            zustand,
        )
    };
    for (name, dauer, anzahl, zustand, erwartet) in [
        ("pulse", "2s", "3", "running", 6.0),
        ("pulse", "2s", "2.5", "running", 5.0),
        ("pulse, spin", "2s, 500ms", "2, 20", "running", 10.0),
        ("pulse, spin", "6s, 1s", "infinite, 1", "running", 1.0),
        ("pulse", "60s", "1", "paused", 0.0),
        ("none", "60s", "1", "running", 0.0),
        ("pulse", "auto", "1", "running", 0.0),
    ] {
        let werte = animiert(name, dauer, anzahl, zustand);
        let snapshot = snapshot_mit_namen(
            &[-1, 0],
            &[9, 1],
            &["", "HTML"],
            &[(1, &werte, [0.0, 0.0, 800.0, 600.0])],
        );
        let styles = LayoutStyles::from_snapshot(&snapshot);
        assert_eq!(
            styles.by_backend[&2].finite_animation_s,
            Some(erwartet),
            "{name} {dauer} {anzahl} {zustand}"
        );
    }
}

/// `body` > `div` je Muster > `span` mit Text. Gemeldet wird, ob der
/// `span` als optisch verborgen gilt.
fn verborgen(div: [&str; 37], div_rect: [f64; 4], span_rect: [f64; 4]) -> Option<bool> {
    let span = werte("inline", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
    verborgen_mit(div, div_rect, span, span_rect)
}

/// Wie [`verborgen`], der `span` absolut positioniert.
fn verborgen_absolut(div: [&str; 37], div_rect: [f64; 4], span_rect: [f64; 4]) -> Option<bool> {
    let span = mit(
        werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none"),
        "position",
        "absolute",
    );
    verborgen_mit(div, div_rect, span, span_rect)
}

fn verborgen_mit(
    div: [&str; 37],
    div_rect: [f64; 4],
    span: [&str; 37],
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
fn hintergrund_neben(wrapper: [&str; 37], wrapper_rect: [f64; 4]) -> Option<Color> {
    let figure = werte("block", "rgb(0, 0, 0)", "rgba(0, 0, 0, 0)", "none");
    hintergrund_unter(wrapper, wrapper_rect, figure)
}

fn hintergrund_unter(
    wrapper: [&str; 37],
    wrapper_rect: [f64; 4],
    caption: [&str; 37],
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

/// `body` > `svg` (dunkler Hintergrund) > `text` mit Textknoten. SVG-Text wird
/// mit `fill` gemalt, nicht mit `color` (geographia.eu `text.band-label`,
/// #1305): Die Textfarbe ist die `fill`, nicht die vererbte dunkle `color`.
fn svg_textfarbe(fill: &str) -> (Option<Color>, Option<Color>) {
    let body = werte("block", "rgb(21, 32, 25)", "rgb(241, 243, 239)", "none");
    let svg = werte("block", "rgb(21, 32, 25)", "rgb(11, 16, 32)", "none");
    let text = mit(
        werte("block", "rgb(21, 32, 25)", "rgba(0, 0, 0, 0)", "none"),
        "fill",
        fill,
    );
    let snapshot = snapshot_mit_namen(
        &[-1, 0, 1, 2, 3],
        &[9, 1, 1, 1, 3],
        &["#document", "BODY", "svg", "text", "#text"],
        &[
            (1, &body, [0.0, 0.0, 800.0, 600.0]),
            (2, &svg, [0.0, 0.0, 400.0, 200.0]),
            (3, &text, [10.0, 10.0, 100.0, 20.0]),
            (4, &text, [10.0, 10.0, 100.0, 20.0]),
        ],
    );
    let styles = LayoutStyles::from_snapshot(&snapshot);
    let style = &styles.by_backend[&4].style;
    (style.color, style.background_color)
}

#[test]
fn svg_text_wird_mit_fill_gemalt() {
    let weiss = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    let (farbe, hintergrund) = svg_textfarbe("rgb(255, 255, 255)");
    assert_eq!(farbe, Some(weiss), "fill statt der vererbten color");
    assert_eq!(
        hintergrund,
        Some(Color {
            r: 11,
            g: 16,
            b: 32,
            a: 255
        }),
        "der Hintergrund des svg-Elements"
    );
    assert_eq!(
        svg_textfarbe("none").0,
        None,
        "ohne Füllung gibt es keine bestimmbare Textfarbe"
    );
    assert_eq!(
        svg_textfarbe("url(\"#verlauf\")").0,
        None,
        "ein Farbverlauf als Füllung ist unbestimmt"
    );
}

/// Hintergrund und Farbpaare des SVG-Texts in `body` > `div` (helle Karte) >
/// `svg` > Form, Text. `shape_fill` und `shape_rect` beschreiben die Form vor
/// dem Text (`None`: keine), `shape_after` legt sie hinter den Text in der
/// Dokumentreihenfolge. Der Text liegt bei `[10, 10, 100, 20]`.
fn svg_text_ueber_form(
    shape_fill: Option<&str>,
    shape_rect: [f64; 4],
    shape_after: bool,
) -> (Option<Color>, Option<ColorPairs>) {
    let body = werte("block", "rgb(17, 17, 17)", "rgb(255, 255, 255)", "none");
    let card = werte("block", "rgb(17, 17, 17)", "rgb(240, 226, 195)", "none");
    let svg = werte("block", "rgb(17, 17, 17)", "rgba(0, 0, 0, 0)", "none");
    let shape = mit(
        werte("block", "rgb(17, 17, 17)", "rgba(0, 0, 0, 0)", "none"),
        "fill",
        shape_fill.unwrap_or("none"),
    );
    let text = mit(
        werte("block", "rgb(17, 17, 17)", "rgba(0, 0, 0, 0)", "none"),
        "fill",
        "rgb(234, 223, 198)",
    );
    let text_rect = [10.0, 10.0, 100.0, 20.0];
    let mut names = vec!["#document", "BODY", "DIV", "svg", "text", "#text"];
    let mut types = vec![9, 1, 1, 1, 1, 3];
    let mut parents = vec![-1, 0, 1, 2, 3, 4];
    let mut layout: Vec<(i64, &[&str], [f64; 4])> = vec![
        (1, &body, [0.0, 0.0, 800.0, 600.0]),
        (2, &card, [0.0, 0.0, 420.0, 200.0]),
        (3, &svg, [0.0, 0.0, 400.0, 150.0]),
        (4, &text, text_rect),
        (5, &text, text_rect),
    ];
    if shape_after {
        names.insert(6, "rect");
        types.insert(6, 1);
        parents.insert(6, 3);
        layout.push((6, &shape, shape_rect));
    } else {
        names.insert(4, "rect");
        types.insert(4, 1);
        parents.insert(4, 3);
        parents[5] = 3;
        parents[6] = 5;
        layout.insert(3, (4, &shape, shape_rect));
        layout[4].0 = 5;
        layout[5].0 = 6;
    }
    let snapshot = snapshot_mit_namen(&parents, &types, &names, &layout);
    let styles = LayoutStyles::from_snapshot(&snapshot);
    let at = names.iter().position(|n| *n == "text").unwrap() as i64 + 1;
    let entry = &styles.by_backend[&at];
    (entry.style.background_color, entry.color_pairs.clone())
}

/// SVG-Text über einer gefüllten Form im selben `svg` (casoon.de
/// `div.bento-bild`, helles Licht auf dunklem `rect` in heller Karte): Der
/// Hintergrund ist die Form, nicht der CSS-Kasten der Karte; er ist nicht aus
/// den Stilen bestimmbar, der Kontrast bleibt offen. Eine Form ohne Füllung,
/// neben dem Text oder erst danach gemalt ist kein Hintergrund.
#[test]
fn svg_text_ueber_gefuellter_form_hat_keinen_css_hintergrund() {
    let karte = Color {
        r: 240,
        g: 226,
        b: 195,
        a: 255,
    };
    let ueber = [0.0, 0.0, 400.0, 150.0];
    let (hintergrund, paare) = svg_text_ueber_form(Some("rgb(90, 78, 56)"), ueber, false);
    assert_eq!(hintergrund, None, "die Form liegt hinter dem Text");
    assert_eq!(
        paare,
        Some(ColorPairs::default()),
        "leere Paare: gebraucht, aber nicht bestimmbar"
    );
    let (hintergrund, _) = svg_text_ueber_form(Some("url(\"#verlauf\")"), ueber, false);
    assert_eq!(hintergrund, None, "ein Verlauf als Füllung malt auch");
    for (fill, rect, danach, grund) in [
        (None, ueber, false, "fill: none malt nichts"),
        (
            Some("rgba(0, 0, 0, 0)"),
            ueber,
            false,
            "ganz durchsichtig malt nichts",
        ),
        (
            Some("rgb(90, 78, 56)"),
            [300.0, 100.0, 50.0, 40.0],
            false,
            "die Form liegt neben dem Text",
        ),
        (
            Some("rgb(90, 78, 56)"),
            ueber,
            true,
            "die Form wird erst nach dem Text gemalt",
        ),
    ] {
        let (hintergrund, _) = svg_text_ueber_form(fill, rect, danach);
        assert_eq!(hintergrund, Some(karte), "{grund}");
    }
}

/// Ein klebender Kopfbereich über einer ebenfalls klebenden dunklen Bühne
/// (geographia.eu, #1304): Der Text des Kopfbereichs liegt auf der Bühne, nicht
/// auf dem hellen Hintergrund des Vorfahren `body`; der Hintergrund ist
/// unbestimmt. Ohne `sticky` als positionierten Fall maß die Regel hellen Text
/// gegen `body` (1,04:1).
#[test]
fn klebender_kopf_ueber_klebender_buehne_macht_den_hintergrund_unbestimmbar() {
    let sticky_buehne = mit(
        werte("block", "rgb(0, 0, 0)", "rgb(6, 26, 44)", "none"),
        "position",
        "sticky",
    );
    let kopf = mit(
        werte("block", "rgb(245, 248, 246)", "rgba(0, 0, 0, 0)", "none"),
        "position",
        "sticky",
    );
    let body = werte("block", "rgb(0, 0, 0)", "rgb(241, 243, 239)", "none");
    let link = werte("inline", "rgb(245, 248, 246)", "rgba(0, 0, 0, 0)", "none");
    let hintergrund = |kopf: [&str; 37], buehne: [&str; 37]| {
        let snapshot = snapshot_mit_stilen(
            &[-1, 0, 1, 1, 2, 4],
            &[9, 1, 1, 1, 1, 3],
            &[
                (1, &body, [0.0, 0.0, 800.0, 600.0]),
                (2, &kopf, [12.0, 8.0, 780.0, 56.0]),
                (3, &buehne, [12.0, 12.0, 780.0, 500.0]),
                (4, &link, [20.0, 20.0, 80.0, 20.0]),
                (5, &link, [20.0, 20.0, 40.0, 20.0]),
            ],
        );
        LayoutStyles::from_snapshot(&snapshot).by_backend[&5]
            .style
            .background_color
    };
    assert_eq!(hintergrund(kopf, sticky_buehne), None);
    let im_fluss = mit(kopf, "position", "static");
    let buehne_im_fluss = mit(sticky_buehne, "position", "static");
    assert!(
        hintergrund(im_fluss, buehne_im_fluss).is_some(),
        "zwei Geschwister im Fluss liegen nebeneinander"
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
        finite_animation_s: None,
        color_pairs: None,
        text_boxes: Vec::new(),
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
        std::future::pending::<Result<Samples>>(),
    )
    .await;
    assert_eq!(samples_or_none(haengt), Samples::default());
    let fehler: Result<Samples> = Err(AuditError::AXTreeExtractionFailed { reason: "x".into() });
    assert_eq!(samples_or_none(Ok(fehler)), Samples::default());
    let gut = Samples {
        luminances: HashMap::from([(1, vec![0.5])]),
        ..Samples::default()
    };
    assert_eq!(samples_or_none(Ok(Ok(gut.clone()))), gut);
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
        finite_animation_s: None,
        color_pairs: None,
        text_boxes: Vec::new(),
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

/// Korpus `contrast_unpainted_sibling` als Ebenen-Baum (#1194): Ein
/// Leuchten (Bild) und eine Haarlinie (Fläche), beide absolut über dem
/// Text, aber `opacity: 0`, malen nichts und decken den Text nicht. Seit
/// die Abtastung 150 Elemente misst (#1207), rettet sie den Korpusfall
/// auch bei falscher Ebenenlogik; dieser Test hält die Logik selbst fest.
#[test]
fn durchsichtige_ebenen_decken_den_text_nicht() {
    let kasten = Some(Rect {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 100.0,
    });
    let baum = |deckkraft: &str| {
        [
            farbwerte(&[("position", "relative")]),
            farbwerte(&[("position", "absolute")]),
            farbwerte(&[
                ("position", "absolute"),
                ("opacity", deckkraft),
                (
                    "background-image",
                    "radial-gradient(rgba(234, 88, 12, 0.4), rgba(0, 0, 0, 0))",
                ),
            ]),
            farbwerte(&[
                ("position", "absolute"),
                ("opacity", deckkraft),
                ("background-color", "rgb(0, 0, 0)"),
            ]),
            farbwerte(&[("position", "relative")]),
            farbwerte(&[]),
        ]
    };
    // section > (div.layer > div.glow), div.rule, div.wrap > span
    let eltern = [-1, 0, 1, 0, 0, 4];
    let namen = ["SECTION", "DIV", "DIV", "DIV", "DIV", "SPAN"];
    let rahmen = [kasten; 6];

    let werte = baum("0");
    assert!(!Overlap::new(&werte, &rahmen, &eltern, &namen).covers(5));
    let werte = baum("1");
    assert!(Overlap::new(&werte, &rahmen, &eltern, &namen).covers(5));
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

const DARK_TO_PALE: &str =
    "linear-gradient(to right, rgb(15, 23, 42) 60%, rgb(241, 245, 249) 100%)";

fn opaque(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b, a: 255 }
}

/// #1420: a background clipped to the text is the colour of transparent
/// glyphs and no surface behind opaque ones.
#[test]
fn a_background_clipped_to_the_text_is_no_surface_behind_it() {
    let white = opaque(255, 255, 255);
    let clipped = |color: &'static str| {
        farbwerte(&[
            ("color", color),
            ("display", "block"),
            ("position", "static"),
            (
                "background-image",
                "linear-gradient(to right, rgb(30, 58, 138), rgb(60, 88, 168))",
            ),
            ("background-clip", "text"),
        ])
    };

    // Opaque text: the plain colours apply.
    let values = [clipped("rgb(17, 17, 17)")];
    assert_eq!(color_pairs(0, &values, values[0].as_ref(), &[-1]), None);

    // Transparent text: stops and middle of the gradient on the canvas.
    let values = [clipped("rgba(0, 0, 0, 0)")];
    let p = color_pairs(0, &values, values[0].as_ref(), &[-1]).unwrap();
    assert_eq!(
        p.pairs,
        [
            (opaque(30, 58, 138), white),
            (opaque(60, 88, 168), white),
            (opaque(45, 73, 153), white),
        ]
    );

    // The text of an inline child takes the fill of its parent, that of a
    // block or of a child with its own surface is not determinable.
    let child = |props: &[(&str, &str)]| {
        let values = [clipped("rgba(0, 0, 0, 0)"), farbwerte(props)];
        color_pairs(1, &values, values[1].as_ref(), &[-1, 0])
            .unwrap()
            .pairs
            .len()
    };
    let transparent = ("color", "rgba(0, 0, 0, 0)");
    let inline = ("display", "inline");
    let in_flow = ("position", "static");
    assert_eq!(child(&[transparent, inline, in_flow]), 3);
    assert_eq!(child(&[transparent, ("display", "block"), in_flow]), 0);
    assert_eq!(
        child(&[
            transparent,
            inline,
            in_flow,
            ("background-color", "rgb(0, 0, 0)")
        ]),
        0
    );

    // Layers partly on the text, partly on the box, and a translucent text.
    let mut mixed = clipped("rgb(17, 17, 17)");
    let at = SNAPSHOT_STYLES
        .iter()
        .position(|p| *p == "background-clip")
        .unwrap();
    mixed.as_mut().unwrap().0[at] = Some("text, border-box".into());
    let values = [mixed];
    let p = color_pairs(0, &values, values[0].as_ref(), &[-1]).unwrap();
    assert!(p.pairs.is_empty());
    let values = [clipped("rgba(17, 17, 17, 0.5)")];
    let p = color_pairs(0, &values, values[0].as_ref(), &[-1]).unwrap();
    assert!(p.pairs.is_empty());
}

/// #1420: where the stops of a gradient disagree, the pixels in the box of the
/// text decide. The picture: 60 columns dark, 20 pale, 20 in the text colour.
#[test]
fn the_pixels_behind_the_text_decide_where_the_stops_disagree() {
    let (dark, pale, white) = (
        opaque(15, 23, 42),
        opaque(241, 245, 249),
        opaque(255, 255, 255),
    );
    let mut rgba = Vec::new();
    for _ in 0..10 {
        for x in 0..100 {
            let c = match x {
                0..60 => dark,
                60..80 => pale,
                _ => white,
            };
            rgba.extend_from_slice(&[c.r, c.g, c.b, 255]);
        }
    }
    let view = pixel_diff::RgbaView::new(100, 10, &rgba).expect("view");
    let rect = |x: f32, width: f32| Rect {
        x,
        y: 50.0,
        width,
        height: 10.0,
    };
    let clip = rect(200.0, 100.0);
    let values = [farbwerte(&[
        ("color", "rgb(255, 255, 255)"),
        ("background-image", DARK_TO_PALE),
    ])];
    let entry = |text_box: Rect| LayoutStyle {
        style: ComputedStyle {
            color: Some(white),
            ..ComputedStyle::default()
        },
        bounds: Some(clip),
        scroll_overflow_px: None,
        visually_hidden: Some(false),
        own_text: true,
        main_document: true,
        layout: None,
        finite_animation_s: None,
        color_pairs: color_pairs(0, &values, values[0].as_ref(), &[-1]),
        text_boxes: vec![text_box],
        fixed_or_sticky: false,
        overflow_clips: false,
    };
    let pairs = |e: &LayoutStyle| narrow_pairs(view, e, &clip).map(|p| p.pairs);

    assert_eq!(pairs(&entry(rect(210.0, 40.0))), Some(vec![(white, dark)]));
    assert_eq!(pairs(&entry(rect(262.0, 10.0))), Some(vec![(white, pale)]));
    // Crossing: both ends stay, the rule leaves the text to a review.
    assert_eq!(
        pairs(&entry(rect(240.0, 30.0))),
        Some(vec![(white, pale), (white, dark)])
    );
    // Text in the colour of the pixels behind it: the stops stay.
    assert_eq!(pairs(&entry(rect(270.0, 25.0))), None);

    // Pairs that agree, a shadow, `opacity`: nothing to decide.
    let with = |change: &dyn Fn(&mut ColorPairs)| {
        let mut e = entry(rect(210.0, 40.0));
        change(e.color_pairs.as_mut().unwrap());
        pairs(&e)
    };
    assert_eq!(with(&|p| p.pairs.retain(|(_, b)| *b == dark)), None);
    assert_eq!(with(&|p| p.halo.push(dark)), None);
    assert_eq!(with(&|p| p.opacity = Some(0.5)), None);
}
