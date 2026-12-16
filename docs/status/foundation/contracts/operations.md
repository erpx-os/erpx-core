# P02-OPS · Development, local installation, and release

**Owner** · Development tooling and operations (P02-OPS) for branch `codex/erpx-dioxus-foundation`. Status: design document only — runtime, Dev Container, and services are not yet built and not certified as working. Numeric values and measurement methods given as examples or proposals must be read as specified at each point; they are not approved thresholds. All examples are hypothetical data.

## Contract scope

This contract defines the smallest shared development base, the test-machine matrix, Local mode on LAN and Server, upgrade-failure recovery, and cache measurement. Follow-on work is P03-DEV, P04-LOCAL, and P08-UPGRADE (future work, not completed status). Do not cite this contract as staging, production, or full acceptance evidence.

## Smallest shared Dev Container

Use a Dockerfile and central configuration files at the repository root. Each product specifies only the packages and capabilities it needs. The Rust base consists of a small tested Linux, pinned Rust, Cargo, rustc, Git, and certificates only. The web layer adds the WASM target, Dioxus CLI, and web tools at tested versions. The database layer is a separate PostgreSQL service. Test suites and specialized work — such as browser, OCR, PDF, and images — are separated by task and enabled only when actually used.

Do not include project source, cache, or a developer machine's `target/` in image layers. Use multi-stage builds to discard temporary installation files, and exclude unrelated files from the build context. Enterprise private tools live only in the private repository; do not pull them into the Community base or public CI.

Proposed selection criteria for future P03-DEV (pass thresholds not yet set): compare the current base against alternatives on a clean checkout on both ARM64 and AMD64. Measure registry pull size, on-disk size including shared layers, additional download, and time and space after first and repeated builds. Separate volumes from cache and include the services the task requires, then propose to the decision-maker the set with the smallest total footprint among equally tested candidates. Report backend-only, web, and service-inclusive sets separately.

## Machine matrix

Test Linux containers on macOS, Linux, and Windows via WSL 2, covering AMD64 and ARM64. Always separate cache by architecture, compiler, and physical checkout. Test macOS Native on a Mac machine with the Mac toolchain and SDK, separate from Linux containers. Do not use Linux volumes on Mac, and do not use ports 3000, 3001, or 8080 for ERPX. Check that the development port is free and authorized before starting any real service.

## Local, LAN, and Server connection

You may create a sample PostgreSQL copy and private file store, build the primary and secondary web surfaces, save one hypothetical record, and reopen it. Local mode on Mac uses a supervised Rust server, PostgreSQL, and matching files. Always start in local-only mode first.

When LAN sharing is enabled, a second device must authenticate independently at no cost and may access only authorized tasks and data. Do not expose the database directly to clients or ship private keys with the install package. Server mode connects to an existing installation; do not create a new database over an existing one without authorization.

## Recovery from a failed upgrade

Before upgrading, back up schema and files as a matching set and verify restore works. If an upgrade stops midway or the schema does not match, stop writes immediately. Restore schema and files from the same backup set, then open read-only to verify before restarting. Do not skip a schema version that has no tested migration path, and do not hand-edit data to bypass errors. This test uses no external provider and does not release to production.

## Cache and build measurement

Use `cargo metadata` and `dx` logs to confirm the workspace root and output locations. Record SHA, tool versions, and exact commands. Use `cargo build --timings` together with the Fresh and Compiling lists and `sccache --show-stats` output before and after. Compare the first build on an empty cache with the median of repeated builds on the same SHA; three runs is a proposed example measurement method, not an approved threshold. Do not clear the team's `target/` for testing. Separate results by machine, architecture, and renderer — web Blitz, web DOM, and macOS Native. In this contract the web DOM split is for build/cache measurement only and does not guarantee screen parity or secondary-web runtime equivalence.

## Allowed and denied cases

| Case | Expected outcome |
| --- | --- |
| First Local open without LAN sharing | Allowed. Opens only on the owner's machine and reads its latest data. |
| Second device on LAN authenticates and is authorized for the task | Allowed. Access limited to the approved scope. |
| Second device revoked, authorization expired, or LAN closed | Denied immediately; existing session loses access. |
| Client attempts direct database connection or lacks task authorization | Denied. Log the reason without revealing secrets. |
| Target Server unavailable or schema does not match a supported version | Denied safely. Show latest status and write no new data. |
| Upgrade failed and a matching schema-plus-files backup exists | Restore and verify by reading before continuing is allowed. |
| Upgrade skips a version with no migration path, or backup sets do not match | Denied. Do not start writes on an incompatible set. |
| Edit a single POS UI point but pull in POS, Finance, or PMS servers to compile | Denied as out of scope. Send to owner to check for a layering error. |
| Reuse cache across architecture, operating system, or toolchain without compatibility check | Denied. Clear incompatible parts and rebuild from source and lockfile. |

## Future expected evidence (no measurements yet)

Future measurements to submit: image size by set and architecture, with the dependencies that increase size and the reasons; units rebuilt and reused in each cache trial; renderer-switch results and secondary-web build/cache measurement (not certified runtime evidence); and Local/LAN/Server evidence — saving and reopening hypothetical data, second-device revocation, LAN closure, Server unavailable, upgrade failure, and restore. Record exact commands, SHA, and tool versions every time.

## Limits

This contract sets no MB figure, time, speed percentage, or other pass threshold until measured in future P03, P04, and P08. Figures or run counts given as examples here are proposals only, not approved defaults. sccache caching of every link step is not guaranteed, and `dx` may compile separately from `cargo build`, `check`, or Clippy even in the same folder; verify actual results before concluding on speed. Always keep development work separate from staging, production, and full acceptance.

References: [Foundation architecture](../architecture.md) · [Foundation work queue](../queue.json)
