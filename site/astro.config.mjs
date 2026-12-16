// @ts-check
import { readFileSync } from 'node:fs';
import casoonPages from '@casoon/pages-theme';
import { defineConfig } from 'astro/config';

// The crate version is the single source; the header badge follows Cargo.toml.
const cargoToml = readFileSync(new URL('../Cargo.toml', import.meta.url), 'utf8');
const version = cargoToml.match(/^version = "([^"]+)"/m)?.[1];
if (!version) throw new Error('version not found in ../Cargo.toml');

// Project page: https://casoon.github.io/auditmysite/ — `base` is the GitHub Pages path.
export default defineConfig({
  site: 'https://casoon.github.io',
  base: '/auditmysite/',
  integrations: [
    casoonPages({
      name: 'auditmysite',
      casoon: { path: '/barrierefreiheit/', label: 'Barrierefreiheit' },
      description:
        'WCAG 2.2 AA accessibility and website audits of rendered pages via the Chrome DevTools Protocol. JSON and PDF reports, PDF in German and English.',
      tagline: 'WCAG audits in a real browser',
      repo: 'casoon/auditmysite',
      version,
      license: 'MIT',
      packages: [
        { label: 'crates.io', href: 'https://crates.io/crates/auditmysite' },
        { label: 'docs.rs', href: 'https://docs.rs/auditmysite' },
        { label: 'GitHub Releases', href: 'https://github.com/casoon/auditmysite/releases' },
      ],
      // Public accessibility rankings built with auditmysite.
      // The theme's `nav` takes one absolute URL per entry, not one per language: Motivation
      // points to the English page, whose language switch leads to /de/motivation/.
      nav: [
        { label: 'Motivation', href: 'https://casoon.github.io/auditmysite/motivation/' },
        { label: 'Rankings', href: 'https://rankinglab.casoon.dev/' },
      ],
      docsGroups: {
        'getting-started': 'Getting started',
        guides: 'Guides',
        concepts: 'Concepts',
        reference: 'Reference',
      },
      // ../CHANGELOG.md (Keep a Changelog) is the default changelog source; the
      // detailed development log is docs/reference/development-history.md.
    }),
  ],
});
