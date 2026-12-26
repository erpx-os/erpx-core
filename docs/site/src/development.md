# Development

> **Status: Foundation workspace available.** The Linux workspace, pinned toolchain, and focused checks below work today. Broad verification is deferred to the final release gate, and deferred scope is never marked passed.

## Where work happens

Run repository work in the Foundation Linux workspace from [Installation](installation.md). Use the host only for necessary orchestration, secure transport, and genuinely native macOS tasks such as the Apple SDK or native windows. Document each exception. Add missing tools as minimal pinned shared layers, and measure image and cache growth when you do.

Keep the separate legacy demo apart. Its source lifecycle, services, and data are not the Foundation onboarding path, and neither path promotes uncommitted work in progress to evidence.

## Reuse before you write

Search in this order, and record what you reused:

1. Owning public exports and shared platform crates.
2. Other in-repo owners.
3. Maintained upstream libraries and frameworks.
4. New code only for a proven gap, behind a port or adapter.

Before adopting an upstream dependency, record its license, maintenance, security advisories, platform support including Web and native, and measured footprint. Never vendor, fork, or copy upstream code without maintainer approval. Default to one shared workspace version pin and one shared adapter in `platform/` for identical semantics. Product-local copies and per-crate version drift are defects.

## Make a focused change

- Keep business rules and committed calculations in the owning Rust backend. Frontend domains own interaction state, not a duplicate business authority.
- Preserve the `domain`, `application`, `adapters`, and explicit `public` boundaries. Depend on an owner's public facade and ports, never its implementation or tables.
- Separate commands from queries. Queries must not change business state.
- Put executable tests in their registered `tests/<lane>/<suite-owner>/` location. Keep fixtures fictional and helpers outside executable suite folders.
- Update the owning contract when behavior changes. Keep `docs/production-plan.md` as the sole active delivery plan and link new documentation from `docs/TOC.md`.
- Do not rewrite dated evidence, checksums, or historical acceptance statements to describe a new implementation.
- Write code only in source and test files. Add no comments. Express intent through names, types, small functions, and executable tests, and keep rationale in documentation and decisions.
- Disclose copied code, generated material, and relevant AI assistance. You remain responsible for understanding and testing what you submit.

## Checks

Run only the checks that cover the behavior and owner you changed:

```sh
bun run test:dev --app=<app-id>
bun run structure:check
bun run test:catalogue
bun run architecture:check
bun run docs:check
```

Rust changes additionally use the locked Cargo format, lint, and test commands for the affected crates. For a clean CI candidate, use `bun run test:ci --base=<sha> --head=<sha>` from the exact checked-out commit. Report skipped or unavailable provider and browser checks honestly. Do not run production acceptance as a daily development check, and do not bypass protections or replace failing checks with receipts from a different revision.

UI changes require inspecting the actual page through normal authentication with fictional accounts, at narrow, medium, and wide sizes, including keyboard focus, reduced motion, and loading, empty, error, and offline states.

## Local data rules

- Create private local configuration from `.env.example`, replace placeholders with generated values, and use separate disposable development databases.
- Never use an operator's saved credentials, production data, private manifests, or a live provider account to make a public contribution pass.
- Public-fork verification uses read-only permissions, public dependencies, disposable databases, and fictional accounts. It must not depend on deployment secrets or private hosts.

See [Contributing](contributing.md) for sign-off and review, and [Architecture](architecture.md) for boundaries.
