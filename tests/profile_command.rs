//! `auditmysite profile <URL>` (#1291): the argument checks of the real
//! binary, which fail before any network or browser access. The profile
//! itself is covered by the unit tests in `src/profile/tests.rs` (sitemap
//! entries and page observations to JSON, table and schema).

use std::process::{Command, Output};

fn profile(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_auditmysite"))
        .arg("profile")
        .args(args)
        .output()
        .expect("failed to run auditmysite profile")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_non_http_url_is_refused_before_any_request() {
    let output = profile(&[
        "ftp://example.invalid/",
        "--sitemap",
        "https://example.invalid/s.xml",
    ]);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stderr(&output).contains("not an http(s) URL"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn only_table_json_and_pdf_are_formats() {
    let output = profile(&[
        "https://example.invalid/",
        "--sitemap",
        "https://example.invalid/s.xml",
        "--format",
        "sarif",
    ]);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert!(
        stderr(&output).contains("--format is table, json or pdf"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn pdf_needs_an_output_file() {
    let output = profile(&[
        "https://example.invalid/",
        "--sitemap",
        "https://example.invalid/s.xml",
        "--format",
        "pdf",
    ]);
    assert_ne!(output.status.code(), Some(0), "{output:?}");
    assert!(stderr(&output).contains("needs -o"), "{}", stderr(&output));
}

#[test]
fn help_names_the_sample_option() {
    let output = profile(&["--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--sample <N>"), "{help}");
    assert!(help.contains("[default: 20]"), "{help}");
}
