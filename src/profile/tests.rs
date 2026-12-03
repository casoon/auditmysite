use web_checks::site_structure::{Date, SampleMethod};

use super::*;

fn entry(loc: &str, lastmod: Option<&str>, sitemap: &str, images: u32) -> SitemapEntry {
    SitemapEntry {
        loc: loc.to_string(),
        lastmod: lastmod.map(str::to_string),
        sitemap: sitemap.to_string(),
        images,
        videos: 0,
        news: false,
    }
}

/// A small WordPress-like site: a posts sitemap with dated permalinks and a
/// pages sitemap.
fn entries() -> Vec<SitemapEntry> {
    let posts = "https://blog.example/post-sitemap.xml";
    let pages = "https://blog.example/page-sitemap.xml";
    vec![
        entry("https://blog.example/", Some("2026-11-30"), pages, 1),
        entry("https://blog.example/about/", Some("2025-01-10"), pages, 0),
        entry("https://blog.example/contact/", None, pages, 0),
        entry(
            "https://blog.example/2026/11/a/",
            Some("2026-11-20T10:00:00+00:00"),
            posts,
            2,
        ),
        entry(
            "https://blog.example/2026/10/b/",
            Some("2026-10-01"),
            posts,
            1,
        ),
        entry(
            "https://blog.example/2025/03/c/",
            Some("2025-03-03"),
            posts,
            0,
        ),
        entry(
            "https://blog.example/2025/03/c/",
            Some("2025-03-03"),
            posts,
            0,
        ),
    ]
}

fn wordpress_page(article: bool) -> Observed {
    Observed {
        generators: vec!["WordPress 6.8.1".to_string()],
        asset_urls: vec![
            "https://blog.example/wp-content/themes/t/style.css".to_string(),
            "https://blog.example/wp-includes/js/jquery.js".to_string(),
        ],
        headers: vec![
            ("server".to_string(), "nginx".to_string()),
            ("cf-ray".to_string(), "1-FRA".to_string()),
        ],
        in_page: vec!["WordPress".to_string(), "React".to_string()],
        feeds: 1,
        jsonld: vec![if article {
            r#"{"@context":"https://schema.org","@type":"BlogPosting","headline":"x"}"#.to_string()
        } else {
            r#"{"@context":"https://schema.org","@graph":[{"@type":"WebSite"},{"@type":"Organization"}]}"#
                .to_string()
        }],
        images: 6,
        lazy_images: (4, 3),
        text_chars: 2_000,
        bytes: Some((1_000_000, 400_000)),
    }
}

fn run() -> Run<'static> {
    Run {
        url: "https://blog.example/",
        sitemap: "https://blog.example/sitemap_index.xml",
        base_path: "/",
        today: Date::new(2026, 12, 2).unwrap(),
        requested: 20,
    }
}

fn profile() -> SiteProfile {
    let pages = vec![
        PageObservation {
            url: "https://blog.example/".to_string(),
            outcome: Ok(wordpress_page(false)),
        },
        PageObservation {
            url: "https://blog.example/2026/11/a/".to_string(),
            outcome: Ok(wordpress_page(true)),
        },
        PageObservation {
            url: "https://blog.example/about/".to_string(),
            outcome: Err("navigation timed out".to_string()),
        },
    ];
    assemble(&run(), &entries(), SampleMethod::FirstN, &pages)
}

#[test]
fn scope_comes_from_the_sitemap_alone() {
    let p = profile();
    let s = &p.scope;
    assert_eq!((s.entries, s.urls, s.duplicates), (7, 6, 1));
    assert_eq!(s.dated_paths, 3);
    assert_eq!(s.sections.len(), 1);
    assert_eq!(
        (s.sections[0].key.as_str(), s.sections[0].kind),
        ("dated", "dated")
    );
    assert_eq!(s.sections[0].newest.as_deref(), Some("2026-11-20"));
    let kinds: Vec<(&str, usize)> = s.sitemaps.iter().map(|f| (f.kind, f.urls)).collect();
    // The duplicate post counts once.
    assert_eq!(kinds, [("pages", 3), ("posts", 3)]);
    assert_eq!(s.images, 4);
    assert_eq!(s.lastmod.newest.as_deref(), Some("2026-11-30"));
    assert_eq!(s.lastmod.oldest.as_deref(), Some("2025-01-10"));
    assert_eq!(s.lastmod.per_year.get("2026"), Some(&3));
    assert_eq!(s.lastmod.last_30_days, Some(2));
}

#[test]
fn stack_counts_profiled_pages_and_keeps_one_input_per_fingerprint() {
    let p = profile();
    assert_eq!((p.sample.profiled, p.sample.pages.len()), (2, 3));
    assert_eq!(p.sample.pages[2].status, "failed");
    assert_eq!(p.stack.pages, 2);
    let wp = p
        .stack
        .technologies
        .iter()
        .find(|t| t.id == "wordpress")
        .unwrap();
    assert_eq!((wp.pages, wp.confidence), (2, "high"));
    assert_eq!(wp.versions, ["6.8.1"]);
    // Generator, wp-content and wp-includes: three fingerprints, each once
    // although both pages matched them.
    assert_eq!(
        wp.evidence,
        [
            "WordPress 6.8.1",
            "https://blog.example/wp-content/themes/t/style.css",
            "https://blog.example/wp-includes/js/jquery.js"
        ]
    );
    let c = p.stack.classification.as_ref().unwrap();
    assert_eq!((c.kind, c.technology), ("content_management", "wordpress"));
    // WordPress is fingerprinted, React is not: only React is a library.
    assert_eq!(
        p.stack.libraries,
        [Library {
            name: "React".to_string(),
            pages: 2
        }]
    );
    assert_eq!(p.sample.pages[0].libraries, ["React"]);
}

#[test]
fn blog_signals_from_sitemap_feed_and_markup() {
    let p = profile();
    let b = &p.content.blog;
    assert_eq!(b.confidence, Some("high"));
    assert_eq!(
        b.signals,
        ["posts_sitemap", "dated_paths", "feed", "article_schema"]
    );
    assert_eq!(
        (b.posts_sitemap_urls, b.feed_pages, b.article_pages),
        (3, 2, 1)
    );
    let types: Vec<(&str, usize)> = p
        .content
        .schema_types
        .iter()
        .map(|t| (t.schema_type.as_str(), t.pages))
        .collect();
    assert_eq!(
        types,
        [("BlogPosting", 1), ("Organization", 1), ("WebSite", 1)]
    );
}

#[test]
fn no_signal_is_no_confidence_not_a_no() {
    let flat = vec![
        entry(
            "https://shop.example/",
            None,
            "https://shop.example/sitemap.xml",
            0,
        ),
        entry(
            "https://shop.example/a/",
            None,
            "https://shop.example/sitemap.xml",
            0,
        ),
    ];
    let p = assemble(&run(), &flat, SampleMethod::FirstN, &[]);
    assert_eq!(p.content.blog.confidence, None);
    assert!(p.content.blog.signals.is_empty());
    assert_eq!(p.stack.pages, 0);
    assert!(p.stack.classification.is_none());
    assert_eq!(p.media.images_per_page, None);
    assert_eq!(p.media.image_share_percent, None);
    assert!(p.estimate.is_none());
}

#[test]
fn media_share_and_estimate_from_the_measured_pages() {
    let p = profile();
    let m = &p.media;
    assert_eq!(m.images_per_page, Some(6.0));
    assert_eq!(m.lazy_images_not_loaded, 2);
    assert_eq!(
        (m.byte_pages, m.total_bytes, m.image_bytes),
        (2, 2_000_000, 800_000)
    );
    assert_eq!(m.image_share_percent, Some(40.0));
    assert_eq!(m.sitemap_images_per_url, Some(0.7));
    let e = p.estimate.as_ref().unwrap();
    assert!(e.estimated);
    assert_eq!(
        (e.average_page_bytes, e.urls, e.total_bytes),
        (1_000_000, 6, 6_000_000)
    );
}

#[test]
fn base_path_is_the_directory_of_the_url() {
    assert_eq!(base_path_of("https://make.wordpress.org/core/"), "/core/");
    assert_eq!(base_path_of("https://example.com"), "/");
    assert_eq!(base_path_of("https://example.com/index.html"), "/");
    assert_eq!(base_path_of("not a url"), "/");
}

#[test]
fn sample_is_spread_over_sections_or_the_first_n() {
    let site = "https://x.example/sitemap.xml";
    let mut spread = vec![entry("https://x.example/", None, site, 0)];
    for section in ["blog", "docs"] {
        for i in 0..3 {
            spread.push(entry(
                &format!("https://x.example/{section}/{i}/"),
                None,
                site,
                0,
            ));
        }
    }
    let (method, urls) = sample_urls(&spread, "/", 3);
    assert_eq!(method, SampleMethod::ClusterSpread);
    assert_eq!(
        urls,
        [
            "https://x.example/",
            "https://x.example/blog/0/",
            "https://x.example/docs/0/"
        ]
    );
    let (method, urls) = sample_urls(&entries()[..3], "/", 2);
    assert_eq!(method, SampleMethod::FirstN);
    assert_eq!(
        urls,
        ["https://blog.example/", "https://blog.example/about/"]
    );
}

#[test]
fn json_matches_the_schema() {
    let schema_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/json-profile.schema.json");
    let schema: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(schema_path).unwrap()).unwrap();
    let validator = jsonschema::validator_for(&schema).expect("schema compiles");
    let empty = assemble(
        &run(),
        &entries()[..1],
        SampleMethod::FirstN,
        &[PageObservation {
            url: "https://blog.example/".to_string(),
            outcome: Err("x".to_string()),
        }],
    );
    for p in [profile(), empty] {
        let value: serde_json::Value =
            serde_json::from_str(&crate::output::profile::format_profile_json(&p)).unwrap();
        let errors: Vec<String> = validator
            .iter_errors(&value)
            .map(|e| format!("{} at {}", e, e.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }
}

#[test]
fn view_texts_exist_in_both_languages() {
    let p = profile();
    for en in [true, false] {
        let table = crate::output::profile::render_table(&crate::output::profile::view(&p, en));
        // A missing Fluent message renders as its key.
        assert!(!table.contains("profile-"), "{table}");
        if en {
            assert!(table.contains("6 URLs in the sitemap, 1 section, 2 sitemap files"));
            assert!(
                !table.contains(['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß']),
                "English table with German text:\n{table}"
            );
        } else {
            assert!(table.contains("6 URLs in der Sitemap, 1 Bereich, 2 Sitemap-Dateien"));
            assert!(table.contains("40,0 % Bilder"));
        }
    }
}
