# Texte von `auditmysite profile` (#1291): Tabelle und PDF des Website-Profils, `output::profile`.
profile-title = Website-Profil: { $host }
profile-run-url = URL
profile-run-sitemap = Sitemap
profile-run-date = Datum
profile-run-tool = Werkzeug
profile-headline-urls =
    { $count ->
        [one] 1 URL in der Sitemap
       *[other] { $n } URLs in der Sitemap
    }
profile-headline-sections =
    { $count ->
        [0] keine Bereiche
        [one] 1 Bereich
       *[other] { $n } Bereiche
    }
profile-headline-sitemaps =
    { $count ->
        [one] 1 Sitemap-Datei
       *[other] { $n } Sitemap-Dateien
    }
profile-more =
    { $count ->
        [one] und 1 weiterer Eintrag
       *[other] und { $n } weitere Einträge
    }
profile-none-detected = keine erkannt
profile-scope = Umfang (Sitemap, alle URLs)
profile-scope-urls = Verschiedene URLs
profile-scope-not-counted = Nicht gezählt
profile-scope-not-counted-value = { $duplicates } doppelt, { $invalid } ungültig, { $outside } außerhalb von { $base }
profile-scope-languages = Sprachen (Pfadpräfix)
profile-scope-dated = URLs mit Datum im Pfad
profile-scope-media = Medien in der Sitemap
profile-scope-media-none = keine Bild-, Video- oder News-Einträge
profile-scope-media-value = { $images } Bilder auf { $with } URLs, { $videos } Videos, { $news } News-Einträge
profile-scope-lastmod = Letzte Änderung (lastmod)
profile-scope-lastmod-value = neueste { $newest }, älteste { $oldest } ({ $dated } von { $entries } Einträgen datiert)
profile-scope-lastmod-none = nicht angegeben
profile-scope-recent = Geändert in den letzten 30 / 365 Tagen
profile-scope-recent-value = { $d30 } / { $d365 } URLs
profile-scope-per-year = lastmod nach Jahr
profile-sections = Bereiche (aus den URL-Pfaden)
profile-section-dated = Datums-Permalinks (/JJJJ/…)
profile-section-unclustered = Einzelseiten und kleine Gruppen
profile-col-section = Bereich
profile-col-urls = URLs
profile-col-newest = Neuestes lastmod
profile-sitemaps = Sitemap-Dateien
profile-col-file = Datei
profile-col-kind = Art (aus dem Dateinamen)
profile-sitemap-kind-posts = Beiträge
profile-sitemap-kind-pages = Seiten
profile-sitemap-kind-products = Produkte
profile-sitemap-kind-archives = Archive
profile-sitemap-kind-authors = Autoren
profile-sitemap-kind-images = Bilder
profile-sitemap-kind-videos = Videos
profile-sitemap-kind-news = News
profile-sitemap-kind-other = sonstige
profile-sample = Stichprobe (Browser)
profile-sample-method = Auswahl
profile-sample-method-cluster_spread = über die Bereiche verteilt, Startseite zuerst
profile-sample-method-first_n = erste URLs der Sitemap (weniger als zwei Bereiche erkannt)
profile-sample-pages = Seiten
profile-sample-pages-value = { $profiled } von { $selected } ausgewählten Seiten gelesen (Stichprobengröße { $requested })
profile-sample-failed = Nicht gelesen
profile-stack = Technik (Stichprobe)
profile-stack-no-sample = Keine Seite der Stichprobe konnte gelesen werden; die Technik ist daher unbekannt.
profile-stack-classification = Gebaut als { $kind }: { $name } (Sicherheit { $confidence }, auf { $pages } von { $total } Seiten der Stichprobe erkannt).
profile-stack-unclassified = Auf den Seiten der Stichprobe wurde kein Content-Management-System, Baukasten, Shop, Generator oder Framework erkannt. Eine Website ohne Fingerabdrücke ist nicht zwingend statisch.
profile-kind-content_management = Content-Management-System
profile-kind-site_builder = Website-Baukasten
profile-kind-hosted_shop = gehosteter Shop
profile-kind-statically_generated = statisch generierte Website
profile-kind-application_framework = Anwendungs-Framework
profile-confidence-high = hoch
profile-confidence-medium = mittel
profile-confidence-low = niedrig
profile-col-technology = Technik
profile-col-category = Kategorie
profile-col-pages = Seiten
profile-col-confidence = Sicherheit
profile-col-evidence = Beleg
profile-category-cms = CMS
profile-category-site_builder = Baukasten
profile-category-static_site_generator = Static-Site-Generator
profile-category-framework = Framework
profile-category-ecommerce = Shopsystem
profile-category-hosting = Hosting
profile-category-cdn = CDN
profile-category-server = Webserver
profile-libraries = JS-Bibliotheken (auf der Seite, Seiten)
profile-content = Inhaltsarten
profile-blog = Blog oder News
profile-blog-high = wahrscheinlich ({ $signals })
profile-blog-medium = möglich ({ $signals })
profile-blog-none = kein Signal (Beitrags-Sitemap, datierte URLs, Feed, Artikel-Auszeichnung); ein Blog ohne diese wird nicht erkannt
profile-blog-signal-posts-sitemap =
    { $count ->
        [one] Beitrags-Sitemap mit 1 URL
       *[other] Beitrags-Sitemap mit { $n } URLs
    }
profile-blog-signal-dated-paths =
    { $count ->
        [one] 1 URL mit Datum im Pfad
       *[other] { $n } URLs mit Datum im Pfad
    }
profile-blog-signal-feed =
    { $count ->
        [one] Feed auf 1 Seite der Stichprobe verlinkt
       *[other] Feed auf { $n } Seiten der Stichprobe verlinkt
    }
profile-blog-signal-article-schema =
    { $count ->
        [one] Artikel-Auszeichnung auf 1 Seite der Stichprobe
       *[other] Artikel-Auszeichnung auf { $n } Seiten der Stichprobe
    }
profile-schema-types = Strukturierte Daten (JSON-LD-Typen, Seiten)
profile-media = Medienanteil (Stichprobe)
profile-media-images = Bilder je Seite
profile-media-images-value = durchschnittlich { $images } Bildelemente (über { $pages } Seiten)
profile-media-text = Sichtbarer Text je Seite
profile-media-text-value = durchschnittlich { $chars } Zeichen
profile-media-share = Anteil an den geladenen Bytes
profile-media-share-value = { $percent } % Bilder ({ $images } von { $total } über { $pages } Seiten)
profile-media-share-none = nicht gemessen
profile-media-lazy = Nicht geladene Lazy-Bilder
profile-media-lazy-value =
    { $count ->
        [one] 1 Bild lud im Scrolldurchgang nicht; seine Bytes fehlen
       *[other] { $n } Bilder luden im Scrolldurchgang nicht; ihre Bytes fehlen
    }
profile-media-sitemap-images = Sitemap-Bilder je URL
profile-estimate = Schätzung, keine Messung: etwa { $total } für alle { $urls } URLs (durchschnittlich { $average } je Seite, aus { $pages } Seiten der Stichprobe).
profile-limits = Grenzen
profile-limit-1 = Umfang, Bereiche, Sprachen und lastmod umfassen, was die Sitemap auflistet; Seiten, die dort fehlen, werden nicht gezählt.
profile-limit-2 = Technik, Inhaltsarten und Medienanteil gelten nur für die Seiten der Stichprobe, nicht für die übrigen Seiten.
profile-limit-3 = Technik wird an Fingerabdrücken erkannt (Generator, Asset-Pfade, Antwort-Header, globale Objekte der Seite). Ein stark gecachtes Content-Management-System ohne diese kann statisch wirken; jede Erkennung trägt eine Sicherheit.
profile-limit-4 = Blogs und Bereiche werden an der Struktur erkannt, nicht an der Bedeutung: Ein undatierter Bereich /news/ ohne Feed oder Auszeichnung bleibt unklassifiziert.
profile-limit-5 = Bytes, wie sie die Resource-Timing-Messung des Browsers meldet, nach einem Scrolldurchgang, der die Lazy-Bilder lädt (höchstens vier Sekunden je Seite): Ressourcen fremder Herkunft ohne Timing-Allow-Origin zählen mit null Bytes.
