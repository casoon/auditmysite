# Texts of the single PDF's page sections (`output::pdf::single_report`,
# `single-report-*`), #936: the part dividers, the management summary, the
# findings classification and matrix, the appendix with its manual-review
# notes, the recognized structural patterns and the dual viewport summary.
# Which message applies, the thresholds and how lists are joined stay in Rust.
# The severity labels, the accessibility rating title, verdict words and reasons,
# the module names and the column headers "Priority", "Occurrences" and
# "Effort" are messages of report.ftl.

## Part dividers
single-report-part-eyebrow = TEIL { $part } VON 3
single-report-part-eyebrow-appendix = TEIL 3 VON 3 · TECHNISCHER ANHANG

## Management summary
single-report-scope-line = Geprüft: 1 URL · Desktop und Mobile · kein Website-Crawl
single-report-management-title = Management-Sicht
single-report-management-intro = Gesamtstatus, Hauptrisiken, wichtigste Maßnahmen und Hebel auf einen Blick.
single-report-management-eyebrow = MANAGEMENT-SUMMARY
single-report-wcag-occurrences = WCAG-Vorkommen
single-report-occurrences-definition = Vorkommen = einzelne betroffene Elemente, nicht die Anzahl unterschiedlicher Regeln — die vollständige Aufschlüsselung steht im JSON-Report.
# $warnings_text and $manual_text are the count-heuristic-warnings and
# count-manual-points messages of report.ftl.
single-report-status-title = Prüfstatus
single-report-status-score = Automatisierter Befund-Score
single-report-status-score-value = { $score }/100 — nur aus bestätigten Verstößen abgeleitet
single-report-status-violations = Bestätigte Verstöße
single-report-status-violations-value = { $count ->
        [one] 1 Vorkommen
       *[other] { $count } Vorkommen
    } — die einzige Zahl, die in den Score eingeht
single-report-status-warnings = Heuristische Warnungen
single-report-status-warnings-value = { $count } — wahrscheinliche Barrieren, nicht im Score
single-report-status-manual = Manuell zu bestätigen
single-report-status-manual-value = { $count } auf dieser Seite, nicht im Score; weitere { $manual_only } WCAG-Kriterien lassen sich nur manuell prüfen (Anhang)
single-report-status-manual-value-summary = { $count } auf dieser Seite, nicht im Score; weitere { $manual_only } WCAG-Kriterien lassen sich nur manuell prüfen (im Standard-Bericht aufgeführt)
single-report-status-criteria = Kriterien mit automatisierten Ansätzen
single-report-status-criteria-value = { $checked } von { $supported } unterstützten A/AA-Kriterien in diesem Lauf ausgeführt (vom Werkzeug unterstützt: { $supported } von { $total } WCAG-2.2-A/AA-Kriterien) — oft nur Teile eines Kriteriums
single-report-status-blind-spots = Kritische blinde Flecken (manuell prüfen)
single-report-status-blind-spots-value = 2.3.1 Blitzen/Flackern (Anfallsrisiko), 1.2.2/1.2.4/1.2.5 Untertitel & Audiodeskription, 1.4.5 Text in Bildern, 2.1.2 vollständige Tastaturfallen-Prüfung, 3.3.4 Fehlervermeidung bei Absenden
single-report-status-conformance = Volle WCAG-Konformität ist nicht nachgewiesen: Ein automatisierter Lauf kann sie unabhängig vom Score nicht belegen.
single-report-overall-verdict = Gesamturteil
single-report-audit-quality = Audit-Qualität
single-report-coverage = Prüfabdeckung
single-report-quality-profile = Qualitätsprofil

## Quick report
single-report-quick-title = Schnellbericht
single-report-quick-intro = Ein erster Blick auf eine Seite: Ergebnis, Prüfstatus, die wichtigsten Befunde und der Weg zu den ausführlichen Berichten.
single-report-quick-eyebrow = SCHNELLBERICHT
single-report-quick-next-step-title = Nächster Schritt
single-report-quick-next-step = Beginnen Sie mit dem ersten Schritt oben. Der Management-Bericht (--report-level executive) ergänzt Score-Treiber, Problemprofil und Risiken; der Standard-Bericht liefert die Ursachenanalyse, jeden Befund mit Lösung und die Moduldetails.

## Indicator module dashboards
single-report-dashboard-strong = Was besonders gut funktioniert
single-report-dashboard-weak = Wo sich Optimierung lohnt
single-report-dashboard-good-but-gated = Abgeleitete Indikatoren ohne Auffälligkeit: { $modules }. Dennoch zeigt dieser Report an anderer Stelle Barrieren mit Handlungsbedarf (Bedienbarkeit, mögliche Rechtsrelevanz) — siehe Management-Zusammenfassung.
single-report-dashboard-all-good = Abgeleitete Indikatoren ohne vorrangigen Optimierungsbedarf: { $modules }.

## Accessibility rating
single-report-rating-body = { $rating } — automatisierte Prüfung { $verdict }.
single-report-rating-provisional = Dieser Lauf ist nicht vollständig durchgelaufen; die Einstufung ist daher vorläufig und beschreibt nur den erfolgreich gemessenen Umfang.
single-report-rating-note = Die Einstufung beschreibt den Barrierefreiheitswert im automatisierten Prüfumfang; sie ist kein Konformitätsnachweis.

## Risks and strengths
single-report-risks-none = Keine prioritären Risiken im automatisierten Prüfumfang erkannt. Diese Einschätzung bezieht sich ausschließlich auf den automatisierten Prüfumfang ({ $automated } von ca. { $total } testbaren WCAG-2.2-AA-Kriterien); Kriterien mit manuellem Prüfbedarf sind im Anhang aufgeführt.
single-report-risks-none-summary = Keine prioritären Risiken im automatisierten Prüfumfang erkannt. Diese Einschätzung bezieht sich ausschließlich auf den automatisierten Prüfumfang ({ $automated } von ca. { $total } testbaren WCAG-2.2-AA-Kriterien); Kriterien mit manuellem Prüfbedarf sind im Standard-Bericht aufgeführt.
single-report-risks-title = Wichtigste Risiken
single-report-risks-title-count = Wichtigste Risiken ({ $count } erkannt)
single-report-strengths-title = Stärken im geprüften Umfang

## Key measures
single-report-measures-title = Wichtigste Befunde
single-report-measures-none = Keine dringenden Maßnahmen erforderlich.
single-report-decision-line = { $index }. { $id } · { $title } · { $reach } · Priorität { $priority }
single-report-decision-line-reach-in-title = { $index }. { $id } · { $title } · Priorität { $priority }
single-report-decision-reach = { $count ->
        [one] 1 Vorkommen
       *[other] { $count } Vorkommen
    }
single-report-measure-more = (+{ $count } weitere gleicher Art)

single-report-first-step-title = Ergebnis und erster Schritt
single-report-first-step-none = Kein bestätigtes WCAG-Vorkommen im automatisierten Prüfumfang.
single-report-first-step-result = { $total ->
        [one] 1 bestätigtes WCAG-Vorkommen
       *[other] { $total } bestätigte WCAG-Vorkommen
    } auf dieser Seite, davon { $severe } kritisch oder hoch.
single-report-first-step-action = Erster Schritt: { $subject }.

## Findings
single-report-findings-title = Klassifizierung der Befunde
single-report-findings-intro = Alle technischen Befunde, getrennt nach systemischen Komponentenfehlern und Einzelfällen.
single-report-findings-eyebrow = BEFUNDE
single-report-strip-systemic-mandatory = Systemisch (Pflicht)
single-report-strip-systemic-optimization = Systemisch (Optimierung)
single-report-strip-local-mandatory = Lokal (Pflicht)
single-report-strip-local-optimization = Lokal (Optimierung)
single-report-matrix-title = Befundmatrix
single-report-matrix-intro = Eine Zeile je Regelgruppe, sortiert nach Priorität – als Überblick zur Priorisierung, bevor die Detailkarten unten jede Zeile vertiefen.
single-report-matrix-col-finding = Befund
single-report-matrix-systemic = Systemisch · { $count }
single-report-matrix-local = Lokal · { $count }
# $more is the count-more-findings message of report.ftl.
single-report-matrix-more = In den Detailkarten unten aufgeführt: { $more }.
single-report-systemic-mandatory-title = Systemische Template- & Komponentenfehler (WCAG A/AA)
single-report-systemic-mandatory-intro = Dieses Muster deutet auf eine wiederverwendete Komponente oder Vorlage hin — bestätigt ist das erst mit Belegen von weiteren Seiten. Eine zentrale Behebung würde die Ursache voraussichtlich auch auf anderen Seiten mit demselben Muster beheben.
single-report-systemic-mandatory-eyebrow = SYSTEMISCHE PFLICHT
single-report-systemic-optimization-title = Systemische Qualitäts- & SEO-Optimierungen
single-report-systemic-optimization-intro = Diese Empfehlungen wiederholen sich innerhalb dieser einen Seite, was auf eine gemeinsame Vorlage hindeutet — bestätigt ist das erst nach Prüfung weiterer Seiten.
single-report-systemic-optimization-eyebrow = SYSTEMISCHE OPTIMIERUNG
single-report-local-mandatory-title = Einzelfälle & Redaktionelle Befunde (WCAG A/AA)
single-report-local-mandatory-intro = Punktuelle Barrieren, die nur einzelne Seiten, spezifische Bilder oder redaktionelle Texte betreffen und meist individuell behoben werden müssen.
single-report-local-mandatory-eyebrow = LOKALE PFLICHT
single-report-local-optimization-title = Ergänzende Qualitäts- & SEO-Empfehlungen
single-report-local-optimization-intro = Ergänzende Empfehlungen zur Verbesserung der Ladezeiten, Suchmaschinenoptimierung und Benutzerfreundlichkeit auf bestimmten Seiten.
single-report-local-optimization-eyebrow = LOKALE OPTIMIERUNG

## Appendix
single-report-appendix-title = Anhang & Methodik
single-report-appendix-intro = Prüfumfang, Methodik, WCAG-Coverage und Audit-Daten.
single-report-appendix-elements-affected = { $count ->
        [one] { $count } Element betroffen
       *[other] { $count } Elemente betroffen
    }
single-report-appendix-selectors = Selektoren: { $list }
single-report-appendix-eyebrow = ANHANG
single-report-manual-only-title = Strukturell nur manuell prüfbare Kriterien
single-report-manual-only-focus-order = 2.4.3 · Fokusreihenfolge
single-report-manual-only-focus-order-text = Ob die technische Fokusreihenfolge inhaltlich sinnvoll ist, hängt vom Seitenaufbau ab und lässt sich nicht automatisiert bewerten.
single-report-manual-only-error-identification = 3.3.1 · Fehlerkennzeichnung
single-report-manual-only-error-identification-text = Ob eine Fehlermeldung für Menschen tatsächlich verständlich ist, ist eine inhaltliche Frage und kein struktureller Check.
single-report-manual-only-reflow = 1.4.4 / 1.4.10 · Textgröße & Reflow
single-report-manual-only-reflow-text = Ob die Seite bei 400 % Zoom praktisch bedienbar bleibt, geht über die technische Reflow-Struktur hinaus und erfordert eine manuelle Prüfung.
single-report-manual-only-non-text = 1.1.1 · Nicht-Text-Inhalte
single-report-manual-only-non-text-text = Ob ein Alternativtext den Bildinhalt korrekt beschreibt, kann nur ein Mensch beurteilen; automatisiert prüfbar ist nur, ob überhaupt ein Alternativtext vorhanden ist.
single-report-manual-only-media = 1.2.1 / 1.2.2 · Zeitbasierte Medien
single-report-manual-only-media-text = Ob eine Untertitel- oder Transkript-Zusammenfassung den Videoinhalt inhaltlich korrekt wiedergibt, lässt sich nicht automatisiert prüfen.
single-report-manual-review = Manuelle Prüfung
single-report-manual-review-fallback = Dieses Kriterium manuell an der gerenderten Seite prüfen.
single-report-warning = Hinweis
single-report-warning-fallback = Dieses heuristische Signal manuell bestätigen.
single-report-manual-and-heuristic-title = Manuelle Prüfpunkte und heuristische Hinweise
single-report-journey-coverage = Interaktive Abdeckung: { $completed } von { $attempted } versuchten Journeys abgeschlossen; { $failed } fehlgeschlagen, { $skipped } übersprungen{ $budget }.
single-report-journey-budget-exhausted = ; Budget ausgeschöpft
single-report-findings-list-title = Alle Vorkommen
single-report-findings-list-intro = Rohdaten des Audits und die vollständige Liste aller erkannten Verstöße.
single-report-audit-data-title = Rohdaten des Audits
single-report-audit-data-intro = Kennzahlen des Audits; die vollständige Befundliste steht im begleitenden JSON-Report.
single-report-json-note = Der begleitende JSON-Report enthält die vollständige maschinenlesbare Fehlerliste mit Selektoren, Vorkommen und allen Detaildaten für automatisierte Weiterverarbeitung.
single-report-json-note-title = Rohdaten & Weiterverarbeitung

## Recognized structural patterns
single-report-patterns-title = Erkannte Strukturmuster
single-report-pattern-strong = Stark
single-report-pattern-present = Vorhanden
single-report-patterns-panel-title = Im Barrierefreiheitsbaum erkannt, ohne Interaktionstest

## Dual viewport summary
single-report-dual-title = Dual-Viewport-Zusammenfassung
single-report-dual-desktop = Barrierefreiheit - Desktop
single-report-dual-mobile = Barrierefreiheit - Mobile
single-report-dual-overall = Barrierefreiheit - Gesamt
single-report-dual-weighted = 70/30 gewichtet
single-report-dual-weighted-capped = 70/30 gewichtet ({ $weighted }), gedeckelt
single-report-dual-cap-note = Der gewichtete Wert von { $weighted } wird wegen der schwersten Befunde auf { $score } gesenkt (Score-Deckelung).
single-report-preview = Vorschau
single-report-preview-captured = Erfasst
single-report-screenshot-failed = Screenshot-Erfassung fehlgeschlagen: { $reason }
single-report-dual-occurrences = WCAG-Vorkommen vor der ansichtsübergreifenden Zusammenführung: { $desktop } auf Desktop und { $mobile } auf Mobile. Die normalisierte gemeinsame Befundliste enthält { $combined } Vorkommen; diese Anzahl dient Evidenz und Maßnahmenplanung, nicht als dritter Score.
single-report-dual-explanation = Jeder Barrierefreiheitswert bewertet Schwere und Vielfalt der automatisiert erkannten WCAG-Befunde seiner Ansicht; 100 bedeutet, dass im automatisierten Prüfumfang kein Problem erkannt wurde. Niedrigere Werte bedeuten höheren Handlungsdruck. { $occurrence_context }Der ausgewiesene Barrierefreiheits-Gesamtwert wird mit 70 % Mobile und 30 % Desktop berechnet. { $cap_note }Eine Barriere, die nur in einer der beiden Ansichten auftritt, zählt in Befundliste, Urteil und Score-Deckelung trotzdem in voller Stärke.

## AI & Trust chapter
