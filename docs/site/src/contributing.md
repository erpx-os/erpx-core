# Contributing

> **Status: Contributions welcome during migration.** Existing Next.js routes remain until their replacements pass verification. A foundation, a passing smoke test, or a historical receipt does not establish that a business owner has migrated.

## Start here

1. Set up the [Foundation Dev Container](installation.md). Use the separate Service Count quickstart in this repository to run an example with fictional data.
2. Trace a screen to its owner with `docs/find-the-code.md`, then run a focused test for that owner.
3. Read the business glossary in `CONTEXT.md` and the ownership boundaries in `CONTEXT-MAP.md` before changing behavior.
4. Write maintained engineering and community documentation in English. Preserve exact business names, source quotations, and immutable historical evidence.

Use issues for reproducible bugs and focused feature proposals. Open a proposal issue before changing an owner boundary, public API, schema, authorization rule, licensing policy, or deployment topology. Discuss the decision and add an architecture decision record when the tradeoff qualifies. Report vulnerabilities privately as described in [Security](security.md), never with an exploit or credential in a public issue.

## Make a focused change

- Keep business rules in the owning backend, behind `domain`, `application`, `adapters`, and `public` boundaries. Depend on public facades and ports.
- Reuse before writing, in the order described in [Development](development.md). Consolidate duplicates in the same change.
- Keep executable tests in `tests/<lane>/<suite-owner>/` with fictional fixtures. Update the owning contract when behavior changes.
- Keep `docs/production-plan.md` as the sole active delivery plan. Link new documentation from `docs/TOC.md`.
- Add no code comments. Express intent through names, types, small functions, and tests, and keep rationale in documentation.
- Disclose copied code, generated material, and relevant AI assistance. You remain responsible for understanding, testing, and having the right to submit your changes.

Run the checks that cover what you changed, as listed in [Development](development.md). Report skipped or unavailable checks honestly. UI changes require actual browser inspection through normal authentication with fictional accounts.

## Pull requests and review

Give each pull request a concrete problem, the resulting behavior, and relevant validation. Link the issue or decision and identify remaining migration work. Keep commits at reviewable milestones.

Ordinary pull requests do not deploy, publish images, rewrite history, or run production acceptance. Do not bypass configured protections, replace failing checks with receipts from a different revision, or execute untrusted contribution code through privileged triggers. The maintainer decides merge timing. Review responsibility is recorded in `.github/CODEOWNERS`, and governance in `docs/community/GOVERNANCE.md`.

## Sign off your contributions

Sign commits with the Developer Certificate of Origin:

```sh
git commit -s
```

This records your certification under the Developer Certificate of Origin 1.1 that you have the right to submit the contribution under its license. Use your own identity and a public contribution email, because Git history retains it. There is no project-specific copyright assignment and no CLA. A sign-off does not retroactively clear historical code. Follow `docs/community/LICENSING.md` for third-party and historical material.

## Community rules

Expected behavior, prohibited disclosure, and the private reporting route are recorded in `.github/CODE_OF_CONDUCT.md`. Never disclose credentials or customer records. Community contributors pick up work labelled as available only when the task register shows it unclaimed. Actively claimed work is never advertised as available.
