//! The PDF of the site profile (#1291): a short report of the
//! `output::profile::View`, built from the same renderreport components as the
//! audit reports. The texts are those of the view, so the PDF and the
//! terminal table cannot disagree.

use renderreport::components::advanced::KeyValueList;
use renderreport::components::text::TextBlock;
use renderreport::components::{AuditTable, TableColumn};
use renderreport::engine::ReportBuilder;
use renderreport::prelude::*;

use crate::output::profile::{Block, Row, Table, View};

use super::helpers::create_engine;
use super::sanitize::render_pdf_sanitized;

fn rows(rows: &[Row]) -> KeyValueList {
    rows.iter()
        .fold(KeyValueList::new(), |list, (label, value)| {
            list.add(label, value)
        })
}

fn block(builder: ReportBuilder, block: &Block) -> ReportBuilder {
    builder
        .add_component(Section::new(&block.heading).with_level(2))
        .add_component(rows(&block.rows))
}

/// A table; `widths` are the column widths in percent.
fn table(mut builder: ReportBuilder, table: &Table, widths: &[&str]) -> ReportBuilder {
    let mut t = AuditTable::new(
        table
            .columns
            .iter()
            .zip(widths)
            .map(|(name, width)| TableColumn::new(name).with_width(*width))
            .collect(),
    );
    for row in &table.rows {
        t = t.add_row(row.clone());
    }
    builder = builder.add_component(t);
    if let Some(more) = &table.more {
        builder = builder.add_component(TextBlock::new(more));
    }
    builder
}

/// Renders the PDF of `view`; `lang` is `en` or `de`.
pub(crate) fn generate_profile_pdf(view: &View, lang: &str) -> anyhow::Result<Vec<u8>> {
    let engine = create_engine();
    let mut builder = engine
        .report("site-profile")
        .metadata("date", chrono::Utc::now().format("%Y-%m-%d").to_string())
        .metadata("version", env!("CARGO_PKG_VERSION"))
        .metadata("author", "auditmysite")
        .metadata("lang", lang)
        .metadata("footer_prefix", "Profile:")
        .metadata("footer_link_url", "")
        .metadata(
            "footer_tagline",
            "A technical auditing platform by casoon.de",
        );

    // A top-level section is also the document title (PDF/UA) without a title page.
    builder = builder.add_component(Section::new(&view.title).with_level(1));
    builder = builder.add_component(rows(&view.run));
    builder = builder.add_component(Callout::info(&view.headline));

    builder = block(builder, &view.scope);
    if !view.sections.rows.is_empty() {
        builder = builder.add_component(Section::new(&view.sections_heading).with_level(2));
        builder = table(builder, &view.sections, &["56%", "16%", "28%"]);
    }
    builder = builder.add_component(Section::new(&view.sitemaps_heading).with_level(2));
    builder = table(builder, &view.sitemaps, &["50%", "34%", "16%"]);

    builder = block(builder, &view.sample);
    builder = builder.add_component(Section::new(&view.stack_heading).with_level(2));
    builder = builder.add_component(TextBlock::new(&view.classification));
    if let Some(t) = &view.technologies {
        builder = table(builder, t, &["24%", "18%", "10%", "12%", "36%"]);
    }
    if let Some(row) = &view.libraries {
        builder = builder.add_component(rows(std::slice::from_ref(row)));
    }

    builder = block(builder, &view.content);
    builder = block(builder, &view.media);
    if let Some(estimate) = &view.estimate {
        builder = builder.add_component(TextBlock::new(estimate));
    }

    builder = builder.add_component(Section::new(&view.limits_heading).with_level(2));
    for limit in &view.limits {
        builder = builder.add_component(TextBlock::new(format!("– {limit}")));
    }

    let mut request = builder.build();
    render_pdf_sanitized(&engine, &mut request)
}
