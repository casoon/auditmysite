//! `auditmysite profile <URL>` (#1291): the command around `profile` and
//! `output::profile`. Reads the sitemap, loads a sample in the browser and
//! writes the profile as table, JSON or PDF. No score, no verdict: the exit
//! code is 0 unless the profile could not be built.

use crate::cli::{Args, OutputFormat};
use crate::error::Result;
use crate::output::profile::{format_profile_json, render_table, view};
use crate::profile::collect::{profile_site, ProfileRequest};

const COMMAND: &str = "profile";

/// Profiles the site at `url` from `sitemap` with a sample of `sample` pages
/// and writes the result as `--format` / `-o` ask.
pub async fn run_profile(url: &str, sitemap: &str, sample: usize, args: &Args) -> Result<()> {
    use super::subcommand_output::{emit, resolve_format, usage};

    let output = args.output.as_deref();
    let format = resolve_format(COMMAND, args.format, output)?;
    if format == OutputFormat::Pdf && output.is_none() {
        return Err(usage(COMMAND, "--format pdf needs -o <FILE>"));
    }
    if url::Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .is_none()
    {
        return Err(usage(COMMAND, format!("not an http(s) URL: {url}")));
    }

    let quiet = args.quiet;
    let progress = move |i: usize, total: usize, page: &str| {
        if !quiet {
            eprintln!("[{i}/{total}] {page}");
        }
    };
    let profile = profile_site(
        ProfileRequest {
            url,
            sitemap,
            sample,
            browser: args.browser_options(false),
        },
        &progress,
    )
    .await?;

    let en = args.lang != "de";
    match format {
        OutputFormat::Json => emit(COMMAND, output, format_profile_json(&profile).as_bytes()),
        OutputFormat::Table => emit(
            COMMAND,
            output,
            render_table(&view(&profile, en)).as_bytes(),
        ),
        OutputFormat::Pdf => {
            #[cfg(feature = "pdf")]
            {
                let bytes = crate::output::generate_profile_pdf(&view(&profile, en), &args.lang)
                    .map_err(|e| usage(COMMAND, format!("cannot render the PDF: {e}")))?;
                emit(COMMAND, output, &bytes)
            }
            #[cfg(not(feature = "pdf"))]
            Err(usage(
                COMMAND,
                "this build has no PDF support (Cargo feature `pdf`)",
            ))
        }
        _ => unreachable!("resolve_format admits table, json and pdf only"),
    }
}
