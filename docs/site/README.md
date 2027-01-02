# ERPX documentation site

Public mdBook documentation for ERPX. Functionality that is not yet delivered is marked as planned on each page. This site is a skeleton: starter pages summarize repository sources that are approved for public reuse and link readers back to the source of truth in this repository.

## Build and serve

Run these commands inside the Foundation Dev Container workspace, from the repository root:

```sh
cargo install mdbook --locked
mdbook serve docs/site
```

To produce static output instead:

```sh
mdbook build docs/site
```

Output is written to `docs/site/book/` and is ignored by Git through `docs/site/.gitignore`. Serve the built output with any static file server, or use `mdbook serve` during drafting. Search is enabled in `book.toml`, and both light and dark themes are supported.

## Authoring rules

- Write only under `docs/site/` for site changes. Keep source pages in `docs/site/src/`.
- Reuse only public material listed in the allowlist in `docs/community/discovery.md`. When in doubt, summarize and point to the repository source instead of copying.
- Never copy private operational content: no hostnames, credentials, customer data, operational logs, or agent transcripts.
- Keep all prose in English. Add no comments in TOML, CSS, or Markdown sources.
- Mark planned or incomplete functionality as planned at the top of its page, and link new pages from `src/SUMMARY.md`.
- Align visual changes with Horizon plus Pulse: Electric Blue `#2F69F5`, Pulse type and spacing tokens, visible focus, reduced-motion support, and readable light and dark themes. The theme source of truth is `platform/ui/src/foundation.css` in this repository.
- Review generated output after editing its source. Do not edit generated files by hand.

## Structure

`src/SUMMARY.md` holds Getting Started, Installation, Products, User Guide, Self-Hosting, Development, Architecture, API Reference, Extensions and AI, Security, Contributing, Roadmap, Release Notes, Architecture Decisions, and FAQ, plus the Introduction. Theme overrides live in `theme/custom.css`.
