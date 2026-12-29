//! Reading sitemaps over HTTP: fetches the documents and follows the children of
//! an index, with limits. The XML is read by `web_checks::sitemap`.

use std::collections::{HashSet, VecDeque};
use std::ops::ControlFlow;

use tracing::{info, warn};
use web_checks::sitemap;

use crate::error::{AuditError, Result};
use crate::util::build_browser_client;

/// Most sitemap documents one run follows (index plus children).
const MAX_SUB_SITEMAPS: usize = 1_000;

/// Fetches `sitemap_url` and, for a sitemap index, every child sitemap
/// (breadth first, cycles skipped), and hands the entries of each URL set to
/// `on_urlset` with the URL of the document, until it breaks off. Returns the
/// number of documents fetched.
pub(crate) async fn walk_sitemaps(
    sitemap_url: &str,
    mut on_urlset: impl FnMut(&str, Vec<sitemap::Entry>) -> Result<ControlFlow<()>>,
) -> Result<usize> {
    let client = build_browser_client(15).unwrap_or_default();
    let mut queue = VecDeque::from([sitemap_url.to_string()]);
    let mut visited = HashSet::new();

    while let Some(current) = queue.pop_front() {
        if !visited.insert(current.clone()) {
            warn!(
                "Skipping cyclic or duplicate sitemap reference: {}",
                current
            );
            continue;
        }
        if visited.len() > MAX_SUB_SITEMAPS {
            return Err(AuditError::SitemapParseFailed {
                url: sitemap_url.to_string(),
                reason: format!(
                    "safety limit exceeded: more than {MAX_SUB_SITEMAPS} sitemap documents"
                ),
            });
        }
        info!("Fetching sitemap from: {}", current);
        let content = client
            .get(&current)
            .send()
            .await
            .map_err(|error| AuditError::SitemapParseFailed {
                url: current.clone(),
                reason: error.to_string(),
            })?
            .text()
            .await
            .map_err(|error| AuditError::SitemapParseFailed {
                url: current.clone(),
                reason: error.to_string(),
            })?;

        let document = read_sitemap(&current, &content)?;
        if document.kind == sitemap::Kind::Index {
            for nested in document.entries.into_iter().map(|entry| entry.loc) {
                if visited.contains(&nested) {
                    warn!(
                        "Detected cyclic sitemap reference: {} -> {}",
                        current, nested
                    );
                } else {
                    queue.push_back(nested);
                }
            }
            if visited.len() + queue.len() > MAX_SUB_SITEMAPS {
                return Err(AuditError::SitemapParseFailed {
                    url: sitemap_url.to_string(),
                    reason: format!(
                        "safety limit exceeded: more than {MAX_SUB_SITEMAPS} sitemap documents queued"
                    ),
                });
            }
            continue;
        }

        if on_urlset(&current, document.entries)?.is_break() {
            break;
        }
    }
    Ok(visited.len())
}

/// Reads one sitemap document. Broken XML is an error rather than the URLs read
/// up to that point (#1408).
pub(crate) fn read_sitemap(url: &str, content: &str) -> Result<sitemap::Sitemap> {
    sitemap::parse(content).map_err(|error| AuditError::SitemapParseFailed {
        url: url.to_string(),
        reason: match error {
            // An error page served with HTTP 200 (#QA-042).
            sitemap::Error::NotASitemap { .. } => format!(
                "{error} — the sitemap URL may be returning an error page or the wrong content type"
            ),
            _ => error.to_string(),
        },
    })
}
