# Foundation progress

Generated from [queue.json](queue.json). Done counts reviewed phase deliverables. Waivers remain separate. Public contribution availability requires a separate review.

| Phase | Done | Waived | Blocked | Active | Review | Planned |
| --- | --- | --- | --- | --- | --- | --- |
| M00 | 5/6 | 1 | 0 | 0 | 0 | 0 |
| P00 | 4/4 | 0 | 0 | 0 | 0 | 0 |
| P01 | 6/6 | 0 | 0 | 0 | 0 | 0 |
| P02 | 8/8 | 0 | 0 | 0 | 0 | 0 |
| P03 | 1/5 | 0 | 1 | 1 | 2 | 0 |
| P04 | 1/4 | 0 | 0 | 0 | 3 | 0 |
| P05 | 18/95 | 0 | 0 | 1 | 72 | 4 |
| P06 | 0/5 | 0 | 0 | 3 | 1 | 1 |
| P07 | 0/4 | 0 | 0 | 1 | 3 | 0 |
| P08 | 0/4 | 0 | 0 | 1 | 2 | 1 |

## M00

- [x] M00-HANDOFF · [done](README.md) · Take handoff from the migration coordinator; inspect completion evidence, active writers, task reservations, and pending work
- [x] M00-REFS · [done](README.md) · Compare local and remote branches; record the agreed source and target SHAs; check permissions and merge rules
- [x] M00-CANDIDATE · [done](README.md) · Simulate the merge from the pinned SHA; assign conflict resolution by owner; record the merge result for verification
- [ ] M00-CHECK · [waived](README.md) · Verify the merged Rust code and existing API consumers; repeat high-risk cases; prepare rollback
- [x] M00-MERGE · [done](README.md) · Codex re-reviews the base, checks CI results and repo-required approvals, then merges into `development` within its permissions
- [x] M00-VERIFY · [done](README.md) · Compare the remote result with the verified result; retest; record the SHA and evidence for P00-BASE

## P00

- [x] P00-BASE · [done](README.md) · Record merged SHA R from M00-VERIFY and trace it back to the Rust migration evidence
- [x] P00-MAP · [done](trace/README.md) · Survey pages, API routes, and background jobs from the post-merge base; map each feature to its user goal and service owner
- [x] P00-WIP · [done](delivery/handoff.md) · Identify pending work, occupied resources, and contracts that must not be changed unilaterally
- [x] P00-RECOVERY · [done](delivery/recovery.md) · Define the rollback base and the scope that must be preserved

## P01

- [x] P01-INDEX · [done](README.md) · Organize README, the contributor guide, and docs/TOC.md to lead readers to the actual work
- [x] P01-OWN · [done](delivery/boundaries.md) · Design a single Cargo workspace for Rust and Dioxus; organize apps, products, modules, and platform by DDD; specify each context's data writer, ports, and adapters, with a crate migration and consolidation plan
- [x] P01-WORDS · [done](delivery/words.md) · Organize business vocabulary, data ownership boundaries, and decision rationale records
- [x] P01-BRANCH · [done](delivery/branches.md) · Define the Foundation base and how per-app work is integrated
- [x] P01-OPEN · [done](delivery/community.md) · Separate Community and Enterprise scope; lay out the public Community roadmap for every phase; define what must be permission-checked before publication
- [x] P01-QUEUE · [done](delivery/handoff.md) · Place the JSON register in Git and specify in `AGENTS.md` that Muse CLI reuses existing code, reduces duplication, adds no comments in source or tests, and returns concise results for Codex to manage the queue and sync Markdown with GitHub Projects

## P02

- [x] P02-APP · [done](contracts/app.md) · Define the app manifest, installation, opening in the Shell, and removal
- [x] P02-AUTH · [done](contracts/access.md) · Build a permission matrix for persons, companies, branches, roles, and windows, separating authority by app, module, and field
- [x] P02-DATA · [done](contracts/data.md) · Separate permissions to send, retain, stop sharing, and reuse data, with per-field exceptions when a branch separates
- [x] P02-TX · [done](contracts/transactions.md) · Specify the transaction-result owner and automated verification contracts using existing codes; include Inbox delivery conditions; separate Command and Query per CQRS; test repeated state reads without creating new transactions
- [x] P02-UI · [done](contracts/ui.md) · Provide stunning-grade Horizon + Pulse standard examples for Core and every service; design Dioxus around user tasks; choose layout by available space and device
- [x] P02-AI · [done](contracts/extensions.md) · Define the scope of additional menus, permissions, and charging
- [x] P02-OPS · [done](contracts/operations.md) · Design a small shared Dev Container base; separate optional tools; specify how to measure size and cache, with plans for macOS, LAN, and upgrades
- [x] P02-TEST · [done](contracts/testing.md) · Link every feature's purpose, permissions, and business outcome to test cases; measure ease of new flows and check visual and motion quality

## P03

- [x] P03-CUT · [done](delivery/p03.md) · Establish the Rust and Dioxus base from the confirmed commit; migrate HTTP entry and SSO
- [ ] P03-DEV · [in_progress](delivery/p03.md) · Test the Dev Container from fork on macOS, Linux, and WSL 2; measure cache reuse and compare image size, download volume, and actual disk use per variant on ARM64 and AMD64
- [ ] P03-RENDER · [review](delivery/p03.md) · Test an example page that reads and writes mock data through Rust
- [ ] P03-CAT · [review](delivery/p03.md) · Prove that a product outside the Core build set can be added
- [ ] P03-QUALITY · [blocked](delivery/p03-quality.md) · Check code quality, shared Rust reuse, no added comments, caller test results, contracts, documentation, and Markdown sync with GitHub Projects; check dependency direction, adapter swapping, and the change in maintenance points

## P04

- [x] P04-LOGIN · [done](delivery/p04-login.md) · Set up the first machine administrator and test branch and organization accounts
- [ ] P04-SHELL · [review](delivery/p04-shell-convergence.md) · Open Tiles + Inbox as the role-based start page with direct links
- [ ] P04-LOCAL · [review](delivery/p04-local.md) · Test macOS Local, Server, and free LAN sharing modes
- [ ] P04-READY · [review](delivery/p04-shell-convergence.md) · Certify the shared base for per-app teams

## P05

- [x] P05-APPS-01 · [done](delivery/p05-apps.md) · Define scope
- [ ] P05-APPS-02 · [review](delivery/p05-apps.md) · Standalone use
- [ ] P05-APPS-03 · [review](delivery/p05-apps.md) · Open in ERPX
- [ ] P05-APPS-04 · [review](delivery/p05-apps.md) · Verify correctness
- [ ] P05-APPS-05 · [review](delivery/p05-apps.md) · Submit for release review
- [x] P05-POS-01 · [done](delivery/p05-pos.md) · Define scope
- [ ] P05-POS-02 · [review](delivery/p05-pos.md) · Standalone use
- [ ] P05-POS-03 · [review](delivery/p05-pos.md) · Open in ERPX
- [ ] P05-POS-04 · [review](delivery/p05-pos.md) · Verify correctness
- [ ] P05-POS-05 · [review](delivery/p05-pos.md) · Submit for release review
- [x] P05-PMS-01 · [done](delivery/p05-pms.md) · Define scope
- [ ] P05-PMS-02 · [review](delivery/p05-pms.md) · Standalone use
- [ ] P05-PMS-03 · [review](delivery/p05-pms.md) · Open in ERPX
- [ ] P05-PMS-04 · [review](delivery/p05-pms.md) · Verify correctness
- [ ] P05-PMS-05 · [review](delivery/p05-pms.md) · Submit for release review
- [x] P05-FINANCE-01 · [done](delivery/p05-finance.md) · Define scope
- [ ] P05-FINANCE-02 · [review](delivery/p05-finance.md) · Standalone use
- [ ] P05-FINANCE-03 · [review](delivery/p05-finance.md) · Open in ERPX
- [ ] P05-FINANCE-04 · [review](delivery/p05-finance.md) · Verify correctness
- [ ] P05-FINANCE-05 · [review](delivery/p05-finance.md) · Submit for release review
- [x] P05-PEOPLE-01 · [done](delivery/p05-people.md) · Define scope
- [ ] P05-PEOPLE-02 · [review](delivery/p05-people.md) · Standalone use
- [ ] P05-PEOPLE-03 · [review](delivery/p05-people.md) · Open in ERPX
- [ ] P05-PEOPLE-04 · [review](delivery/p05-people.md) · Verify correctness
- [ ] P05-PEOPLE-05 · [review](delivery/p05-people.md) · Submit for release review
- [x] P05-SALES-01 · [done](delivery/p05-sales.md) · Define scope
- [ ] P05-SALES-02 · [review](delivery/p05-sales.md) · Standalone use
- [ ] P05-SALES-03 · [review](delivery/p05-sales.md) · Open in ERPX
- [ ] P05-SALES-04 · [review](delivery/p05-sales.md) · Verify correctness
- [ ] P05-SALES-05 · [review](delivery/p05-sales.md) · Submit for release review
- [x] P05-SUPPLY-01 · [done](delivery/p05-supply.md) · Define scope
- [ ] P05-SUPPLY-02 · [review](delivery/p05-supply.md) · Standalone use
- [ ] P05-SUPPLY-03 · [review](delivery/p05-supply.md) · Open in ERPX
- [ ] P05-SUPPLY-04 · [review](delivery/p05-supply.md) · Verify correctness
- [ ] P05-SUPPLY-05 · [review](delivery/p05-supply.md) · Submit for release review
- [x] P05-ASSETS-01 · [done](delivery/p05-assets.md) · Define scope
- [ ] P05-ASSETS-02 · [review](delivery/p05-assets.md) · Standalone use
- [ ] P05-ASSETS-03 · [review](delivery/p05-assets.md) · Open in ERPX
- [ ] P05-ASSETS-04 · [review](delivery/p05-assets.md) · Verify correctness
- [ ] P05-ASSETS-05 · [review](delivery/p05-assets.md) · Submit for release review
- [x] P05-PROJECTS-01 · [done](delivery/p05-projects.md) · Define scope
- [ ] P05-PROJECTS-02 · [review](delivery/p05-projects.md) · Standalone use
- [ ] P05-PROJECTS-03 · [review](delivery/p05-projects.md) · Open in ERPX
- [ ] P05-PROJECTS-04 · [review](delivery/p05-projects.md) · Verify correctness
- [ ] P05-PROJECTS-05 · [review](delivery/p05-projects.md) · Submit for release review
- [x] P05-RECRUIT-01 · [done](delivery/p05-recruit.md) · Define scope
- [ ] P05-RECRUIT-02 · [review](delivery/p05-recruit.md) · Standalone use
- [ ] P05-RECRUIT-03 · [review](delivery/p05-recruit.md) · Open in ERPX
- [ ] P05-RECRUIT-04 · [review](delivery/p05-recruit.md) · Verify correctness
- [ ] P05-RECRUIT-05 · [review](delivery/p05-recruit.md) · Submit for release review
- [x] P05-LEARN-01 · [done](delivery/p05-learn.md) · Define scope
- [ ] P05-LEARN-02 · [review](delivery/p05-learn.md) · Standalone use
- [ ] P05-LEARN-03 · [review](delivery/p05-learn.md) · Open in ERPX
- [ ] P05-LEARN-04 · [review](delivery/p05-learn.md) · Verify correctness
- [ ] P05-LEARN-05 · [review](delivery/p05-learn.md) · Submit for release review
- [x] P05-SUPPORT-01 · [done](delivery/p05-support.md) · Define scope
- [ ] P05-SUPPORT-02 · [review](delivery/p05-support.md) · Standalone use
- [ ] P05-SUPPORT-03 · [review](delivery/p05-support.md) · Open in ERPX
- [ ] P05-SUPPORT-04 · [review](delivery/p05-support.md) · Verify correctness
- [ ] P05-SUPPORT-05 · [review](delivery/p05-support.md) · Submit for release review
- [x] P05-SERVICE-01 · [done](delivery/p05-service.md) · Define scope
- [ ] P05-SERVICE-02 · [review](delivery/p05-service.md) · Standalone use
- [ ] P05-SERVICE-03 · [review](delivery/p05-service.md) · Open in ERPX
- [ ] P05-SERVICE-04 · [review](delivery/p05-service.md) · Verify correctness
- [ ] P05-SERVICE-05 · [review](delivery/p05-service.md) · Submit for release review
- [x] P05-LEGAL-01 · [done](delivery/p05-legal.md) · Define scope
- [ ] P05-LEGAL-02 · [review](delivery/p05-legal.md) · Standalone use
- [ ] P05-LEGAL-03 · [review](delivery/p05-legal.md) · Open in ERPX
- [ ] P05-LEGAL-04 · [review](delivery/p05-legal.md) · Verify correctness
- [ ] P05-LEGAL-05 · [review](delivery/p05-legal.md) · Submit for release review
- [x] P05-MANUFACTURING-01 · [done](delivery/p05-manufacturing.md) · Define scope
- [ ] P05-MANUFACTURING-02 · [review](delivery/p05-manufacturing.md) · Standalone use
- [ ] P05-MANUFACTURING-03 · [review](delivery/p05-manufacturing.md) · Open in ERPX
- [ ] P05-MANUFACTURING-04 · [review](delivery/p05-manufacturing.md) · Verify correctness
- [ ] P05-MANUFACTURING-05 · [review](delivery/p05-manufacturing.md) · Submit for release review
- [x] P05-IT-01 · [done](delivery/p05-it.md) · Define scope
- [ ] P05-IT-02 · [review](delivery/p05-it.md) · Standalone use
- [ ] P05-IT-03 · [review](delivery/p05-it.md) · Open in ERPX
- [ ] P05-IT-04 · [review](delivery/p05-it.md) · Verify correctness
- [ ] P05-IT-05 · [review](delivery/p05-it.md) · Submit for release review
- [x] P05-CRM-01 · [done](delivery/p05-crm.md) · Define scope
- [ ] P05-CRM-02 · [review](delivery/p05-crm.md) · Standalone use
- [ ] P05-CRM-03 · [review](delivery/p05-crm.md) · Open in ERPX
- [ ] P05-CRM-04 · [review](delivery/p05-crm.md) · Verify correctness
- [ ] P05-CRM-05 · [review](delivery/p05-crm.md) · Submit for release review
- [x] P05-CUSTOMER-01 · [done](delivery/p05-customer.md) · Define scope
- [ ] P05-CUSTOMER-02 · [review](delivery/p05-customer.md) · Standalone use
- [ ] P05-CUSTOMER-03 · [review](delivery/p05-customer.md) · Open in ERPX
- [ ] P05-CUSTOMER-04 · [review](delivery/p05-customer.md) · Verify correctness
- [ ] P05-CUSTOMER-05 · [review](delivery/p05-customer.md) · Submit for release review
- [ ] P05-EXIT-NEXT-MAP · [in_progress](delivery/p05-exit-next.md) · Map every legacy route, handler, job and runtime dependency to a tested replacement or a documented retirement
- [ ] P05-EXIT-NEXT-RUNTIME · planned · Remove active Next.js and React runtimes after replacements are proven
- [ ] P05-EXIT-NEXT-DEPS · planned · Remove legacy TypeScript business runtime dependencies
- [ ] P05-EXIT-NEXT-BUILD · planned · Remove Next.js build and deployment requirements and stale setup instructions
- [ ] P05-EXIT-NEXT-VERIFY · planned · Verify clean Web and macOS builds and installation at the final gate

## P06

- [ ] P06-LINK · [in_progress](delivery/p06-link.md) · Pair companies and define per-app permissions, data types, and fields
- [ ] P06-OFF · planned · Simulate a branch losing contact with head office while per-field policies change
- [ ] P06-RETRY · [review](delivery/p06-retry.md) · Test single-database transaction rollback and automated cross-server result verification
- [ ] P06-REVOKE · in_progress · Verify that revoked shared data does not return via stale queues or backup recovery
- [ ] P06-EXIT · in_progress · Rehearse removing an independent server and migrating a branch from the shared base, with per-field exceptions

## P07

- [ ] P07-MENU · [review](delivery/p07-menu.md) · Build menus and forms with mock data via BYOK, Local AI, and ERPX AI
- [ ] P07-REVIEW · in_progress · Check the impact of editing menus and menu, item, and field permissions
- [ ] P07-BILL · [review](delivery/p07-bill.md) · Test ERPX AI charges as auditable cost plus service fee in the mock system
- [ ] P07-ENT · [review](delivery/p07-ent.md) · Check central commands by app, module, and field, separating Enterprise and Community permissions

## P08

- [ ] P08-MATRIX · [review](delivery/p08-matrix.md) · Build a readiness matrix by app, version, operating system, and install mode
- [ ] P08-UPGRADE · in_progress · Rehearse install, upgrade to N and N−1, restore, and data verification
- [ ] P08-NOTES · [review](delivery/p08-notes.md) · Prepare release notes, install guide, known issues, and issue reporting
- [ ] P08-RELEASE · planned · Separate release approval from development completion
