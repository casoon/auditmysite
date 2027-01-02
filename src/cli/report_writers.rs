//! Report output dispatchers.
//!
//! Converts AuditReport / BatchReport into the format the user requested and
//! writes to a file or stdout. Extracted from main.rs.

use std::collections::HashMap;
use std::path::PathBuf;

use colored::Colorize;

use auditmysite::annotations::{AnnotationFile, Resolved};
use auditmysite::audit::{normalize_checked, validate_batch};
use auditmysite::cli::{Args, OutputFormat};
use auditmysite::error::{AuditError, Result};
#[cfg(feature = "pdf")]
use auditmysite::output::report_model::ReportConfig;
use auditmysite::output::technician;
use auditmysite::output::{
    export_snapshot_yaml, export_sr_audit, format_ai_json_with_annotations, format_csv,
    format_gitlab_code_quality, format_sarif, format_summary, UnifiedReport,
};
#[cfg(feature = "pdf")]
use auditmysite::output::{
    generate_batch_pdf_with_annotations, generate_batch_typ_with_annotations,
    generate_pdf_with_annotations, generate_typ_with_annotations,
};

#[cfg(feature = "pdf")]
use crate::output_paths::default_batch_pdf_output_path;
#[cfg(feature = "pdf")]
use crate::output_paths::output_bytes;
use crate::output_paths::{
    default_screen_reader_json_output_path, default_single_json_output_path,
    default_single_pdf_output_path, output_text, per_page_output_directory, per_page_output_path,
    PageSubjects,
};
#[cfg(feature = "pdf")]
use crate::output_paths::{extra_level_pdf_path, pdf_levels};

/// Formats that show annotations; for the others the option is reported as
/// unused rather than silently ignored.
fn warn_annotations_unused(args: &Args, format: OutputFormat) {
    if args.annotations.is_some()
        && !args.quiet
        && !matches!(
            format,
            OutputFormat::Json | OutputFormat::Pdf | OutputFormat::Ai
        )
    {
        eprintln!(
            "{} --annotations has no effect with -f {format} (shown in json, pdf and ai only)",
            "Warning:".yellow().bold(),
        );
    }
}

/// `--also-report-level` renders further PDF levels of a single-page report;
/// elsewhere it is reported as unused rather than silently ignored (#1260).
fn warn_also_report_level_unused(args: &Args, applies: bool) {
    if !args.also_report_level.is_empty() && !applies && !args.quiet {
        eprintln!(
            "{} --also-report-level has no effect here (it renders further levels of a \
             single-page PDF report: use -f pdf with one URL or --per-page-reports)",
            "Warning:".yellow().bold(),
        );
    }
}

/// `--also-json` writes next to a file; on stdout only a PDF run, which
/// writes its own files, honours it (#1378).
fn also_json_unused(args: &Args) -> bool {
    args.also_json && args.output.is_none() && args.effective_format() != OutputFormat::Pdf
}

fn warn_also_json_unused(args: &Args) {
    if also_json_unused(args) && !args.quiet {
        eprintln!(
            "{} --also-json has no effect without -o (it writes a .json file next to the output)",
            "Warning:".yellow().bold(),
        );
    }
}

/// The `--also-json` file of a non-PDF, non-JSON run; the PDF arms write
/// theirs themselves.
fn also_json_sidecar_path(args: &Args) -> Option<PathBuf> {
    let output = args.output.as_deref()?;
    let applies = args.also_json
        && !matches!(
            args.effective_format(),
            OutputFormat::Json | OutputFormat::Pdf
        );
    applies.then(|| default_single_json_output_path(output))
}

fn single_report_json(
    report: &auditmysite::AuditReport,
    normalized: &auditmysite::audit::AuditContext<'_>,
    annotations: Option<&Resolved>,
) -> Result<String> {
    let mut unified = UnifiedReport::single(normalized, report);
    if let Some(resolved) = annotations {
        unified = unified.with_annotations(resolved);
    }
    unified.to_json(true)
}

fn load_annotation_file(args: &Args) -> Result<Option<AnnotationFile>> {
    args.annotations
        .as_deref()
        .map(AnnotationFile::load)
        .transpose()
        .map_err(|e| AuditError::ConfigError(e.to_string()))
}

pub(crate) fn output_single_report(report: &auditmysite::AuditReport, args: &Args) -> Result<()> {
    let normalized = normalize_checked(report)?;
    warn_annotations_unused(args, args.effective_format());
    warn_also_report_level_unused(args, args.effective_format() == OutputFormat::Pdf);
    warn_also_json_unused(args);
    let annotations =
        load_annotation_file(args)?.map(|file| file.resolve_normalized(&[&normalized.normalized]));
    output_single_report_with(report, &normalized, args, annotations.as_ref())
}

/// `annotations` is already matched (a per-page batch report receives its own
/// slice of the run's matches); `args.annotations` is not read here.
fn output_single_report_with(
    report: &auditmysite::AuditReport,
    normalized: &auditmysite::audit::AuditContext<'_>,
    args: &Args,
    annotations: Option<&Resolved>,
) -> Result<()> {
    let single_json = || single_report_json(report, normalized, annotations);
    match args.effective_format() {
        OutputFormat::Json => {
            let output = single_json()?;
            output_text(&output, &args.output, "JSON", args.quiet)?;
            if let Some(ref snap_path) = args.dev.export_snapshot {
                export_snapshot_yaml(report, snap_path).map_err(|e| AuditError::OutputError {
                    reason: format!("snapshot export failed: {e}"),
                })?;
                if !args.quiet {
                    eprintln!("Snapshot YAML written to {}", snap_path.display());
                }
            }
        }
        OutputFormat::Table => {
            let output = auditmysite::output::terminal::render_single_report(
                report,
                &auditmysite::output::terminal::TerminalOptions::from(args),
            )?;
            output_text(&output, &args.output, "Table", args.quiet)?;
        }
        OutputFormat::Pdf => {
            #[cfg(feature = "pdf")]
            {
                if !args.quiet {
                    println!(
                        "{}",
                        auditmysite::output::terminal::render_single_report_for(
                            report,
                            &auditmysite::output::terminal::TerminalOptions::from(args),
                            false
                        )?
                    );
                }
                let path = args.output.clone().unwrap_or_else(|| {
                    default_single_pdf_output_path(report.url.as_str(), args.report_level)
                });
                let auto_json_path = if args.also_json || args.output.is_none() {
                    Some(default_single_json_output_path(&path))
                } else {
                    None
                };
                let levels = pdf_levels(args);
                let config_for = |level| ReportConfig {
                    level,
                    logo_path: args.logo.clone(),
                    locale: args.lang.clone(),
                    annex: args.annex,
                };
                // Every level is rendered from this one report: one audit,
                // one lab measurement, the same scores in every PDF (#1260).
                for (level, level_path) in levels.iter().map(|&level| {
                    let level_path = if level == args.report_level {
                        path.clone()
                    } else {
                        extra_level_pdf_path(
                            args.output.as_deref(),
                            report.url.as_str(),
                            args.report_level,
                            level,
                        )
                    };
                    (level, level_path)
                }) {
                    let level_config = config_for(level);
                    let pdf_bytes =
                        generate_pdf_with_annotations(report, &level_config, annotations).map_err(
                            |e| AuditError::ReportGenerationFailed {
                                reason: e.to_string(),
                            },
                        )?;
                    if level == args.report_level {
                        if let Some(json_path) = auto_json_path.as_ref() {
                            let json_output = single_json()?;
                            output_text(
                                &json_output,
                                &Some(json_path.clone()),
                                "JSON",
                                args.quiet,
                            )?;
                        }
                    }
                    output_bytes(&pdf_bytes, &level_path, "PDF", args.quiet)?;
                    if args.dev.debug_typ {
                        let typ = generate_typ_with_annotations(report, &level_config, annotations)
                            .map_err(|e| AuditError::ReportGenerationFailed {
                                reason: e.to_string(),
                            })?;
                        let typ_path = level_path.with_extension("typ");
                        output_text(&typ, &Some(typ_path), "Typst source", args.quiet)?;
                    }
                }
                if let Some(ref snap_path) = args.dev.export_snapshot {
                    export_snapshot_yaml(report, snap_path).map_err(|e| {
                        AuditError::OutputError {
                            reason: format!("snapshot export failed: {e}"),
                        }
                    })?;
                    if !args.quiet {
                        println!("Snapshot YAML written to {}", snap_path.display());
                    }
                }
            }
            #[cfg(not(feature = "pdf"))]
            {
                return Err(AuditError::ConfigError(
                    "PDF output requires the 'pdf' feature. Rebuild with: cargo build --features pdf".to_string(),
                ));
            }
        }
        OutputFormat::Ai => {
            let output = format_ai_json_with_annotations(report, annotations)?;
            output_text(&output, &args.output, "AI JSON", args.quiet)?;
        }
        OutputFormat::Summary => {
            let output =
                format_summary(&normalized.normalized).map_err(|e| AuditError::OutputError {
                    reason: e.to_string(),
                })?;
            output_text(&output, &args.output, "summary JSON", args.quiet)?;
        }
        OutputFormat::Sarif => {
            let output =
                format_sarif(&[&normalized.normalized]).map_err(|e| AuditError::OutputError {
                    reason: e.to_string(),
                })?;
            output_text(&output, &args.output, "SARIF", args.quiet)?;
        }
        OutputFormat::Csv => {
            let output =
                format_csv(&[&normalized.normalized]).map_err(|e| AuditError::OutputError {
                    reason: e.to_string(),
                })?;
            output_text(&output, &args.output, "CSV", args.quiet)?;
        }
        OutputFormat::Gitlab => {
            let output = format_gitlab_code_quality(&[&normalized.normalized]).map_err(|e| {
                AuditError::OutputError {
                    reason: e.to_string(),
                }
            })?;
            output_text(&output, &args.output, "GitLab Code Quality", args.quiet)?;
        }
    }
    if let Some(json_path) = also_json_sidecar_path(args) {
        output_text(&single_json()?, &Some(json_path), "JSON", args.quiet)?;
    }
    output_screen_reader_sidecar(report, args)?;
    Ok(())
}

pub(crate) fn output_screen_reader_sidecar(
    report: &auditmysite::AuditReport,
    args: &Args,
) -> Result<()> {
    if !args.screen_reader_report {
        return Ok(());
    }
    let Some(sr_audit) = report.screen_reader_audit.as_ref() else {
        return Ok(());
    };

    let primary_output_path = args
        .output
        .clone()
        .unwrap_or_else(|| default_single_pdf_output_path(report.url.as_str(), args.report_level));
    let path = default_screen_reader_json_output_path(&primary_output_path);
    export_sr_audit(sr_audit, &path)?;
    if !args.quiet {
        eprintln!(
            "{} Screen-reader JSON report saved to {}",
            "Done:".green().bold(),
            path.display()
        );
    }
    Ok(())
}

/// Match the annotation file against every page of a batch once.
fn resolve_batch_annotations(
    batch_report: &auditmysite::audit::BatchReport,
    args: &Args,
) -> Result<Option<Resolved>> {
    let Some(file) = load_annotation_file(args)? else {
        return Ok(None);
    };
    let normalized = batch_report
        .reports
        .iter()
        .map(normalize_checked)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let refs: Vec<_> = normalized.iter().map(|n| &n.normalized).collect();
    Ok(Some(file.resolve_normalized(&refs)))
}

pub(crate) fn output_batch_report(
    batch_report: &auditmysite::audit::BatchReport,
    args: &Args,
) -> Result<()> {
    validate_batch(batch_report)?;
    warn_annotations_unused(args, args.effective_format());
    warn_also_report_level_unused(args, false);
    warn_also_json_unused(args);
    let annotations = resolve_batch_annotations(batch_report, args)?;
    let batch_json = || -> Result<String> {
        let mut unified = auditmysite::output::UnifiedReport::batch(batch_report);
        if let Some(resolved) = annotations.as_ref() {
            unified = unified.with_annotations(resolved);
        }
        unified.to_json(true)
    };
    match args.effective_format() {
        OutputFormat::Json => {
            let output = batch_json()?;
            output_text(&output, &args.output, "JSON batch", args.quiet)?;
        }
        OutputFormat::Table => {
            let output = auditmysite::output::terminal::render_batch_report(
                batch_report,
                &auditmysite::output::terminal::TerminalOptions::from(args),
            )?;
            output_text(&output, &args.output, "Table batch", args.quiet)?;
        }
        OutputFormat::Pdf => {
            #[cfg(feature = "pdf")]
            {
                let config = ReportConfig {
                    level: args.report_level,
                    logo_path: args.logo.clone(),
                    locale: args.lang.clone(),
                    annex: args.annex,
                };
                let pdf_bytes = generate_batch_pdf_with_annotations(
                    batch_report,
                    &config,
                    annotations.as_ref(),
                )
                .map_err(|e| AuditError::ReportGenerationFailed {
                    reason: e.to_string(),
                })?;
                let path = args
                    .output
                    .clone()
                    .unwrap_or_else(|| default_batch_pdf_output_path(args));
                output_bytes(&pdf_bytes, &path, "PDF batch", args.quiet)?;

                // Auto-generate JSON alongside batch PDF
                let json_path = path.with_extension("json");
                let json_output = batch_json()?;
                output_text(&json_output, &Some(json_path), "JSON batch", args.quiet)?;

                if args.dev.debug_typ {
                    let typ = generate_batch_typ_with_annotations(
                        batch_report,
                        &config,
                        annotations.as_ref(),
                    )
                    .map_err(|e| AuditError::ReportGenerationFailed {
                        reason: e.to_string(),
                    })?;
                    let typ_path = path.with_extension("typ");
                    output_text(&typ, &Some(typ_path), "Typst source batch", args.quiet)?;
                }
            }
            #[cfg(not(feature = "pdf"))]
            {
                return Err(AuditError::ConfigError(
                    "PDF output requires the 'pdf' feature. Rebuild with: cargo build --features pdf".to_string(),
                ));
            }
        }
        OutputFormat::Ai => {
            // For batch mode, emit one AI JSON document per URL.
            let outputs = batch_report
                .reports
                .iter()
                .map(|r| {
                    let page = annotations.as_ref().map(|a| a.for_url(&r.url));
                    format_ai_json_with_annotations(r, page.as_ref())
                })
                .collect::<std::result::Result<Vec<String>, _>>()?;
            let combined = format!("[\n{}\n]", outputs.join(",\n"));
            output_text(&combined, &args.output, "AI JSON batch", args.quiet)?;
        }
        OutputFormat::Summary => {
            let summaries: Vec<String> = batch_report
                .reports
                .iter()
                .filter_map(|r| {
                    let normalized = normalize_checked(r).ok()?;
                    format_summary(&normalized.normalized).ok()
                })
                .collect();
            let combined = format!("[\n{}\n]", summaries.join(",\n"));
            output_text(&combined, &args.output, "summary JSON batch", args.quiet)?;
        }
        OutputFormat::Sarif => {
            let normalized_reports = batch_report
                .reports
                .iter()
                .map(normalize_checked)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let refs: Vec<_> = normalized_reports.iter().map(|n| &n.normalized).collect();
            let output = format_sarif(&refs).map_err(|e| AuditError::OutputError {
                reason: e.to_string(),
            })?;
            output_text(&output, &args.output, "SARIF batch", args.quiet)?;
        }
        OutputFormat::Csv => {
            let normalized_reports = batch_report
                .reports
                .iter()
                .map(normalize_checked)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let refs: Vec<_> = normalized_reports.iter().map(|n| &n.normalized).collect();
            let output = format_csv(&refs).map_err(|e| AuditError::OutputError {
                reason: e.to_string(),
            })?;
            output_text(&output, &args.output, "CSV batch", args.quiet)?;
        }
        OutputFormat::Gitlab => {
            let normalized_reports = batch_report
                .reports
                .iter()
                .map(normalize_checked)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let refs: Vec<_> = normalized_reports.iter().map(|n| &n.normalized).collect();
            let output =
                format_gitlab_code_quality(&refs).map_err(|e| AuditError::OutputError {
                    reason: e.to_string(),
                })?;
            output_text(
                &output,
                &args.output,
                "GitLab Code Quality batch",
                args.quiet,
            )?;
        }
    }
    if let Some(json_path) = also_json_sidecar_path(args) {
        output_text(&batch_json()?, &Some(json_path), "JSON batch", args.quiet)?;
    }
    Ok(())
}

pub(crate) fn output_batch_as_single_reports(
    batch_report: &auditmysite::audit::BatchReport,
    args: &Args,
    attempted_urls: &[String],
) -> Result<()> {
    let base_dir = per_page_output_directory(args);
    // JSON per-page reports get the technician aggregates next to them:
    // index.json and findings.jsonl.
    let with_aggregates = args.effective_format() == OutputFormat::Json;

    if !args.quiet {
        println!(
            "{} {} individual reports to {}",
            "Info:".cyan().bold(),
            batch_report.reports.len(),
            base_dir.display()
        );
    }

    warn_annotations_unused(args, args.effective_format());
    let annotations = resolve_batch_annotations(batch_report, args)?;
    let mut index_entries = HashMap::new();
    let mut rows = Vec::new();
    let subjects = PageSubjects::new(attempted_urls);
    for report in &batch_report.reports {
        let subject = subjects.subject(&report.url);
        let mut single_args = args.clone();
        single_args.url = Some(report.url.clone());
        single_args.sitemap = None;
        single_args.url_file = None;
        let path = per_page_output_path(
            &base_dir,
            &subject,
            single_args.effective_format(),
            single_args.report_level,
        );
        single_args.output = Some(path.clone());
        let page_annotations = annotations.as_ref().map(|a| a.for_url(&report.url));
        // `ai` and `summary` page files already end in `.json`: their
        // `--also-json` file takes the name `-f json` gives the page.
        if args.also_json
            && matches!(
                args.effective_format(),
                OutputFormat::Ai | OutputFormat::Summary
            )
        {
            single_args.also_json = false;
            let json_path =
                per_page_output_path(&base_dir, &subject, OutputFormat::Json, args.report_level);
            let json = single_report_json(
                report,
                &normalize_checked(report)?,
                page_annotations.as_ref(),
            )?;
            output_text(&json, &Some(json_path), "JSON", args.quiet)?;
        }
        output_single_report_with(
            report,
            &normalize_checked(report)?,
            &single_args,
            page_annotations.as_ref(),
        )?;

        if with_aggregates {
            let normalized = normalize_checked(report)?.normalized;
            let page_rows = technician::finding_rows(report, &normalized)?;
            let file = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            index_entries.insert(
                report.url.clone(),
                technician::ok_entry(report, &normalized, &page_rows, file),
            );
            rows.extend(page_rows);
        }
    }

    if with_aggregates {
        let index = technician::build_index(attempted_urls, batch_report, index_entries);
        let index_json =
            serde_json::to_string_pretty(&index).map_err(|e| AuditError::OutputError {
                reason: format!("index.json serialization failed: {e}"),
            })?;
        output_text(
            &index_json,
            &Some(base_dir.join("index.json")),
            "Index JSON",
            args.quiet,
        )?;
        let jsonl = technician::to_jsonl(&rows).map_err(|e| AuditError::OutputError {
            reason: format!("findings.jsonl serialization failed: {e}"),
        })?;
        output_text(
            &jsonl,
            &Some(base_dir.join("findings.jsonl")),
            "Findings JSONL",
            args.quiet,
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use auditmysite::audit::{AuditReport, BatchReport};
    use auditmysite::{WcagLevel, WcagResults};

    use super::*;
    use crate::output_paths::page_subject_from_url;

    fn page(url: &str) -> AuditReport {
        AuditReport::new(url.to_string(), WcagLevel::AA, WcagResults::new(), 100)
    }

    fn args(format: &str, output: &std::path::Path, also_json: bool) -> Args {
        let output = output.display().to_string();
        let mut argv = vec![
            "auditmysite",
            "https://example.com",
            "-f",
            format,
            "-o",
            &output,
            "--quiet",
        ];
        if also_json {
            argv.push("--also-json");
        }
        Args::parse_from(argv)
    }

    #[test]
    fn also_json_next_to_a_single_report_equals_the_json_format() {
        let dir = tempfile::tempdir().unwrap();
        let report = page("https://example.com/");
        let expected = dir.path().join("expected.json");
        output_single_report(&report, &args("json", &expected, false)).unwrap();
        let expected = std::fs::read(expected).unwrap();

        for (format, name) in [
            ("sarif", "sarif.sarif"),
            ("summary", "summary.txt"),
            ("ai", "ai.txt"),
            ("table", "table.txt"),
        ] {
            let output = dir.path().join(name);
            output_single_report(&report, &args(format, &output, true)).unwrap();
            let sidecar = std::fs::read(output.with_extension("json")).unwrap();
            assert_eq!(sidecar, expected, "{format}");
        }
    }

    #[test]
    fn also_json_next_to_a_batch_report_equals_the_json_format() {
        let dir = tempfile::tempdir().unwrap();
        let batch = BatchReport::from_reports(
            vec![page("https://example.com/a"), page("https://example.com/b")],
            vec![],
            100,
        );
        let expected = dir.path().join("expected.json");
        output_batch_report(&batch, &args("json", &expected, false)).unwrap();
        let output = dir.path().join("report.sarif");
        output_batch_report(&batch, &args("sarif", &output, true)).unwrap();
        assert_eq!(
            std::fs::read(output.with_extension("json")).unwrap(),
            std::fs::read(expected).unwrap()
        );
    }

    #[test]
    fn per_page_also_json_never_overwrites_the_page_file() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://example.com/a";
        let batch = BatchReport::from_reports(vec![page(url)], vec![], 100);
        let mut args = args("summary", &dir.path().join("pages"), true);
        args.per_page_reports = true;
        output_batch_as_single_reports(&batch, &args, &[url.to_string()]).unwrap();
        let base = dir.path().join("pages");
        for format in [OutputFormat::Summary, OutputFormat::Json] {
            let path = per_page_output_path(
                &base,
                &page_subject_from_url(url),
                format,
                args.report_level,
            );
            assert!(path.exists(), "{}", path.display());
        }
    }

    /// Pages whose paths share a slug, or whose slug is too long for a file
    /// name, each get a report of their own; a page without a collision keeps
    /// its name.
    #[test]
    fn per_page_reports_never_share_a_file_or_exceed_the_name_limit() {
        let dir = tempfile::tempdir().unwrap();
        let long = "a".repeat(300);
        let urls = [
            "https://example.com/web-design".to_string(),
            "https://example.com/web/design".to_string(),
            format!("https://example.com/{long}/1"),
            format!("https://example.com/{long}/2"),
            "https://example.com/contact".to_string(),
        ];
        let batch = BatchReport::from_reports(urls.iter().map(|u| page(u)).collect(), vec![], 100);
        let mut args = args("json", &dir.path().join("pages"), false);
        args.per_page_reports = true;
        output_batch_as_single_reports(&batch, &args, &urls).unwrap();

        let base = dir.path().join("pages");
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(base.join("index.json")).unwrap()).unwrap();
        for entry in index["pages"].as_array().unwrap() {
            let file = base.join(entry["file"].as_str().unwrap());
            let report = std::fs::read_to_string(&file).unwrap();
            let url = entry["url"].as_str().unwrap();
            assert!(
                report.contains(&format!("\"url\": \"{url}\"")),
                "{} is not the report of {url}",
                file.display()
            );
        }
        let contact = per_page_output_path(
            &base,
            "example-com-contact",
            OutputFormat::Json,
            args.report_level,
        );
        assert!(contact.exists(), "{}", contact.display());
    }

    #[test]
    fn also_json_is_reported_unused_on_stdout_only() {
        let parse = |extra: &[&str]| {
            let base = ["auditmysite", "https://example.com", "--also-json"];
            Args::parse_from(base.iter().chain(extra))
        };
        assert!(also_json_unused(&parse(&[])));
        assert!(also_json_unused(&parse(&["-f", "sarif"])));
        assert!(!also_json_unused(&parse(&["-f", "pdf"])));
        assert!(!also_json_unused(&parse(&["-o", "report.sarif"])));
    }
}
