# Community Open Core and Release Authorization Review (P01-OPEN)

This guide summarizes the approved scope. Document status: `P01-OPEN` in [`../queue.json`](../queue.json) is `done` for the design document and scope only; it is not yet runtime work or production acceptance. Implementation and experimentation that remains `planned` must not be claimed complete. Always check the actual status in [`../queue.json`](../queue.json), and read [`../README.md`](../README.md) and [`../architecture.md`](../architecture.md) alongside it.

## Community and Enterprise Scope

| Capability | Community | Scope requiring Enterprise |
| --- | --- | --- |
| Single app, Local Mode, LAN, roles, app installation | Install and use independently without relying on private dependencies | Paid add-on services such as hosting, backup, and support |
| Multi-server reporting | Read data the user is authorized for and open a branch app to act | Direct control from a central Dashboard, even with a single branch |
| Cross-app transactions | Combine within a single verified company, across multiple servers | Automatic action across companies, even on the same database |
| Automation | Participants work normally within granted permissions | Charge the rule creator and administrator within their permissions; rules remain owned by the organization after the creator leaves |
| Extensions and AI | BYOK and local providers. This contract does not set the ERPX price to 0; refer to the Commercial Catalog and separately approved agreements | ERPX AI, where ERPX pays the provider first; any user charge (if any) is calculated afterwards as a Rated Charge after reconciling a complete statement, not per-request billing and not an invoice |

Definitions of Measured Usage, Verified Provider Cost, and Rated Charge follow [CONTEXT.md](../../../../CONTEXT.md) and [contracts/extensions.md](../contracts/extensions.md). Do not read the AI row above as setting a rate of 0, per-request billing, or a billing cycle. This contract does not define any of those.

`erpx-enterprise/` is a separate repository. It calls only the public Community API and must not create a reverse dependency. A single-app installation must not implicitly pull in Enterprise or other apps.

## Public Roadmap M00 and P00 to P08

Publish only approved public Community fields at every stage, including a safe description of blocked work. The status in this section summarizes [`../queue.json`](../queue.json) as a snapshot at read time. Recheck that file before every publication and every reference; do not treat this text as current status.

See [current status](../progress.md) and [the GitHub Projects table](../community.csv). Both files are generated from `queue.json`; they are not the source of authority and may not exist in some snapshots. If either file cannot be opened, use [`../queue.json`](../queue.json) directly. Keep contributor onboarding separate from progress in each Phase.

## Authorization Review Before Publication and Release

1. Preserve the existing Apache-2.0 rights in the `LICENSE` file at the repository root. Do not announce new licence terms yourself, and do not guess the rights of code or assets that have not been reviewed.
2. Have maintainers review provenance, dependencies, branding, Git history, and backups together with the existing Finance Advanced scope before disclosing anything new.
3. Use the existing routes: DCO, private security reports, and owner review. Public contributor guidance should be in English, per the task draft.
4. Verify that public build and cache paths do not pull in Enterprise material, and that no token or credential is present in caches or build outputs.
5. Never put customer data, private links, security details, internal handoff work, or private Enterprise IDs in public JSON, Markdown, boards, or Git history.
6. Test visibility from an unauthenticated reader's perspective before publication, and never publish the full internal document set as a public repository.
7. Separate release approval from completed development work under P08-RELEASE. A draft plan or accepted product scope does not equal publishing a repository.

Sources: [README.md](../README.md), [architecture.md](../architecture.md), [queue.json](../queue.json), [contracts/extensions.md](../contracts/extensions.md)
