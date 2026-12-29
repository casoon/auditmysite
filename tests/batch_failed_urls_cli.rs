//! #768 / #788: exit codes and CLI rejection of the batch path, through the
//! real binary.

mod common;

use std::process::Command;

fn binary(dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_auditmysite"));
    command.current_dir(dir);
    command
}

/// Unsupported combinations are refused before any browser starts.
#[test]
fn unsupported_extra_check_combinations_exit_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("urls.txt"), "http://127.0.0.1:9/a\n").unwrap();
    let cases: [(&[&str], &str); 2] = [
        (
            &[
                "--url-file",
                "urls.txt",
                "--modules",
                "seo",
                "--isolate-third-party-impact",
            ],
            "--isolate-third-party-impact needs performance checking",
        ),
        (
            &[
                "http://127.0.0.1:9/",
                "--modules",
                "performance",
                "--check-ssr-content",
            ],
            "--check-ssr-content needs SEO checking",
        ),
    ];
    for (argv, reason) in cases {
        let out = binary(dir.path()).args(argv).output().expect("binary runs");
        assert!(!out.status.success(), "{argv:?} must be refused");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(reason), "{argv:?}: {stderr}");
    }
}

/// Nothing to audit is a technical error (3), also under `--report-mode`,
/// which only turns a verdict into 0 when a report was written.
#[test]
fn an_empty_url_selection_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("empty.txt"), "\n").unwrap();
    std::fs::write(dir.path().join("urls.txt"), "http://127.0.0.1:9/a\n").unwrap();
    let cases: [(&[&str], &str); 2] = [
        (&["--url-file", "empty.txt"], "no URLs found to audit"),
        (
            &["--url-file", "urls.txt", "--include-path", "/shop/*"],
            "matches --include-path/--exclude-path",
        ),
    ];
    for (argv, reason) in cases {
        let out = binary(dir.path())
            .args(argv)
            .args(["-q", "--report-mode", "-f", "json", "-o", "out.json"])
            .output()
            .expect("binary runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(3), "{argv:?}: {stderr}");
        assert!(stderr.contains(reason), "{argv:?}: {stderr}");
    }
}

/// A config file that cannot be used stops the run before the audit: its
/// `[verdict]` thresholds are a CI gate, and a run without them passes.
#[test]
fn an_unusable_config_file_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    for (toml, reason) in [
        ("[verdict]\nfail_below_score = \"90\"\n", "fail_below_score"),
        ("[verdict]\nfail_below_scroe = 90\n", "fail_below_scroe"),
    ] {
        std::fs::write(dir.path().join("auditmysite.toml"), toml).unwrap();
        let out = binary(dir.path())
            .args(["http://127.0.0.1:9/", "-q"])
            .output()
            .expect("binary runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(3), "{toml}: {stderr}");
        assert!(
            stderr.contains("auditmysite.toml") && stderr.contains(reason),
            "{toml}: {stderr}"
        );
    }
}

/// An error page is a failed audit, not a page with a score: the error page of
/// a site that is down, or of a URL that is gone, scored 100 and passed.
#[test]
#[ignore = "needs Chrome"]
fn an_error_page_is_not_audited() {
    use common::routing_server::{serve_routes, Route, Transport};
    let html = "<!DOCTYPE html><html lang=\"en\"><head><title>Error</title></head>\
                <body><main><h1>This page does not work</h1></main></body></html>";
    let server = serve_routes(
        vec![
            Route::new("/down", 500, html),
            Route::new("/gone", 404, html),
        ],
        Transport::Http,
    );
    for (path, status) in [("/down", "HTTP 500"), ("/gone", "HTTP 404")] {
        let dir = tempfile::tempdir().unwrap();
        let mut command = binary(dir.path());
        command
            .arg(format!("{}{path}", server.url))
            .args(["-q", "-f", "json", "-o", "out.json"]);
        if std::env::var("CI").is_ok() {
            command.arg("--no-sandbox");
        }
        let out = command.output().expect("binary runs");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(3), "{path}: {stderr}");
        assert!(stderr.contains(status), "{path}: {stderr}");
        assert!(!dir.path().join("out.json").exists());
    }
}

/// A reader that closes the pipe (`| head`) is no reason to panic.
#[test]
#[ignore = "needs Chrome"]
fn a_closed_stdout_does_not_panic() {
    let page = common::fixture_server::serve_html(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Page</title></head>\
         <body><main><h1>Page</h1></main></body></html>"
            .to_string(),
    );
    let dir = tempfile::tempdir().unwrap();
    let mut command = binary(dir.path());
    command
        .args([&page.url, "-q", "-f", "json", "--modules", "a11y"])
        .args(["--interactive", "off"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if std::env::var("CI").is_ok() {
        command.arg("--no-sandbox");
    }
    let mut child = command.spawn().expect("binary starts");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("binary runs");
    page.stop();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_ne!(out.status.code(), Some(101), "{stderr}");
}

/// Every machine format is a document of its own on stdout, for one URL and
/// for a batch, with a budget, a baseline and a sidecar reported next to it;
/// the status lines are still there, on stderr.
#[test]
#[ignore = "needs Chrome"]
fn stdout_is_one_json_document_in_every_machine_format() {
    let page = common::fixture_server::serve_html(
        "<!DOCTYPE html><html lang=\"en\"><head><title>Fixture page</title></head>\
         <body><main><h1>Fixture</h1><p>Text.</p></main></body></html>"
            .to_string(),
    );
    let dir = tempfile::tempdir().unwrap();
    let url = format!("{}/ok", page.url);
    std::fs::write(dir.path().join("urls.txt"), format!("{url}\n")).unwrap();
    std::fs::write(
        dir.path().join("auditmysite.toml"),
        "[budgets]\nmax_total_kb = 0.0001\n",
    )
    .unwrap();
    let run = |argv: &[&str]| {
        let mut command = binary(dir.path());
        command.args(argv).args(["--interactive", "off"]);
        if std::env::var("CI").is_ok() {
            command.arg("--no-sandbox");
        }
        let out = command.output().expect("binary runs");
        let stdout = String::from_utf8(out.stdout).unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        serde_json::from_str::<serde_json::Value>(&stdout)
            .unwrap_or_else(|e| panic!("{argv:?}: {e}\n{stdout}\n{stderr}"));
        stderr
    };

    let stderr = run(&[
        &url,
        "-f",
        "json",
        "--modules",
        "performance",
        "--perf-runs",
        "1",
        "--screen-reader-report",
        "--write-baseline",
        "baseline.json",
    ]);
    for line in [
        "Checking:",
        "Starting browser",
        "Auditing:",
        "Budget:",
        "Screen-reader JSON report saved",
        "Baseline:",
    ] {
        assert!(stderr.contains(line), "{line} missing: {stderr}");
    }
    for format in ["ai", "summary", "sarif"] {
        run(&[&url, "-f", format, "--modules", "a11y"]);
    }
    for format in ["json", "ai", "summary", "sarif"] {
        run(&[
            "--url-file",
            "urls.txt",
            "-f",
            format,
            "--modules",
            "a11y",
            "--baseline",
            "baseline.json",
        ]);
    }
    page.stop();
}

/// A batch in which every URL fails exits with the FAIL code (2) and carries
/// no score of 0, only the counts.
#[test]
#[ignore = "needs Chrome"]
fn batch_with_only_failed_urls_exits_2_without_a_score() {
    let dir = tempfile::tempdir().unwrap();
    // Port 9 (discard) on loopback refuses the connection.
    std::fs::write(
        dir.path().join("urls.txt"),
        "http://127.0.0.1:9/a\nhttp://127.0.0.1:9/b\n",
    )
    .unwrap();
    let out_file = dir.path().join("batch.json");
    let mut command = binary(dir.path());
    command
        .args(["--url-file", "urls.txt", "--format", "json", "-o"])
        .arg(&out_file)
        .args([
            "-q",
            "--progress",
            "never",
            "--timeout",
            "10",
            "--concurrency",
            "1",
        ]);
    if std::env::var("CI").is_ok() {
        command.arg("--no-sandbox");
    }
    let out = command.output().expect("binary runs");
    assert_eq!(
        out.status.code(),
        Some(2),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out_file).expect("batch JSON written"))
            .unwrap();
    let summary = &json["summary"];
    assert!(summary["accessibility_score"].is_null(), "{summary}");
    assert_eq!(summary["coverage"]["succeeded"], 0);
    assert_eq!(summary["coverage"]["attempted"], 2);
    assert_eq!(summary["coverage"]["failed"], 2);
}

/// #768: one reachable and one failing URL. The batch is neither "complete"
/// nor an unqualified PASS: the quality is qualified, the decision names the
/// incomplete scope and the process does not exit 0. The average stays over
/// the one real measurement, with its denominator.
#[test]
#[ignore = "needs Chrome"]
fn partially_failed_batch_is_neither_complete_nor_pass() {
    let page = common::fixture_server::serve_html(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>Fixture page</title></head><body><main><h1>Fixture</h1>\
         <p>Plain accessible content.</p></main></body></html>"
            .to_string(),
    );
    // A port nothing listens on: bind, read the port, release it.
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("urls.txt"),
        format!("{}/ok\nhttp://127.0.0.1:{closed}/gone\n", page.url),
    )
    .unwrap();
    let out_file = dir.path().join("batch.json");
    let mut command = binary(dir.path());
    command
        .args(["--url-file", "urls.txt", "--format", "json", "-o"])
        .arg(&out_file)
        .args([
            "-q",
            "--progress",
            "never",
            "--timeout",
            "60",
            "--concurrency",
            "1",
        ]);
    if std::env::var("CI").is_ok() {
        command.arg("--no-sandbox");
    }
    let out = command.output().expect("binary runs");
    page.stop();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(page.served() >= 1, "{:?}", page.transport_errors());

    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out_file).expect("batch JSON written"))
            .unwrap();
    let summary = &json["summary"];
    assert_eq!(summary["coverage"]["attempted"], 2, "{summary}");
    assert_eq!(summary["coverage"]["succeeded"], 1, "{summary}");
    assert_eq!(summary["coverage"]["failed"], 1, "{summary}");

    // Not "complete": the quality is qualified and names the failed URL.
    assert_ne!(json["audit_quality"]["status"], "complete", "{json}");
    assert_eq!(json["audit_quality"]["qualified_results"], true);
    assert!(
        json["audit_quality"]["reasons"]
            .to_string()
            .contains("failed_urls"),
        "{json}"
    );

    // Not an unqualified PASS: the decision says the scope is incomplete and
    // the exit code matches the stored decision.
    assert_ne!(json["decision"]["verdict"], "pass", "{json}");
    assert!(
        json["decision"]["reasons"]
            .to_string()
            .contains("incomplete_scope"),
        "{json}"
    );
    assert_ne!(out.status.code(), Some(0), "stderr: {stderr}");
}
