# Self-Hosting

> **Status: Planned.** Self-hosted deployment is a design goal, not a shipped installer. There is no community production release yet. This page records the intended operating model so expectations are clear before anything is published.

## Intended operating model

- **You own the deployment.** Run standalone, on a local network, or centrally. Products keep working locally under their grants instead of stopping because a central service is unreachable.
- **Install products independently.** A product outside the Core build set can be added without rebuilding Core. A standalone install pulls in no other app implicitly.
- **Keep versions compatible.** Independent installation targets N and N-1 API compatibility, so one product does not force every other product to upgrade at once.
- **Stay local when disconnected.** Continued local operation under unexpired grants, with offline reconciliation and conflict review, is planned for cross-server work. See [Roadmap](roadmap.md).
- **Separate cleanly.** Removing an independent server and migrating a branch to the shared base, with per-field exceptions preserved, is planned and will be rehearsed before it is documented as supported.

Community includes same-company transactions across servers and free LAN sharing. Cross-company automation is Enterprise scope and stays in a separate repository that calls only the public Community API. This site documents Community only.

## What self-hosting will require

When installers ship, each form will document exact requirements before any release claim:

1. System requirements per install form: standalone server, LAN sharing, and centralized management.
2. First administrator setup, with no private dump and no operator credentials.
3. Backup, restore, and upgrade steps rehearsed on a disposable installation, including N to N-1 handling.
4. How grants, trust freshness, and revocation behave when a central service is unreachable or a server is removed.

## What not to do today

> **Status: Planned.** Do not present the private installation described in operator material in this repository as a self-hosting guide. It is not a prerequisite for contributors and it is not the public onboarding path.

Today, the supported public path is the developer workspace in [Installation](installation.md), with fictional data in disposable services. Public development never needs a private dump, a production credential, or someone else's environment to pass.

When self-hosting is ready, this page will replace the plan above with verified commands, named release artifacts, and a rollback procedure for each install form.
