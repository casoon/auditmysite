//! The indexability a page is meant to have (context for `noindex`), a leaf
//! contract so `seo` can name it without importing `crate::audit` (WP6).

use serde::{Deserialize, Serialize};

/// Indexability the page is meant to have — context for `noindex`, not a
/// measurement. Unknown unless declared or implied by the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct IndexabilityExpectation {
    /// `Some(true)`: the page should be indexed; `Some(false)`: excluding it
    /// is intended; `None`: nobody said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<bool>,
    pub source: ExpectationSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ExpectationSource {
    /// `--expect-indexable` or `[audit] expect_indexable`.
    Declared,
    /// The URL came from a sitemap, which lists URLs meant to be indexed.
    Sitemap,
    #[default]
    Undeclared,
}

impl IndexabilityExpectation {
    pub fn declared(expected: bool) -> Self {
        Self {
            expected: Some(expected),
            source: ExpectationSource::Declared,
        }
    }

    pub fn sitemap() -> Self {
        Self {
            expected: Some(true),
            source: ExpectationSource::Sitemap,
        }
    }

    /// A declaration wins over what the run implies.
    pub fn or(self, implied: Self) -> Self {
        if self.source == ExpectationSource::Declared {
            self
        } else {
            implied
        }
    }

    pub(crate) fn basis(self) -> String {
        let source = match self.source {
            ExpectationSource::Declared => "declared",
            ExpectationSource::Sitemap => "sitemap",
            ExpectationSource::Undeclared => "undeclared",
        };
        format!("indexability:{source}")
    }
}
