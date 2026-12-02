//! The site profile (#1291) as text: the one view both the terminal table and
//! the PDF render, and the JSON form. The data is `profile::SiteProfile`;
//! every text is a message of `locales/<lang>/profile.ftl`.

use fluent_bundle::FluentValue;

use crate::i18n::number::{decimal, integer};
use crate::i18n::{text, text_args};
use crate::profile::{Section, SiteProfile};

/// Sections and schema types listed before "and n more"; the JSON has all.
pub(crate) const LIST_SHOWN: usize = 25;
/// JSON-LD types named in the content row.
const SCHEMA_TYPES_SHOWN: usize = 10;

/// The profile as JSON (`docs/json-profile.schema.json`).
pub(crate) fn format_profile_json(profile: &SiteProfile) -> String {
    let mut json = serde_json::to_string_pretty(profile)
        .expect("a profile is plain data and always serializes");
    json.push('\n');
    json
}

/// A label and its value.
pub(crate) type Row = (String, String);

/// A headed block of rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Block {
    pub heading: String,
    pub rows: Vec<Row>,
}

/// A table: column headings and rows of the same width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// "and n more" when rows were left out.
    pub more: Option<String>,
}

/// What the table and the PDF show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct View {
    pub title: String,
    pub run: Vec<Row>,
    /// The size of the whole site from the sitemap, the headline figure.
    pub headline: String,
    pub scope: Block,
    pub sections_heading: String,
    pub sections: Table,
    pub sitemaps_heading: String,
    pub sitemaps: Table,
    pub sample: Block,
    pub stack_heading: String,
    pub classification: String,
    pub technologies: Option<Table>,
    pub libraries: Option<Row>,
    pub content: Block,
    pub media: Block,
    pub estimate: Option<String>,
    pub limits_heading: String,
    pub limits: Vec<String>,
}

fn n(value: usize, en: bool) -> String {
    integer(value as i64, en)
}

fn arg(value: impl Into<String>) -> FluentValue<'static> {
    FluentValue::from(value.into())
}

/// A count message: `$count` numeric for the plural, `$n` the grouped number.
fn counted(key: &str, count: usize, en: bool) -> String {
    text_args(
        key,
        &[
            ("count", FluentValue::from(count as i64)),
            ("n", arg(n(count, en))),
        ],
        en,
    )
}

/// Bytes in kB/MB/GB (powers of 1000), one decimal, in the notation of the language.
pub(crate) fn bytes(value: u64, en: bool) -> String {
    let v = value as f64;
    if value >= 1_000_000_000 {
        format!("{} GB", decimal(v / 1e9, 1, en))
    } else if value >= 1_000_000 {
        format!("{} MB", decimal(v / 1e6, 1, en))
    } else if value >= 1_000 {
        format!("{} kB", decimal(v / 1e3, 1, en))
    } else {
        format!("{value} B")
    }
}

fn confidence(level: &str, en: bool) -> String {
    text(&format!("profile-confidence-{level}"), en)
}

fn more(total: usize, shown: usize, en: bool) -> Option<String> {
    (total > shown).then(|| counted("profile-more", total - shown, en))
}

fn section_label(section: &Section, en: bool) -> String {
    match section.kind {
        "dated" => text("profile-section-dated", en),
        _ => format!("/{}/", section.key),
    }
}

fn file_name(url: &str) -> String {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(url)
        .to_string()
}

fn scope_block(p: &SiteProfile, en: bool) -> Block {
    let s = &p.scope;
    let mut rows = vec![(text("profile-scope-urls", en), n(s.urls, en))];
    if s.duplicates + s.invalid + s.outside_base > 0 {
        rows.push((
            text("profile-scope-not-counted", en),
            text_args(
                "profile-scope-not-counted-value",
                &[
                    ("duplicates", arg(n(s.duplicates, en))),
                    ("invalid", arg(n(s.invalid, en))),
                    ("outside", arg(n(s.outside_base, en))),
                    ("base", arg(s.base_path.clone())),
                ],
                en,
            ),
        ));
    }
    rows.push((
        text("profile-scope-languages", en),
        if s.languages.is_empty() {
            text("profile-none-detected", en)
        } else {
            s.languages
                .iter()
                .map(|(code, count)| format!("{code} {}", n(*count, en)))
                .collect::<Vec<_>>()
                .join(", ")
        },
    ));
    if s.dated_paths > 0 {
        rows.push((text("profile-scope-dated", en), n(s.dated_paths, en)));
    }
    rows.push((
        text("profile-scope-media", en),
        if s.images + s.videos == 0 && s.news == 0 {
            text("profile-scope-media-none", en)
        } else {
            text_args(
                "profile-scope-media-value",
                &[
                    ("images", arg(n(s.images as usize, en))),
                    ("with", arg(n(s.urls_with_images, en))),
                    ("videos", arg(n(s.videos as usize, en))),
                    ("news", arg(n(s.news, en))),
                ],
                en,
            )
        },
    ));
    let l = &s.lastmod;
    rows.push((
        text("profile-scope-lastmod", en),
        match (&l.newest, &l.oldest) {
            (Some(newest), Some(oldest)) => text_args(
                "profile-scope-lastmod-value",
                &[
                    ("newest", arg(newest.clone())),
                    ("oldest", arg(oldest.clone())),
                    ("dated", arg(n(l.dated, en))),
                    ("entries", arg(n(s.entries, en))),
                ],
                en,
            ),
            _ => text("profile-scope-lastmod-none", en),
        },
    ));
    if let (Some(d30), Some(d365)) = (l.last_30_days, l.last_365_days) {
        if l.dated > 0 {
            rows.push((
                text("profile-scope-recent", en),
                text_args(
                    "profile-scope-recent-value",
                    &[("d30", arg(n(d30, en))), ("d365", arg(n(d365, en)))],
                    en,
                ),
            ));
        }
    }
    if !l.per_year.is_empty() {
        rows.push((
            text("profile-scope-per-year", en),
            l.per_year
                .iter()
                .rev()
                .map(|(year, count)| format!("{year}: {}", n(*count, en)))
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    Block {
        heading: text("profile-scope", en),
        rows,
    }
}

fn sections_table(p: &SiteProfile, en: bool) -> Table {
    let s = &p.scope;
    let mut rows: Vec<Vec<String>> = s
        .sections
        .iter()
        .take(LIST_SHOWN)
        .map(|c| {
            vec![
                section_label(c, en),
                n(c.urls, en),
                c.newest.clone().unwrap_or_else(|| "-".to_string()),
            ]
        })
        .collect();
    if s.unclustered > 0 {
        rows.push(vec![
            text("profile-section-unclustered", en),
            n(s.unclustered, en),
            "-".to_string(),
        ]);
    }
    Table {
        columns: vec![
            text("profile-col-section", en),
            text("profile-col-urls", en),
            text("profile-col-newest", en),
        ],
        rows,
        more: more(s.sections.len(), LIST_SHOWN, en),
    }
}

fn sitemaps_table(p: &SiteProfile, en: bool) -> Table {
    let files = &p.scope.sitemaps;
    Table {
        columns: vec![
            text("profile-col-file", en),
            text("profile-col-kind", en),
            text("profile-col-urls", en),
        ],
        rows: files
            .iter()
            .take(LIST_SHOWN)
            .map(|f| {
                vec![
                    file_name(&f.url),
                    text(&format!("profile-sitemap-kind-{}", f.kind), en),
                    n(f.urls, en),
                ]
            })
            .collect(),
        more: more(files.len(), LIST_SHOWN, en),
    }
}

fn sample_block(p: &SiteProfile, en: bool) -> Block {
    let s = &p.sample;
    let mut rows = vec![
        (
            text("profile-sample-method", en),
            text(&format!("profile-sample-method-{}", s.method), en),
        ),
        (
            text("profile-sample-pages", en),
            text_args(
                "profile-sample-pages-value",
                &[
                    ("profiled", arg(n(s.profiled, en))),
                    ("selected", arg(n(s.pages.len(), en))),
                    ("requested", arg(n(s.requested, en))),
                ],
                en,
            ),
        ),
    ];
    for page in s.pages.iter().filter(|p| p.status == "failed") {
        rows.push((
            text("profile-sample-failed", en),
            format!(
                "{} ({})",
                page.url,
                page.error.as_deref().unwrap_or_default()
            ),
        ));
    }
    Block {
        heading: text("profile-sample", en),
        rows,
    }
}

fn classification_text(p: &SiteProfile, en: bool) -> String {
    let stack = &p.stack;
    if stack.pages == 0 {
        return text("profile-stack-no-sample", en);
    }
    match &stack.classification {
        Some(c) => {
            let tech = stack
                .technologies
                .iter()
                .find(|t| t.id == c.technology)
                .expect("the classification names a summarized technology");
            text_args(
                "profile-stack-classification",
                &[
                    ("kind", arg(text(&format!("profile-kind-{}", c.kind), en))),
                    ("name", arg(tech.name)),
                    ("confidence", arg(confidence(c.confidence, en))),
                    ("pages", arg(n(tech.pages, en))),
                    ("total", arg(n(stack.pages, en))),
                ],
                en,
            )
        }
        None => text("profile-stack-unclassified", en),
    }
}

fn technologies_table(p: &SiteProfile, en: bool) -> Option<Table> {
    let stack = &p.stack;
    (!stack.technologies.is_empty()).then(|| Table {
        columns: vec![
            text("profile-col-technology", en),
            text("profile-col-category", en),
            text("profile-col-pages", en),
            text("profile-col-confidence", en),
            text("profile-col-evidence", en),
        ],
        rows: stack
            .technologies
            .iter()
            .map(|t| {
                let name = if t.versions.is_empty() {
                    t.name.to_string()
                } else {
                    format!("{} {}", t.name, t.versions.join(", "))
                };
                vec![
                    name,
                    text(&format!("profile-category-{}", t.category), en),
                    format!("{}/{}", n(t.pages, en), n(stack.pages, en)),
                    confidence(t.confidence, en),
                    t.evidence.first().cloned().unwrap_or_default(),
                ]
            })
            .collect(),
        more: None,
    })
}

fn content_block(p: &SiteProfile, en: bool) -> Block {
    let blog = &p.content.blog;
    let signal = |s: &str| match s {
        "posts_sitemap" => counted(
            "profile-blog-signal-posts-sitemap",
            blog.posts_sitemap_urls,
            en,
        ),
        "dated_paths" => counted("profile-blog-signal-dated-paths", blog.dated_paths, en),
        "feed" => counted("profile-blog-signal-feed", blog.feed_pages, en),
        _ => counted("profile-blog-signal-article-schema", blog.article_pages, en),
    };
    let blog_value = match blog.confidence {
        None => text("profile-blog-none", en),
        Some(level) => text_args(
            &format!("profile-blog-{level}"),
            &[(
                "signals",
                arg(blog
                    .signals
                    .iter()
                    .map(|s| signal(s))
                    .collect::<Vec<_>>()
                    .join("; ")),
            )],
            en,
        ),
    };
    let types = &p.content.schema_types;
    let mut types_value = if types.is_empty() {
        text("profile-none-detected", en)
    } else {
        types
            .iter()
            .take(SCHEMA_TYPES_SHOWN)
            .map(|t| format!("{} ({})", t.schema_type, n(t.pages, en)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some(more) = more(types.len(), SCHEMA_TYPES_SHOWN, en) {
        types_value = format!("{types_value}; {more}");
    }
    Block {
        heading: text("profile-content", en),
        rows: vec![
            (text("profile-blog", en), blog_value),
            (text("profile-schema-types", en), types_value),
        ],
    }
}

fn media_block(p: &SiteProfile, en: bool) -> Block {
    let m = &p.media;
    let mut rows = Vec::new();
    if let Some(per_page) = m.images_per_page {
        rows.push((
            text("profile-media-images", en),
            text_args(
                "profile-media-images-value",
                &[
                    ("images", arg(decimal(per_page, 1, en))),
                    ("pages", arg(n(m.pages, en))),
                ],
                en,
            ),
        ));
    }
    if let Some(chars) = m.text_chars_per_page {
        rows.push((
            text("profile-media-text", en),
            text_args(
                "profile-media-text-value",
                &[("chars", arg(integer(chars as i64, en)))],
                en,
            ),
        ));
    }
    rows.push((
        text("profile-media-share", en),
        match m.image_share_percent {
            Some(pct) => text_args(
                "profile-media-share-value",
                &[
                    ("percent", arg(decimal(pct, 1, en))),
                    ("images", arg(bytes(m.image_bytes, en))),
                    ("total", arg(bytes(m.total_bytes, en))),
                    ("pages", arg(n(m.byte_pages, en))),
                ],
                en,
            ),
            None => text("profile-media-share-none", en),
        },
    ));
    if m.lazy_images_not_loaded > 0 {
        rows.push((
            text("profile-media-lazy", en),
            counted(
                "profile-media-lazy-value",
                m.lazy_images_not_loaded as usize,
                en,
            ),
        ));
    }
    if let Some(per_url) = m.sitemap_images_per_url.filter(|v| *v > 0.0) {
        rows.push((
            text("profile-media-sitemap-images", en),
            decimal(per_url, 1, en),
        ));
    }
    Block {
        heading: text("profile-media", en),
        rows,
    }
}

/// Builds the view of `profile` in the language `en` (English) or German.
pub(crate) fn view(profile: &SiteProfile, en: bool) -> View {
    let s = &profile.scope;
    let host = s.host.clone().unwrap_or_else(|| profile.url.clone());
    let headline = [
        counted("profile-headline-urls", s.urls, en),
        counted("profile-headline-sections", s.sections.len(), en),
        counted("profile-headline-sitemaps", s.sitemaps.len(), en),
    ]
    .join(", ");
    View {
        title: text_args("profile-title", &[("host", arg(host))], en),
        run: vec![
            (text("profile-run-url", en), profile.url.clone()),
            (text("profile-run-sitemap", en), profile.sitemap.clone()),
            (text("profile-run-date", en), profile.date.clone()),
            (
                text("profile-run-tool", en),
                format!("auditmysite {}", profile.tool_version),
            ),
        ],
        headline,
        scope: scope_block(profile, en),
        sections_heading: text("profile-sections", en),
        sections: sections_table(profile, en),
        sitemaps_heading: text("profile-sitemaps", en),
        sitemaps: sitemaps_table(profile, en),
        sample: sample_block(profile, en),
        stack_heading: text("profile-stack", en),
        classification: classification_text(profile, en),
        technologies: technologies_table(profile, en),
        libraries: (!profile.stack.libraries.is_empty()).then(|| {
            (
                text("profile-libraries", en),
                profile
                    .stack
                    .libraries
                    .iter()
                    .map(|l| format!("{} ({})", l.name, n(l.pages, en)))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        }),
        content: content_block(profile, en),
        media: media_block(profile, en),
        estimate: profile.estimate.as_ref().map(|e| {
            text_args(
                "profile-estimate",
                &[
                    ("total", arg(bytes(e.total_bytes, en))),
                    ("urls", arg(n(e.urls, en))),
                    ("average", arg(bytes(e.average_page_bytes, en))),
                    ("pages", arg(n(e.basis_pages, en))),
                ],
                en,
            )
        }),
        limits_heading: text("profile-limits", en),
        limits: (1..=5)
            .map(|i| text(&format!("profile-limit-{i}"), en))
            .collect(),
    }
}

fn pad(text: &str, width: usize) -> String {
    let len = text.chars().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(len)))
}

fn render_rows(out: &mut String, rows: &[Row]) {
    let width = rows
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(0);
    for (label, value) in rows {
        out.push_str(&format!("  {}  {value}\n", pad(label, width)));
    }
}

fn render_table_block(out: &mut String, table: &Table) {
    let cols = table.columns.len();
    let widths: Vec<usize> = (0..cols)
        .map(|i| {
            table
                .rows
                .iter()
                .map(|r| r[i].chars().count())
                .chain([table.columns[i].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: &[String]| {
        let parts: Vec<String> = cells.iter().zip(&widths).map(|(c, w)| pad(c, *w)).collect();
        format!("  {}\n", parts.join("  ").trim_end())
    };
    out.push_str(&line(&table.columns));
    for row in &table.rows {
        out.push_str(&line(row));
    }
    if let Some(more) = &table.more {
        out.push_str(&format!("  {more}\n"));
    }
}

fn heading(out: &mut String, title: &str) {
    out.push_str(&format!("\n{title}\n"));
}

/// The view as terminal text.
pub(crate) fn render_table(view: &View) -> String {
    let mut out = format!("{}\n", view.title);
    render_rows(&mut out, &view.run);
    out.push_str(&format!("\n{}\n", view.headline));
    heading(&mut out, &view.scope.heading);
    render_rows(&mut out, &view.scope.rows);
    if !view.sections.rows.is_empty() {
        heading(&mut out, &view.sections_heading);
        render_table_block(&mut out, &view.sections);
    }
    heading(&mut out, &view.sitemaps_heading);
    render_table_block(&mut out, &view.sitemaps);
    heading(&mut out, &view.sample.heading);
    render_rows(&mut out, &view.sample.rows);
    heading(&mut out, &view.stack_heading);
    out.push_str(&format!("  {}\n", view.classification));
    if let Some(table) = &view.technologies {
        render_table_block(&mut out, table);
    }
    if let Some(row) = &view.libraries {
        render_rows(&mut out, std::slice::from_ref(row));
    }
    heading(&mut out, &view.content.heading);
    render_rows(&mut out, &view.content.rows);
    heading(&mut out, &view.media.heading);
    render_rows(&mut out, &view.media.rows);
    if let Some(estimate) = &view.estimate {
        out.push_str(&format!("  {estimate}\n"));
    }
    heading(&mut out, &view.limits_heading);
    for limit in &view.limits {
        out.push_str(&format!("  - {limit}\n"));
    }
    out
}
