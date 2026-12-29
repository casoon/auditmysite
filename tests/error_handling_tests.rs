//! Error Handling Tests
//!
//! Tests for error paths and edge cases

use auditmysite::audit::read_url_file;
use auditmysite::error::AuditError;

#[test]
fn test_read_url_file_nonexistent() {
    let result = read_url_file("/nonexistent/path/to/file.txt");
    assert!(result.is_err());

    match result {
        Err(AuditError::FileError { path, reason }) => {
            assert!(path.to_string_lossy().contains("nonexistent"));
            assert!(!reason.is_empty());
        }
        _ => panic!("Expected FileError"),
    }
}

fn read_urls(content: &str) -> auditmysite::Result<Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("urls.txt");
    std::fs::write(&path, content).unwrap();
    read_url_file(path.to_str().unwrap())
}

#[test]
fn url_file_skips_comments_and_blank_lines() {
    let urls = read_urls(
        "https://valid.com\n# This is a comment\n\nhttp://also-valid.com\r\n  HTTPS://with-whitespace.com  \n",
    )
    .unwrap();
    assert_eq!(
        urls,
        [
            "https://valid.com",
            "http://also-valid.com",
            "HTTPS://with-whitespace.com"
        ]
    );
}

#[test]
fn url_file_keeps_the_first_url_after_a_byte_order_mark() {
    let urls = read_urls("\u{feff}https://first.com\nhttps://second.com\n").unwrap();
    assert_eq!(urls, ["https://first.com", "https://second.com"]);
}

/// A line that is no http(s) URL is refused like a URL argument without a
/// scheme, and the error names it.
#[test]
fn url_file_names_the_lines_that_are_no_url() {
    let error = read_urls("https://valid.com\n\nexample.com/a\nftp://files.example.com\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("line 3: 'example.com/a'"), "{error}");
    assert!(
        error.contains("line 4: 'ftp://files.example.com'"),
        "{error}"
    );
    assert!(!error.contains("valid.com'"), "{error}");
}

#[test]
fn test_audit_error_display() {
    let error = AuditError::ConfigError("Test error message".to_string());
    let display = format!("{}", error);
    assert!(display.contains("Test error message"));

    let nav_error = AuditError::NavigationFailed {
        url: "https://example.com".to_string(),
        reason: "Connection refused".to_string(),
    };
    let nav_display = format!("{}", nav_error);
    assert!(nav_display.contains("example.com"));
    assert!(nav_display.contains("Connection refused"));
}

#[test]
fn test_sitemap_parsing_error_types() {
    // Test that SitemapParseFailed error contains URL
    let error = AuditError::SitemapParseFailed {
        url: "https://example.com/sitemap.xml".to_string(),
        reason: "Invalid XML".to_string(),
    };

    let display = format!("{}", error);
    assert!(display.contains("sitemap.xml") || display.contains("Invalid XML"));
}

#[test]
fn test_page_timeout_error() {
    let error = AuditError::PageLoadTimeout {
        url: "https://slow-site.com".to_string(),
        timeout_secs: 30,
    };

    let display = format!("{}", error);
    assert!(display.contains("slow-site.com") || display.contains("30"));
}
