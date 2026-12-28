//! Der `DOMSnapshot` als [`LayoutStyles`]: berechnete Stile und Geometrie je
//! Backend-Node-ID, der aufgelöste Hintergrund, die Farbpaare, optisch
//! Verborgenes und die Leerraum-Textknoten, die `DOM.getDocument` auslässt.

use std::collections::{HashMap, HashSet};

use a11y_dom::{Color, ColorPairs, ComputedStyle, Layout, Rect};
use chromiumoxide::cdp::browser_protocol::dom_snapshot::{CaptureSnapshotReturns, Rectangle};

use super::{ELEMENT_NODE, TEXT_NODE};
use crate::accessibility::probes::Probes;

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
    pub(super) by_backend: HashMap<i64, LayoutStyle>,
    /// Knoten, deren vorheriges Geschwister ein reiner Leerraum-Textknoten ist.
    pub(super) whitespace_before: HashSet<i64>,
    /// Knoten, deren letztes Kind ein reiner Leerraum-Textknoten ist.
    pub(super) whitespace_last: HashSet<i64>,
    /// Backend-IDs der überdeckten Textelemente aus [`OBSCURED_JS`]; `None`,
    /// wenn der Durchgang nicht lief oder scheiterte.
    pub(super) obscured: Option<HashSet<i64>>,
    /// Backend-IDs der Elemente mit einer laufenden endlichen Animation aus
    /// [`ANIMATING_JS`]; `None`, wenn der Durchgang nicht lief oder scheiterte.
    pub(super) animating: Option<HashSet<i64>>,
    /// Paint order from [`TOP_NODES_JS`]: per candidate element (backend id) the
    /// backend ids topmost at its sample points; `None` when the pass did not
    /// run or failed (then `visual/fixed-obscures-content` is not run).
    pub(super) top_hits: Option<HashMap<i64, Vec<i64>>>,
    /// Abgetastete Leuchtdichten hinter dem Text, je Backend-ID, aus
    /// [`sample_backdrops`]. Fehlt ein Eintrag, ist nichts abgetastet.
    pub(super) backdrops: HashMap<i64, Vec<f64>>,
    /// Messungen an der laufenden Seite (`probes.rs`): Rahmen, Drehung der
    /// Wurzel, Einfügen, Fokus, Textabstand. Leer, wo der Lauf sie nicht
    /// angefordert hat -- dann sind die Regeln darauf `CapabilityMissing`.
    pub(super) probes: Probes,
}

/// Elements whose own shadow tree the browser builds (input controls, media
/// bars, the popup of a `select`): the DOM capture does not list its nodes,
/// the AX tree does.
pub(super) const BROWSER_SHADOW_HOSTS: &[&str] = &[
    "input", "textarea", "select", "video", "audio", "meter", "progress", "img", "object", "embed",
];

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LayoutStyle {
    pub(super) style: ComputedStyle,
    /// Der Rahmen des Layout-Objekts; `None` ohne Layout-Objekt.
    pub(super) bounds: Option<Rect>,
    /// Siehe [`Rendering::scroll_overflow_px`]; `None` ohne Layout-Objekt.
    pub(super) scroll_overflow_px: Option<f32>,
    /// Siehe [`Rendering::visually_hidden`]; `None` ohne Layout-Objekt.
    pub(super) visually_hidden: Option<bool>,
    /// Ob das Element selbst nicht leeren Text trägt — nur daran misst der
    /// Durchgang für [`Layout::obscured`](a11y_dom::Layout::obscured).
    pub(super) own_text: bool,
    /// Ob das Element im Hauptdokument liegt — nur dort laufen die
    /// Skriptdurchgänge (`obscured`, `animating`).
    pub(super) main_document: bool,
    /// Die Layout-Angaben aus dem Snapshot, ohne `obscured`; `None` ohne
    /// Layout-Objekt.
    pub(super) layout: Option<Layout>,
    /// Siehe [`Rendering::finite_animation_s`]; aus [`finite_animation_s`],
    /// `None` ohne Layout-Objekt.
    pub(super) finite_animation_s: Option<f64>,
    /// Siehe [`Rendering::color_pairs`]; aus [`color_pairs`].
    pub(super) color_pairs: Option<ColorPairs>,
    /// The boxes of the element's own text, where the pixels behind it say
    /// which part of a gradient it lies on (`narrow_pairs`). Empty when a
    /// background is clipped to the text: it paints the glyphs, so the
    /// screenshot without the text ink still shows them.
    pub(super) text_boxes: Vec<Rect>,
    /// `position: fixed` oder `sticky` (für `visual_boxes`).
    pub(super) fixed_or_sticky: bool,
    /// `overflow-x` oder `-y` ist `hidden`, `clip` — nicht `auto`/`scroll`
    /// (für `visual_boxes`).
    pub(super) overflow_clips: bool,
}

/// Die berechneten Werte, die der `DOMSnapshot` je Layout-Objekt liefert.
pub(super) const SNAPSHOT_STYLES: &[&str] = &[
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
    "fill",
    "background-clip",
];

/// Die Werte eines Layout-Objekts in der Reihenfolge von [`SNAPSHOT_STYLES`].
pub(super) struct SnapshotValues(pub(super) Vec<Option<String>>);

impl SnapshotValues {
    fn get(&self, property: &str) -> Option<&str> {
        let i = SNAPSHOT_STYLES.iter().position(|p| *p == property)?;
        self.0.get(i)?.as_deref()
    }

    /// Makes `fill` the text paint of an SVG text element: the colour the
    /// glyphs are drawn with, replacing `color`, which SVG text ignores. A
    /// `fill` that is no plain colour (`none`, a `url(#gradient)` paint
    /// server) leaves the paint undetermined, not guessed.
    fn paint_with_fill(&mut self) {
        let (Some(at), Some(fill)) = (
            SNAPSHOT_STYLES
                .iter()
                .position(|p| *p == "-webkit-text-fill-color"),
            self.get("fill").map(str::to_string),
        ) else {
            return;
        };
        let plain = parse_color(&fill).is_some();
        self.0[at] = Some(if plain {
            fill
        } else {
            "rgba(0, 0, 0, 0)".to_string()
        });
    }
}

/// The text content elements of SVG, which the snapshot names in lower case
/// (HTML elements come upper case).
fn is_svg_text(name: &str) -> bool {
    matches!(name, "text" | "tspan" | "textPath")
}

/// SVG elements that paint a surface of their own.
fn is_svg_shape(name: &str) -> bool {
    matches!(
        name,
        "rect" | "circle" | "ellipse" | "path" | "polygon" | "polyline" | "image" | "use"
    )
}

/// Per node: whether it is SVG text with a filled SVG shape behind it. Shapes
/// paint in document order, so a shape earlier in the same outermost `svg`
/// whose box overlaps the text lies behind it. The CSS box chain (the card
/// around the `svg`) is then not the backdrop: the text is neither measured
/// against it nor against a gradient or opacity layer built from it: its
/// contrast is undetermined (a review hint, never a pass or a failure), the
/// same semantics as barrierlab's static cascade. Shapes without a paint (`fill: none`, a fully transparent
/// colour), invisible shapes and shapes without a layout box do not count;
/// stroke-only shapes are no surface.
fn svg_text_over_shapes(
    values: &[Option<SnapshotValues>],
    bounds: &[Option<Rect>],
    parents: &[i64],
    names: &[&str],
) -> Vec<bool> {
    let n = parents.len();
    let mut result = vec![false; n];
    // The outermost `svg` of each node, and the painted shapes seen so far per
    // such root, in document order.
    let mut root: Vec<Option<usize>> = vec![None; n];
    let mut shapes: HashMap<usize, Vec<Rect>> = HashMap::new();
    for i in 0..n {
        let inherited = usize::try_from(parents[i])
            .ok()
            .filter(|p| *p < i)
            .and_then(|p| root[p]);
        root[i] = inherited.or((names[i] == "svg").then_some(i));
        let (Some(svg), Some(v), Some(b)) = (root[i], &values[i], bounds[i]) else {
            continue;
        };
        if b.is_empty() {
            continue;
        }
        if is_svg_text(names[i]) {
            result[i] = shapes
                .get(&svg)
                .is_some_and(|list| list.iter().any(|s| overlaps(*s, b)));
        } else if is_svg_shape(names[i])
            && v.get("visibility") != Some("hidden")
            && v.get("opacity")
                .and_then(|o| o.trim().parse::<f32>().ok())
                .is_none_or(|o| o > 0.0)
            && (names[i] == "image"
                || match v.get("fill") {
                    None | Some("none") => false,
                    Some(fill) => parse_color(fill).is_none_or(|c| c.a > 0),
                })
        {
            shapes.entry(svg).or_default().push(b);
        }
    }
    result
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
pub(super) fn parse_color(css: &str) -> Option<Color> {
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

/// Whether an element's background is clipped to its text
/// (`background-clip: text`): then it fills the glyphs and is no surface
/// behind them (#1420).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextClip {
    No,
    All,
    /// Some layers on the text, some on the box: both lie behind the glyphs.
    Mixed,
}

fn text_clip(values: &SnapshotValues) -> TextClip {
    let clips = values.get("background-clip").unwrap_or_default();
    let on_text = clips.split(',').filter(|c| c.trim() == "text").count();
    if on_text == 0 {
        TextClip::No
    } else if on_text == clips.split(',').count() {
        TextClip::All
    } else {
        TextClip::Mixed
    }
}

/// Whether `i` or an ancestor has a background clipped to the text.
fn fills_text(i: usize, values: &[Option<SnapshotValues>], parents: &[i64]) -> bool {
    let up = |k: &usize| parents.get(*k).and_then(|p| usize::try_from(*p).ok());
    std::iter::successors(Some(i), up).any(|k| {
        values[k]
            .as_ref()
            .is_some_and(|v| text_clip(v) != TextClip::No)
    })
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
        Some(v) if text_clip(v) == TextClip::All => below,
        Some(v) if text_clip(v) == TextClip::Mixed => None,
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
///
/// A background clipped to the text (`background-clip: text`) is no layer
/// behind it. Where the text itself is transparent, it is the colour of the
/// glyphs: each stop of the gradient and each middle between two stops is
/// paired with what lies behind (#1420), as `style-cascade` does.
pub(super) fn color_pairs(
    i: usize,
    values: &[Option<SnapshotValues>],
    text: Option<&SnapshotValues>,
    parents: &[i64],
) -> Option<ColorPairs> {
    let undetermined = Some(ColorPairs::default());
    let paint = text
        .and_then(|t| t.get("-webkit-text-fill-color").or_else(|| t.get("color")))
        .and_then(parse_color);
    // A translucent text lets the fill through, a transparent one is the fill.
    let shows_fill = paint.is_some_and(|c| c.a < 255);
    let mut layers: Vec<style_cascade::PaintLayer> = Vec::new();
    // The one element whose background fills the text.
    let mut filling: Option<&SnapshotValues> = None;
    // Whether the text from `i` outwards is still part of the same line flow:
    // only that text takes the fill of an ancestor.
    let mut in_line = true;
    let mut at = Some(i);
    while let Some(k) = at {
        if let Some(v) = &values[k] {
            let opacity = v
                .get("opacity")
                .and_then(|o| o.trim().parse::<f64>().ok())
                .map_or(1.0, |o| o.clamp(0.0, 1.0));
            match text_clip(v) {
                TextClip::Mixed => return undetermined,
                TextClip::All => {
                    let painted_between = layers.iter().any(|l| {
                        l.gradient.is_some() || l.background_color.is_some_and(|c| c.a > 0)
                    });
                    if shows_fill && (filling.is_some() || !in_line || painted_between) {
                        return undetermined;
                    }
                    filling = Some(v);
                    layers.push(style_cascade::PaintLayer {
                        background_color: None,
                        gradient: None,
                        opacity,
                    });
                }
                TextClip::No => {
                    let gradient = match v.get("background-image") {
                        Some(img) if img != "none" => {
                            match style_cascade::gradient_stops(img, false) {
                                Some(stops) => Some(stops),
                                // The sample of the pixels would show the
                                // filled glyphs, not what lies behind them.
                                None if filling.is_some() && !layers.iter().any(is_opaque) => {
                                    return undetermined
                                }
                                None => return None,
                            }
                        }
                        _ => None,
                    };
                    layers.push(style_cascade::PaintLayer {
                        background_color: v.get("background-color").and_then(parse_color),
                        gradient,
                        opacity,
                    });
                }
            }
            in_line &= v.get("display") == Some("inline") && v.get("position") == Some("static");
        }
        at = parents.get(k).and_then(|p| usize::try_from(*p).ok());
    }
    let color = text.and_then(painted_color);
    let halo = match (text.and_then(|t| t.get("text-shadow")), color) {
        (None, _) => Some(Vec::new()),
        (Some(shadow), Some(c)) => style_cascade::shadow_colors(shadow, c, false),
        (Some(shadow), None) => (shadow.trim() == "none").then(Vec::new),
    };
    let Some(filling) = filling.filter(|_| shows_fill) else {
        return style_cascade::compose_color_pairs(color, &layers, Some(WHITE), halo);
    };
    let fill = paint.filter(|c| c.a == 0).and_then(|_| text_fill(filling));
    let Some(fill) = fill else {
        return undetermined;
    };
    let mut all = ColorPairs::default();
    for color in fill {
        let composed =
            style_cascade::compose_color_pairs(Some(color), &layers, Some(WHITE), halo.clone());
        match composed {
            Some(p) if p.pairs.is_empty() => return undetermined,
            Some(p) => {
                all.pairs.extend(p.pairs);
                all.halo = p.halo;
                all.opacity = p.opacity;
            }
            // Plain colours behind the text.
            None => {
                let ground = layers
                    .iter()
                    .rev()
                    .filter_map(|l| l.background_color)
                    .fold(WHITE, |below, c| composite(c, below));
                all.pairs.push((color, ground));
            }
        }
    }
    Some(all)
}

fn is_opaque(layer: &style_cascade::PaintLayer) -> bool {
    layer.background_color.is_some_and(|c| c.a == 255)
}

/// The colours of glyphs filled by the background of `values`: every stop of
/// its gradient and the middles between them, or its plain colour. `None` for
/// an image or a colour that lets something through.
fn text_fill(values: &SnapshotValues) -> Option<Vec<Color>> {
    let stops = match values.get("background-image") {
        Some(img) if img != "none" => style_cascade::gradient_stops(img, false)?,
        _ => vec![values.get("background-color").and_then(parse_color)?],
    };
    if stops.iter().any(|c| c.a != 255) {
        return None;
    }
    let middle = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
    let middles = stops.windows(2).map(|w| Color {
        r: middle(w[0].r, w[1].r),
        g: middle(w[0].g, w[1].g),
        b: middle(w[0].b, w[1].b),
        a: 255,
    });
    Some(stops.iter().copied().chain(middles).collect())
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
/// absolut, fest oder klebend (`sticky`) positioniert ist, sie also
/// übereinanderliegen können (#1304: der klebende Kopfbereich über der dunklen,
/// ebenfalls klebenden Bühne):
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
pub(super) struct Overlap<'s> {
    values: &'s [Option<SnapshotValues>],
    bounds: &'s [Option<Rect>],
    parents: &'s [i64],
    children: Vec<Vec<usize>>,
    /// Je Knoten, ob er absolut, fest oder klebend positioniert ist.
    lifted: Vec<bool>,
    /// Je Knoten, ob er sichtbar ist und etwas malt, er selbst oder darunter.
    paints: Vec<bool>,
}

impl<'s> Overlap<'s> {
    pub(super) fn new(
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
                values[i].as_ref().is_some_and(|v| {
                    matches!(v.get("position"), Some("absolute" | "fixed" | "sticky"))
                })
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
    pub(super) fn covers(&self, i: usize) -> bool {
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
pub(super) fn clip_rect_is_empty(clip: &str) -> bool {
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
pub(super) fn clip_path_hides(clip_path: &str) -> bool {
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
pub(super) fn scroll_overflow(
    values: &SnapshotValues,
    scroll: Option<Rect>,
    client: Option<Rect>,
) -> f32 {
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

/// Die laufenden Animationen des Elements als (Dauer eines Durchgangs in
/// Sekunden, `animation-iteration-count`): Name nicht `none`, Dauer über 0
/// und nicht `paused`. Die Listen der `animation-*`-Werte gehören paarweise
/// zusammen; eine kürzere wiederholt sich wie in CSS.
fn running_animations(values: &SnapshotValues) -> Vec<(f64, String)> {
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
    names
        .iter()
        .enumerate()
        .filter(|(i, name)| !name.is_empty() && *name != "none" && at(&states, *i) != "paused")
        .filter_map(|(i, _)| {
            let duration = parse_seconds(&at(&durations, i)).filter(|d| *d > 0.0)?;
            Some((f64::from(duration), at(&counts, i)))
        })
        .collect()
}

/// Ob auf dem Element eine Animation endlos läuft.
fn runs_infinite_animation(values: &SnapshotValues) -> bool {
    running_animations(values)
        .iter()
        .any(|(_, count)| count == "infinite")
}

/// Die Gesamtdauer der längsten endlichen Animation des Elements in Sekunden:
/// Dauer mal Wiederholungen, 0 ohne eine. Aus den berechneten Werten statt aus
/// `document.getAnimations()`: Dort fehlt eine Animation, die bei der Messung
/// schon zu Ende ist.
fn finite_animation_s(values: &SnapshotValues) -> f64 {
    running_animations(values)
        .iter()
        .filter_map(|(duration, count)| Some(duration * count.parse::<f64>().ok()?))
        .fold(0.0, f64::max)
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
                        let mut values = SnapshotValues(
                            values
                                .inner()
                                .iter()
                                .map(|v| string(*v.inner()).cloned())
                                .collect(),
                        );
                        // SVG text is painted with `fill`, not `color` (#1305). A
                        // text node carries the values of its parent element.
                        let owner = if types.get(node_index) == Some(&ELEMENT_NODE) {
                            Some(node_index)
                        } else {
                            parents
                                .get(node_index)
                                .and_then(|p| usize::try_from(*p).ok())
                        };
                        let owner_name = owner.and_then(|o| {
                            nodes
                                .node_name
                                .as_ref()
                                .and_then(|n| n.get(o))
                                .and_then(|v| string(*v.inner()))
                        });
                        if owner_name.is_some_and(|n| is_svg_text(n)) {
                            values.paint_with_fill();
                        }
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
            let mut text_boxes: Vec<Vec<Rect>> = vec![Vec::new(); backend.len()];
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
                    text_boxes[parent].extend(bounds[i]);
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
            let over_shapes = svg_text_over_shapes(&element_values, &bounds, parents, &names);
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
                let background = backdrop(i, &element_values, parents, &mut memo)
                    .filter(|_| !overlap.covers(i) && !over_shapes[i]);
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
                let pairs = if over_shapes[i] {
                    // Needed, but not determinable: the shape behind the text
                    // is unknown (empty pairs, as in barrierlab's cascade).
                    Some(ColorPairs::default())
                } else if overlap.covers(i) {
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
                        finite_animation_s: element_values[i].as_ref().map(finite_animation_s),
                        color_pairs: pairs,
                        text_boxes: if fills_text(i, &element_values, parents) {
                            Vec::new()
                        } else {
                            std::mem::take(&mut text_boxes[i])
                        },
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
