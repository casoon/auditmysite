//! Was der Abzug an der laufenden Seite misst: die Skriptdurchgänge
//! (überdeckt, animiert, Paint-Reihenfolge), der `DOMSnapshot`-Aufruf, die
//! Hintergrund-Abtastung über ein Bildschirmfoto und die Stylesheets.

use std::collections::{HashMap, HashSet};

use a11y_dom::{Color, ColorPairs, Rect};
use chromiumoxide::cdp::browser_protocol::dom::DescribeNodeParams;
use chromiumoxide::cdp::browser_protocol::dom_snapshot::CaptureSnapshotParams;
use chromiumoxide::cdp::browser_protocol::page::{CaptureScreenshotFormat, Viewport};
use chromiumoxide::cdp::js_protocol::runtime::{
    EvaluateParams, GetPropertiesParams, ReleaseObjectGroupParams,
};
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::Page;
use tracing::{debug, warn};

use super::snapshot::{LayoutStyle, LayoutStyles, SNAPSHOT_STYLES};
use crate::accessibility::probes::{run_probes, ProbeSelection};
use crate::error::{AuditError, Result};

/// Elemente mit eigenem Text, deren Mitte im sichtbaren Bereich liegt und
/// dort von einem fremden fixierten oder klebenden Element überdeckt wird —
/// etwa einem Cookie-Banner (#716 Fall 7). `elementFromPoint` an der Mitte,
/// durch offene Shadow Roots hinab wie in der lokalen Kontrastregel; ein
/// Element mit `pointer-events: none` trifft es nicht.
const OBSCURED_JS: &str = include_str!("../js/obscured.js");

/// Hides the text of the page for the backdrop screenshot, and brings it back.
const TEXT_INK_HIDE_JS: &str = include_str!("../js/text_ink_hide.js");
const TEXT_INK_SHOW_JS: &str = include_str!("../js/text_ink_show.js");

/// Elemente, auf denen eine *endliche* Animation oder ein Übergang noch läuft
/// (`document.getAnimations()`, `playState` `running`, endliches `endTime`) —
/// ihre Größe ist noch nicht die endgültige (#706). Endlose Animationen
/// zählen nicht, sie kommen nie zur Ruhe. Höchstens 200, die Zahl der
/// `describeNode`-Aufrufe bleibt begrenzt.
const ANIMATING_JS: &str = include_str!("../js/animating.js");

/// Paint order for the visual audit: for each text or interactive element in
/// the viewport the elements topmost at five sample points (centre and four
/// inset corners). One script call returns the elements plus an index table
/// as the last, string-valued item; one `describeNode` per distinct element
/// maps them to backend ids. Result: candidate backend id -> hit backend ids.
const TOP_NODES_JS: &str = include_str!("../js/top_nodes.js");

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
pub(super) async fn fetch_snapshot_styles(page: &Page) -> Result<LayoutStyles> {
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
pub(super) async fn fetch_layout_styles(
    page: &Page,
    selection: ProbeSelection,
) -> Result<LayoutStyles> {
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
    let samples = samples_or_none(
        tokio::time::timeout(SAMPLE_TIMEOUT, sample_backdrops(page, &styles)).await,
    );
    styles.backdrops = samples.luminances;
    for (id, pairs) in samples.pairs {
        if let Some(entry) = styles.by_backend.get_mut(&id) {
            entry.color_pairs = Some(pairs);
        }
    }
    // Outside the timeout: a sampling cut off in the middle leaves no page
    // without its text.
    if let Err(e) = page.evaluate(TEXT_INK_SHOW_JS).await {
        warn!("Hintergrund-Abtastung: Text wieder einblenden: {e}");
    }
    // Zuletzt: Die berührenden Messungen stellen Fokus, Scrollposition und
    // Wert wieder her, ehe etwas anderes die Seite liest; der Snapshot und die
    // Abtastung oben sahen die Seite unberührt.
    styles.probes = run_probes(page, selection).await;
    Ok(styles)
}

/// What the screenshot without the text ink says, per backend id.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Samples {
    /// See [`LayoutStyles::backdrops`].
    pub(super) luminances: HashMap<i64, Vec<f64>>,
    /// Colour pairs decided by the pixels, from [`narrow_pairs`].
    pub(super) pairs: HashMap<i64, ColorPairs>,
}

/// Obergrenze für die ganze Abtastung — Bildschirmfoto und Dekodierung. Eine
/// Seite, die das Foto nie liefert, hielte sonst den ganzen Audit an.
const SAMPLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Scheitert die Abtastung oder läuft sie in [`SAMPLE_TIMEOUT`], bekommt
/// kein Element einen abgetasteten Hintergrund — der Text bleibt `UNTESTED`,
/// der Audit läuft weiter.
pub(super) fn samples_or_none(
    sampled: std::result::Result<Result<Samples>, tokio::time::error::Elapsed>,
) -> Samples {
    match sampled {
        Ok(Ok(samples)) => samples,
        Ok(Err(e)) => {
            warn!("{e}");
            Samples::default()
        }
        Err(_) => {
            warn!(
                "Hintergrund-Abtastung nach {} s abgebrochen; Text ohne bestimmbaren Hintergrund bleibt ungeprueft",
                SAMPLE_TIMEOUT.as_secs()
            );
            Samples::default()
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
pub(super) const MAX_SAMPLE_DEPTH: f32 = 30000.0;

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
/// Für das Foto ist der Text durchsichtig ([`TEXT_INK_HIDE_JS`]): In einem
/// schmalen Kasten sind sonst die meisten Pixel Glyphen, und Median und 40.
/// Perzentil der Regel messen den Text gegen sich selbst (#1406).
/// Die Kandidaten der Abtastung ([`sample_backdrops`]): Elemente mit eigenem Text im
/// Hauptdokument, dargestellt, mit Textfarbe, aber ohne bestimmbaren
/// Hintergrund, weder optisch verborgen noch überdeckt, ganz im Dokument
/// bis `(Breite, Tiefe)` in Dokumentkoordinaten wie die Rahmen des
/// Snapshots. Überdeckt heißt: beim Messen im sichtbaren Bereich verdeckt
/// (`OBSCURED_JS`); was darunter liegt, gilt nicht als verdeckt. Die
/// größten zuerst, seitenweit höchstens [`MAX_SAMPLED`]; je Kandidat
/// Backend-ID und Rahmen.
pub(super) fn sample_candidates(styles: &LayoutStyles, area: (f32, f32)) -> Vec<(i64, Rect)> {
    let (width, depth) = area;
    let obscured = |id: &i64| styles.obscured.as_ref().is_some_and(|o| o.contains(id));
    let mut candidates: Vec<(i64, Rect)> = styles
        .by_backend
        .iter()
        .filter(|(id, e)| {
            e.own_text
                && e.style.color.is_some()
                && e.style.background_color.is_none()
                // Undetermined by its colour pairs (SVG text over a shape): the rule
                // does not read a sample.
                && !e.color_pairs.as_ref().is_some_and(|p| p.pairs.is_empty())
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
pub(super) fn clip_around(candidates: &[(i64, Rect)]) -> Rect {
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
async fn sample_backdrops(page: &Page, styles: &LayoutStyles) -> Result<Samples> {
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
        return Ok(Samples::default());
    }
    let clip = clip_around(&candidates);
    page.evaluate(TEXT_INK_HIDE_JS)
        .await
        .map_err(|e| failed("Text ausblenden", e.to_string()))?;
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
    Ok(Samples {
        luminances: sample_from_image(image.as_view(), &candidates, &clip),
        pairs: candidates
            .iter()
            .filter_map(|(id, _)| {
                let pairs = narrow_pairs(image.as_view(), styles.by_backend.get(id)?, &clip)?;
                Some((*id, pairs))
            })
            .collect(),
    })
}

/// The contrast thresholds of 1.4.3 and 1.4.6.
const CONTRAST_THRESHOLDS: [f64; 3] = [3.0, 4.5, 7.0];

/// The pairs of a text over a gradient, reduced to the part of the gradient
/// the text lies on (#1420). The stops say which colours a gradient has, not
/// where: where they disagree about a threshold, the pixels in the boxes of
/// the text decide, given as the pair with the lowest and the one with the
/// highest contrast. A text that crosses from a passing to a failing part
/// keeps two pairs that disagree and stays a review.
///
/// `None` keeps the pairs of the stops: they agree, a shadow or `opacity`
/// changes the colours, there is nothing to sample, or a pixel has the colour
/// of the text. The rule leaves such a pair out as invisible text, and the
/// remaining one would decide alone.
pub(super) fn narrow_pairs(
    view: pixel_diff::RgbaView<'_>,
    entry: &LayoutStyle,
    clip: &Rect,
) -> Option<ColorPairs> {
    let known = entry.color_pairs.as_ref()?;
    let front = entry.style.color?;
    let contrast = |(text, back): &(Color, Color)| text.contrast_ratio(*back);
    let agree = CONTRAST_THRESHOLDS.iter().all(|t| {
        let passing = known.pairs.iter().filter(|p| contrast(p) >= *t).count();
        passing == 0 || passing == known.pairs.len()
    });
    if agree || !known.halo.is_empty() || known.opacity.is_some_and(|o| o < 1.0) {
        return None;
    }
    let mut lowest: Option<(Color, Color)> = None;
    let mut highest: Option<(Color, Color)> = None;
    for r in &entry.text_boxes {
        let left = (r.x - clip.x).ceil().max(0.0) as u32;
        let top = (r.y - clip.y).ceil().max(0.0) as u32;
        let right = ((r.x + r.width - clip.x).floor() as u32).min(view.width);
        let bottom = ((r.y + r.height - clip.y).floor() as u32).min(view.height);
        let pixels = right.saturating_sub(left) as usize * bottom.saturating_sub(top) as usize;
        let step = (pixels as f64 / SAMPLES_PER_ELEMENT as f64)
            .sqrt()
            .ceil()
            .max(1.0) as usize;
        for y in (top..bottom).step_by(step) {
            for x in (left..right).step_by(step) {
                let at = (y as usize * view.width as usize + x as usize) * 4;
                let back = Color {
                    r: view.data[at],
                    g: view.data[at + 1],
                    b: view.data[at + 2],
                    a: 255,
                };
                let pair = (front.composite_over(back), back);
                if pair.0 == pair.1 {
                    return None;
                }
                if lowest.is_none_or(|l| contrast(&pair) < contrast(&l)) {
                    lowest = Some(pair);
                }
                if highest.is_none_or(|h| contrast(&pair) > contrast(&h)) {
                    highest = Some(pair);
                }
            }
        }
    }
    let (lowest, highest) = (lowest?, highest?);
    let mut pairs = vec![lowest];
    if highest != lowest {
        pairs.push(highest);
    }
    Some(ColorPairs {
        pairs,
        halo: Vec::new(),
        opacity: known.opacity,
    })
}

/// Die Leuchtdichten hinter jedem Kandidaten aus dem zugeschnittenen Foto.
/// Das Foto liegt in CSS-Pixeln (`scale = 1 / devicePixelRatio`), sein Ursprung
/// ist die linke obere Ecke von `clip`; ein Kandidat ohne bestimmbare Probe
/// (außerhalb des Bilds, leer) fehlt im Ergebnis.
pub(super) fn sample_from_image(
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

/// Der Text jedes lesbaren Stylesheets der Seite, in Dokumentreihenfolge
/// (`document.styleSheets`). Ein fremdes Sheet ohne lesbare `cssRules` fehlt
/// -- wie in den früheren JavaScript-Regeln, die dieselbe Liste lasen.
const STYLESHEETS_JS: &str = include_str!("../js/stylesheets.js");

/// Holt und parst die Stylesheets der Seite für die geteilten Regeln über
/// Stylesheets (`a11y_rules::run_stylesheets`).
///
/// `Stylesheet::source` names the sheet for the reader. The positions in it
/// count in the text the browser wrote and are dropped from the evidence
/// (`wcag::shared::sheet_evidence`, #1419).
pub async fn fetch_stylesheets(page: &Page) -> Result<Vec<stylesheet_parse::Stylesheet>> {
    #[derive(serde::Deserialize)]
    struct Sheet {
        source: String,
        css: String,
    }
    let sheets: Vec<Sheet> = page
        .evaluate(STYLESHEETS_JS)
        .await
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("document.styleSheets nicht lesbar: {e}"),
        })?
        .into_value()
        .map_err(|e| AuditError::AXTreeExtractionFailed {
            reason: format!("document.styleSheets ohne Wert: {e}"),
        })?;
    Ok(sheets
        .into_iter()
        .map(|sheet| {
            let mut parsed = stylesheet_parse::parse_stylesheet(&sheet.css);
            parsed.source = Some(sheet.source);
            parsed
        })
        .collect())
}
