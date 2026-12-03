# Texts of `auditmysite profile` (#1291): the table and the PDF of the site profile, `output::profile`.
profile-title = Site profile: { $host }
profile-run-url = URL
profile-run-sitemap = Sitemap
profile-run-date = Date
profile-run-tool = Tool
profile-headline-urls =
    { $count ->
        [one] 1 URL in the sitemap
       *[other] { $n } URLs in the sitemap
    }
profile-headline-sections =
    { $count ->
        [0] no sections
        [one] 1 section
       *[other] { $n } sections
    }
profile-headline-sitemaps =
    { $count ->
        [one] 1 sitemap file
       *[other] { $n } sitemap files
    }
profile-more =
    { $count ->
        [one] and 1 more
       *[other] and { $n } more
    }
profile-none-detected = none detected
profile-scope = Size (sitemap, all URLs)
profile-scope-urls = Distinct URLs
profile-scope-not-counted = Not counted
profile-scope-not-counted-value = { $duplicates } duplicates, { $invalid } invalid, { $outside } outside { $base }
profile-scope-languages = Languages (path prefix)
profile-scope-dated = URLs with a date in the path
profile-scope-media = Media in the sitemap
profile-scope-media-none = no image, video or news entries
profile-scope-media-value = { $images } images on { $with } URLs, { $videos } videos, { $news } news entries
profile-scope-lastmod = Last modified (lastmod)
profile-scope-lastmod-value = newest { $newest }, oldest { $oldest } ({ $dated } of { $entries } entries dated)
profile-scope-lastmod-none = not given
profile-scope-recent = Changed in the last 30 / 365 days
profile-scope-recent-value = { $d30 } / { $d365 } URLs
profile-scope-per-year = lastmod by year
profile-sections = Sections (from the URL paths)
profile-section-dated = Date permalinks (/YYYY/…)
profile-section-unclustered = Single pages and small groups
profile-col-section = Section
profile-col-urls = URLs
profile-col-newest = Newest lastmod
profile-sitemaps = Sitemap files
profile-col-file = File
profile-col-kind = Kind (from the file name)
profile-sitemap-kind-posts = posts
profile-sitemap-kind-pages = pages
profile-sitemap-kind-products = products
profile-sitemap-kind-archives = archives
profile-sitemap-kind-authors = authors
profile-sitemap-kind-images = images
profile-sitemap-kind-videos = videos
profile-sitemap-kind-news = news
profile-sitemap-kind-other = other
profile-sample = Sample (browser)
profile-sample-method = Selection
profile-sample-method-cluster_spread = spread across the sections, home page first
profile-sample-method-first_n = first URLs of the sitemap (fewer than two sections detected)
profile-sample-pages = Pages
profile-sample-pages-value = { $profiled } of { $selected } selected pages read (sample size { $requested })
profile-sample-failed = Not read
profile-stack = Tooling (sample)
profile-stack-no-sample = No sample page could be read, so the tooling is unknown.
profile-stack-classification = Built as { $kind }: { $name } (confidence { $confidence }, seen on { $pages } of { $total } sample pages).
profile-stack-unclassified = No content management system, site builder, shop, generator or framework recognized on the sample pages. A site without fingerprints is not necessarily static.
profile-kind-content_management = a content management system
profile-kind-site_builder = a site builder
profile-kind-hosted_shop = a hosted shop
profile-kind-statically_generated = a statically generated site
profile-kind-application_framework = an application framework
profile-confidence-high = high
profile-confidence-medium = medium
profile-confidence-low = low
profile-col-technology = Technology
profile-col-category = Category
profile-col-pages = Pages
profile-col-confidence = Confidence
profile-col-evidence = Evidence
profile-category-cms = CMS
profile-category-site_builder = Site builder
profile-category-static_site_generator = Static site generator
profile-category-framework = Framework
profile-category-ecommerce = Shop system
profile-category-hosting = Hosting
profile-category-cdn = CDN
profile-category-server = Web server
profile-libraries = JS libraries (in-page, pages)
profile-content = Content types
profile-blog = Blog or news
profile-blog-high = likely ({ $signals })
profile-blog-medium = possible ({ $signals })
profile-blog-none = no signal (posts sitemap, dated URLs, feed, article markup); a blog without them is not recognized
profile-blog-signal-posts-sitemap =
    { $count ->
        [one] posts sitemap with 1 URL
       *[other] posts sitemap with { $n } URLs
    }
profile-blog-signal-dated-paths =
    { $count ->
        [one] 1 URL with a date in the path
       *[other] { $n } URLs with a date in the path
    }
profile-blog-signal-feed =
    { $count ->
        [one] feed linked on 1 sample page
       *[other] feed linked on { $n } sample pages
    }
profile-blog-signal-article-schema =
    { $count ->
        [one] article markup on 1 sample page
       *[other] article markup on { $n } sample pages
    }
profile-schema-types = Structured data (JSON-LD types, pages)
profile-media = Media share (sample)
profile-media-images = Images per page
profile-media-images-value = { $images } image elements on average (over { $pages } pages)
profile-media-text = Visible text per page
profile-media-text-value = { $chars } characters on average
profile-media-share = Share of loaded bytes
profile-media-share-value = { $percent } % images ({ $images } of { $total } over { $pages } pages)
profile-media-share-none = not measured
profile-media-lazy = Lazy images not loaded
profile-media-lazy-value =
    { $count ->
        [one] 1 image did not load in the scroll pass; its bytes are missing
       *[other] { $n } images did not load in the scroll pass; their bytes are missing
    }
profile-media-sitemap-images = Sitemap images per URL
profile-estimate = Estimate, not a measurement: about { $total } for all { $urls } URLs ({ $average } per page on average, from { $pages } sample pages).
profile-limits = Limits
profile-limit-1 = Size, sections, languages and lastmod cover what the sitemap lists; pages missing from it are not counted.
profile-limit-2 = Tooling, content types and media share hold for the sample pages only, not for the pages left out.
profile-limit-3 = Tooling is recognized from fingerprints (generator, asset paths, response headers, in-page globals). A heavily cached content management system without them can look static; every recognition carries a confidence.
profile-limit-4 = Blogs and sections are recognized by structure, not by meaning: an undated /news/ section without a feed or markup stays unclassified.
profile-limit-5 = Bytes as the browser's Resource Timing reports them, after one scroll pass that loads the lazy images (at most four seconds per page): resources from other origins without Timing-Allow-Origin count with zero bytes.
