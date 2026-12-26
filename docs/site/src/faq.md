# FAQ

## How is ERPX licensed?

ERPX-owned current source code and documentation are authorized under Apache-2.0 by the project owner, as recorded in `LICENSE`, `NOTICE`, and `docs/community/LICENSING.md`. Third-party code, fonts, and media retain their own notices and terms. Application workspaces remain private to prevent accidental package publication, which does not restrict the rights grant.

The archived Rust workspace declared a proprietary license. The current grant must not be presented as automatically relicensing every historical snapshot. The provenance register in `docs/community/provenance.json` is an incomplete inventory and is not a public-release approval.

## Is ERPX released?

No. There is no community production release and no published stable support window yet. ERPX is a Foundation work in progress migrating from Next.js and TypeScript to Rust and Dioxus. See [Release Notes](release-notes.md) and [Roadmap](roadmap.md).

## What is the difference between Community and Enterprise?

Community code lives in this repository. Enterprise offerings stay in a separate repository that calls only the public Community API. Community includes consolidated reporting, branch deep links, LAN sharing, and same-company transactions across servers. Cross-company automation is Enterprise even on a shared database.

## Is there a CLA or copyright assignment?

No. There is no project-specific copyright assignment and no CLA. Contributions use a Developer Certificate of Origin sign-off with `git commit -s`. See [Contributing](contributing.md).

## Can I run ERPX without Docker?

The supported public path today is the Foundation Dev Container, which needs a Git checkout and a Docker engine with Compose. Native macOS toolchains are for tasks that genuinely require Apple frameworks, with separate build output. Product installers without the container are planned. See [Installation](installation.md).

## Which products are finished?

None are called finished on this site yet. A product counts as supported only after scope, standalone use, Shell integration, correctness for allowed and denied roles, and release review. Presence in `products/` or a Rust UI crate alone does not prove migration. See [Products](products.md).

## How does AI fit in?

AI may create supplementary menus, forms, and extension data only. It cannot replace main screens, change core commands, approve, post, or pay in your place. Providers receive only per-field-permitted schema and fictitious data. Publishing is always a human action. See [Extensions and AI](extensions-ai.md).

## Who owns the roadmap?

The task register in this repository is the engineering source of truth. The public organization project mirrors the phases for community visibility, and GitHub status alone never certifies completion. Only approved public Community fields may be published, after rechecking against the register. See [Roadmap](roadmap.md).

## How do I report a security problem?

Use GitHub private vulnerability reporting on this repository. Never put exploits, credentials, customer records, or private logs in a public issue. See [Security](security.md).

## Where is the business vocabulary defined?

`CONTEXT.md` defines business language independent of implementation, and `CONTEXT-MAP.md` defines ownership boundaries and shared contracts. Delivery scope and status belong to the production plan and the task register, not to the glossary.
