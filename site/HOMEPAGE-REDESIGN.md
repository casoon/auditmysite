# Startseite: neue Inhaltskomponenten — Anleitung

Stand: 16. November 2026 · Status: Vorschlag, noch nicht abgenommen · betrifft `site/src/pages/index.astro`

Diese Datei beschreibt, wie die Startseite der GitHub-Pages-Site (casoon.github.io/auditmysite)
von Kartenraster und lokal gestylten Abschnitten auf aufgelockerte, abwechselnde Inhaltsblöcke
umgestellt wird. Sie wird nicht veröffentlicht: die Site liest nur `../docs` und `src/pages`.

Dieselbe Umstellung läuft für opengrid; dort liegt die Schwester-Anleitung
(`opengrid/site/HOMEPAGE-REDESIGN.md`). Der Entwurf der Bausteine ist am Beispiel opengrid
gezeichnet (Design-Canvas, ein Artboard, 1440 px breit):
https://claude.ai/code/artifact/83574b86-90ba-4ab6-bdae-17ee5e6a554a

**Für auditmysite gibt es noch keinen eigenen Entwurf.** Der Zielaufbau unten ist die
Übertragung der Bausteine auf die heutigen Inhalte dieser Seite.

## Grundsatz: die Änderung kommt über das npm-Paket

**Die neuen Komponenten werden nicht in diesem Repository gebaut.** Sie gehören in das Theme
`@casoon/pages-theme` (Repo `casoon/pages-theme`), werden dort veröffentlicht und kommen hier
als Versionssprung in `site/package.json` an. Der Grund: Grundlayout und Bausteine teilen sich
alle CASOON-Projektseiten; eine Kopie unter `site/src/components/` liefe sofort auseinander.

Daraus folgt:

- In `auditmysite` ändert sich nur `site/package.json` (+ Lockfile) und
  `site/src/pages/index.astro`.
- Unter `site/src/components/` bleibt nur, was allein auditmysite bauen kann (`RuleCheck`).
  Keine Theme-Komponente wird dort nachgebaut oder überschrieben, auch nicht „vorläufig“.
- Kein lokales CSS in `index.astro`, das einen fehlenden Theme-Baustein ersetzt. Die Regeln
  `.ways`, `.demo` und `.limits` im `<style>`-Block entfallen mit dem Umbau.
- `Header`, `Hero`, `Install`, `Badges`, `Keymap`, `Quickstart`, `CodeBlock`,
  `ReleaseHighlights`, `Faq`, `Footer`, `Base.astro`, Tokens und Schriften bleiben unverändert.
- Die Regelseiten (`src/pages/rules`, `src/data/rules`) und die Showcase-Routen sind nicht
  betroffen.

## Reihenfolge

1. **Im Theme** (`casoon/pages-theme`): die Komponenten unten anlegen, exportieren,
   dokumentieren, hell und dunkel prüfen. Das geschieht einmal, für opengrid und auditmysite
   gemeinsam.
2. **Theme veröffentlichen**: ein Release mit allem — Korrekturen, fehlenden Bausteinen und
   neuen Komponenten (siehe „Ein Release mit allem“).
3. **Hier**: Issue anlegen, Branch, `@casoon/pages-theme` in `site/package.json` auf das neue
   Release heben, `pnpm install` in `site/`.
4. **Hier**: `index.astro` nach dem Abschnitt „Zielaufbau“ umstellen.
5. **Hier**: `pnpm build` und `pnpm type-check` in `site/`; die Seite hell, dunkel und bei
   390 px Breite ansehen.

Schritt 3–5 beginnen erst, wenn das Release aus Schritt 2 auf npm liegt.

## Ein Release mit allem (entschieden 16.11.2026)

Korrekturen, fehlende Bausteine und neue Komponenten kommen **zusammen in einem Release**
von `@casoon/pages-theme`, nicht gestaffelt. Die Sites heben die Version einmal an.

### Korrekturen an bestehenden Komponenten

Beobachtet auf casoon.github.io/auditmysite (Theme 0.12.8, 1440 px, helles Thema). Vor dem
Bauen gegen den aktuellen Stand des Themes prüfen; dunkles Thema und Handybreite sind nicht
geprüft.

| Komponente | Befund | Korrektur |
| --- | --- | --- |
| `Features` | Bei fünf Einträgen steht der fünfte allein in einer zweiten Zeile. | Spaltenzahl aus der Anzahl ableiten (5 → 3 + 2, 4 → 2 + 2) statt `auto-fit`. |
| `Features` | Lange Pfade (`docs/PARITY_CONTRACT.jsonc`) ragen aus der Karte. | `overflow-wrap: anywhere`; `body` als Inline-Markdown, damit Pfade als `code` gesetzt werden. |
| `Facts` | Die Zahlen stehen bei unterschiedlich langen Beschriftungen nicht auf einer Linie. | Zahl oben fest, Beschriftung darunter. |
| `Keymap` | Lange Tastenfolgen ragen aus der Karte. | Tasten unter die Beschriftung umbrechen lassen. |
| `Faq` | Bei ungerader Zahl bleibt ein leeres Feld im Rahmen. | Dann einspaltig, oder Spalten ohne gemeinsamen Rahmen. |
| `Quickstart` | Lange Befehle sind im Codeblock abgeschnitten. | Codespalte breiter als die Textspalte, oder Umbruch-Option für `CodeBlock`. |
| `ReleaseHighlights` | Sechs lange Einträge in kleiner Schrift ergeben eine Textwand. | Standard `max` auf 3; Einträge nach 2–3 Zeilen kürzen, Link zum Changelog. |
| alle Abschnitte | Überall dieselbe 50-px-Überschrift, nur `Quickstart` 30 px. | Zwei feste Stufen (Abschnitt / Unterabschnitt), per Prop wählbar. |
| alle Abschnitte | Abstände zwischen Abschnitten schwanken stark. | Ein Abstands-Token statt eigener Polster je Komponente. |

Änderungen an Standardwerten (`ReleaseHighlights max`, Überschriftenstufen, Abstände) wirken
auf alle Projektseiten; im Changelog des Themes nennen.

### Bausteine, die Sites heute lokal nachbauen

| Komponente | Zweck | ersetzt |
| --- | --- | --- |
| `Section` | Neutraler Abschnittsrahmen: Überschrift, Einleitung, Slot, Breite und Abstand aus dem Theme. | auditmysite `.ways`, `.demo`, `.limits`; opengrid `.how` |
| `Figure` | Bild mit Rahmen und Bildunterschrift, volle Abschnittsbreite oder neben Text. | auditmysite `.demo figure`; opengrid `.screenshot` |
| `Page` (Layout) | Schlichte Inhaltsseite: Breadcrumb, Titel, Einleitung, Breite; Tabellen und Überschriften wie in den Docs (`.cp-prose`). | auditmysite `rules/index.astro`, `rules/[...id].astro` |
| `SpecList` | Begriff/Wert-Zeilen in voller Breite. | Steckbrief der Regelseiten (`.facts`) |
| `Badge` (erweitert) | Status-Töne für Ergebnisklassen (z. B. Automatic / Hint only / Manual). | reiner Text in der Regeltabelle |

## Die neuen Komponenten (aus `@casoon/pages-theme`)

Maßgeblich ist, was das Theme-Release tatsächlich exportiert; die Tabelle gibt den Stand der
Planung wieder. Texte mit „Markdown“ nehmen die Inline-Auswahl des Themes (`` `code` ``,
`**fett**`, `[Text](url)`).

| Komponente | Zweck | Props / Slots |
| --- | --- | --- |
| `StatBand` | Kennzahlen als eine Zeile mit Haarlinien, direkt unter dem Hero. | `items: { value, label }[]`, `label?` |
| `SectionIntro` | Abschnittskopf: `h2` links, Einordnung rechts. | `title`, `lead` (Markdown), `eyebrow?` |
| `Split` | Text neben Medium, offen auf dem Grund, mit Index; im Wechsel links/rechts. | `title`, `lead`, `eyebrow?`, `index?`, `note?`, `points?: string[]`, `numbered?`, `links?`, `reverse?`; Standard-Slot = Medium |
| `FlowPanel` | Verzweigung: ein Start, 2–4 Wege, ein gemeinsames Ergebnis. | `start`, `paths[]`, `result?` |
| `BarCompare` | Messwerte als Balkenpaare. | `title`, `series`, `rows[]`, `facts?`; Slot = Fußnote |
| `ElementList` | Begriff in Mono + Erklärung als Zeilen mit Haarlinien. | `items: { term, body }[]` |
| `Showcase` | Dunkles Panel mit großem Bild oder Video. | `title`, `lead`, `eyebrow?`, `link?`; Slot = Medium |
| `Compare` | Vergleichstabelle, letzte Spalte hervorgehoben. | `columns`, `rows: { topic, other, own }[]` |
| `AudienceList` | Redaktionelle Liste: Überschrift links, Zeilen aus Begriff + Text. | `heading`, `items: { title, body }[]` |
| `Tradeoffs` | Abgesenktes Panel für ehrliche Grenzen. | `title`, `lead?`, `eyebrow?`, `items: string[]` (Markdown) |
| `CodeBlock` (erweitert) | Nummerierte Punkte am Zeilenende, passend zu `Split numbered`. | neue optionale Prop `marks?: { line, n }[]` |

## Zielaufbau von `index.astro`

| # | Baustein | Inhalt (Quelle: heutige Seite) | ersetzt |
| --- | --- | --- | --- |
| 1 | `Hero` + `Install` + `Badges` + Cast | unverändert | – |
| 2 | `StatBand` | 55 / 29 / 26 / 4, aus `docs/PARITY_CONTRACT.jsonc` gelesen (heute steht dort 30 / 25) | `Facts` |
| 3 | `SectionIntro` | neu zu schreiben, ein Satz zur Kernaussage „gerenderte Seite, nicht Quelltext“ | – |
| 4 | `Split index="01"` | „Chrome's accessibility tree, not a static guess“; Medium: ein zweiter Ausschnitt der Aufnahme (`castDemo`) oder ein `Terminal` | `Features` 1 |
| 5 | `Split index="02" reverse numbered` | „Honest WCAG coverage“; Medium: `CodeBlock marks` mit einem echten Ausschnitt `summary.wcag_coverage` aus einem Report | `Features` 2 |
| 6 | `Split index="03"` | „JSON contract, PDF for people“; Medium: Aufnahme einer PDF-Seite (DE oder EN) | `Features` 3 |
| 7 | `Split index="04" reverse` | „Single pages and whole sites“; Medium: `ElementList` der Wege (`<url>`, `--sitemap`, `--url-file`, `--crawl`, `--per-page-reports`) | `Features` 4 |
| 8 | `Showcase` | „Results from real audits“ mit der RankingLab-Aufnahme und dem Link | lokaler Abschnitt `.demo` |
| 9 | `AudienceList` | „Three ways to a report“: CLI, Studio, Report-Engine, Links im Text | lokaler Abschnitt `.ways` |
| 10 | `Keymap` | unverändert | – |
| 11 | `Quickstart` + `CodeBlock` | unverändert | – |
| 12 | `Tradeoffs` | „What an automated audit does not do“, sechs Einträge als `**Begriff.** Text` | lokaler Abschnitt `.limits` |
| 13 | `ReleaseHighlights`, `Faq` | unverändert | – |

Nicht eingeplant: `FlowPanel`, `BarCompare` und `Compare`. Die Seite hat dafür heute keinen
belegten Inhalt (keine Verzweigung, keine Messreihe, keine Vergleichstabelle); nichts dafür
erfinden.

### Was beim Umbau hier gilt

- **„Shared rules with barrierlab“** (`Features` 5) hat im Zielaufbau noch keinen Platz:
  entweder als fünfter `Split` (Medium: `ElementList` der Crates) oder als `note` im ersten.
  Entscheiden, nicht stillschweigend streichen.
- **Zahlen stimmen heute nicht überein.** `Facts` nennt 30 automatisierte und 25 manuelle
  Kriterien, die dritte FAQ-Antwort 29 und 26. `docs/PARITY_CONTRACT.jsonc` friert 29 und 26
  ein (Stand 16.11.2026), die FAQ stimmt also, `Facts` nicht. Beim Umbau die Werte im
  Frontmatter aus der Datei lesen statt von Hand eintragen.
- **Version im Cast-Titel.** Das Hero-Label nennt „auditmysite 1.7.0“, der Stand ist 2.0.2 —
  beim Anfassen prüfen, ob die Aufnahme erneuert werden soll.
- **Texte** wörtlich aus der heutigen Seite übernehmen. Neu zu schreiben sind nur die
  `SectionIntro` und die `Split`-Überschriften, soweit die heutigen Titel dafür zu lang sind.
- **Bilder.** Für Abschnitt 6 fehlt eine PDF-Aufnahme; unter `site/public/screens/` als WebP
  in 2x ablegen, mit Datum in der Bildunterschrift wie bei RankingLab.
- **Links** über `url()` aus `@casoon/pages-theme/url`, wie heute.
- **CHANGELOG.** Die Site ist keine nutzerseitige Änderung des Tools; ein Eintrag unter
  `[Unreleased]` ist dafür nicht nötig.

## Offen

- Ein eigener Entwurf für auditmysite (Canvas) steht aus; der Zielaufbau ist ein Vorschlag.
- Platz für „Shared rules with barrierlab“.
- Versionsnummer des Theme-Releases (Patch oder Minor; es kommen neue Exporte und geänderte
  Standardwerte dazu).

## Done when

- `site/package.json` zeigt auf ein veröffentlichtes `@casoon/pages-theme` mit den
  Komponenten; unter `site/src/components/` liegt keine Kopie davon.
- `index.astro` enthält keine Regeln mehr für `.ways`, `.demo`, `.limits`.
- `pnpm build` und `pnpm type-check` in `site/` laufen durch.
- Die Startseite hat hell und dunkel keinen Kontrastfehler und bei 390 px Breite keinen
  waagerechten Scrollbalken.
