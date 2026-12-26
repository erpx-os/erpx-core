# P02-OPS · Development, local installation, and release

**Owner** · Development tooling and operations (P02-OPS) for branch `codex/erpx-dioxus-foundation`. This contract defines the target. Consult [P03 evidence](../delivery/p03.md) for measured results and outstanding work. Numeric values and measurement methods given as examples or proposals must be read as specified at each point; they are not approved thresholds. All examples are hypothetical data.

## Contract scope

This contract defines the smallest shared development base, the test-machine matrix, Local mode on LAN and Server, upgrade-failure recovery, and cache measurement. Follow-on work is P03-DEV, P04-LOCAL, and P08-UPGRADE (future work, not completed status). Do not cite this contract as staging, production, or full acceptance evidence.

## Smallest shared Dev Container

Use the [shared Foundation workspace](../../../../.devcontainer/foundation/README.md#contributor-quickstart) as the default for every contributor and agent. Each product specifies only the packages and capabilities it needs. The Rust base consists of a small tested Linux, pinned Rust, Cargo, rustc, Git, and certificates only. The web layer adds the WASM target, Dioxus CLI, and web tools at tested versions. The database layer is a separate PostgreSQL service. Test suites and specialized work — such as browser, OCR, PDF, and images — are separated by task and enabled only when actually used.

Do not include project source, cache, or a developer machine's `target/` in image layers. Use multi-stage builds to discard temporary installation files, and exclude unrelated files from the build context. Enterprise private tools live only in the private repository; do not pull them into the Community base or public CI.

Proposed selection criteria for future P03-DEV (pass thresholds not yet set): compare the current base against alternatives on a clean checkout on both ARM64 and AMD64. Measure registry pull size, on-disk size including shared layers, additional download, and time and space after first and repeated builds. Separate volumes from cache and include the services the task requires, then propose to the decision-maker the set with the smallest total footprint among equally tested candidates. Report backend-only, web, and service-inclusive sets separately.

## ERPX development infrastructure migration

This is an operator-only procedure for the Foundation lead. Public contributors start with synthetic fixtures. The migration concerns only dependencies actually required by the active ERPX development workflows. Keep the source installation intact. No staging, production, other project, shared database service, host-wide configuration or Cloudflare changes are authorized.

1. **Discover dependencies before provisioning.** Trace enabled development entry points, migrations, worker jobs and active connections to their required services and databases. Record a private mapping from each workflow to its required dependency, reason, source identity, destination and verification. Use sanitized identifiers in Git. Reuse the existing pinned service definitions where compatible with the live checkout. Run only needed PostgreSQL, gateway, API, jobs, storage and supporting services. Keep optional scanner, mailbox and other dependencies behind demand-driven profiles.
2. **Minimize data.** Start with an empty allowlist. A source qualifies only when positively identified as this project's active development database, its literal name starts with `erpx_dev_`, and an active workflow needs existing state that migrations and synthetic seeds cannot provide. A prefix match alone grants nothing. Exclude unused tenants, scratch databases, disposable tests, historical copies, unrelated projects and ambiguous sources. Use fresh databases where possible. If no existing data is needed, perform zero dumps. Never use a wildcard dump, cluster export, role export or physical copy of the shared data directory.
3. **Isolate the destination.** Create a dedicated ERPX development Compose project or scoped overlay with private networking, project-specific named volumes, separate least-privilege credentials and pinned compatible PostgreSQL tools. Use service DNS. Keep database ports private. Never repurpose the demo workspace or expose another project's network. Use isolated disposable databases for parallel tests. Disable outbound email, webhooks and scheduled side effects during restoration.
4. **Transfer only the approved minimum.** Verify exact source and destination identities, versions, disk headroom, required extensions and ownership mappings before each transfer. Run a consistent logical PostgreSQL custom-format dump per approved database using containerized tools, read-only source access and private credential files. Never expose passwords in arguments or logs. Keep archives in restricted temporary storage outside the checkout, build context and caches. Verify archive integrity and contents. Restore with error handling into a new empty destination using mapped local ownership and privileges. Never overwrite an existing database or copy unnecessary sensitive records. Use a sanitized subset or synthetic fixtures when a full database is unnecessary. Do not change shared PostgreSQL listener settings to obtain access.
5. **Validate before switching.** Compare schema versions, expected record counts, constraints, sequence correctness, grants, tenant isolation and critical reads against the snapshot. Exercise writes only on disposable destination data. Verify authentication, files, jobs and affected workflows without duplicate processing. Reconcile concurrent writes before cutover. If an exact transfer or safe switch cannot be established, retain original routing and report the blocker.
6. **Cut over only ERPX development.** Use project-local configuration and preserve the existing authorized development endpoints. Coordinate a single active writer and job runner. Retain the source and previous configuration for rollback. On failure isolate new writes, reconcile any changes and restore the previous development routing safely. Never stop the shared database, delete source data, prune other volumes or change unrelated services. Remove temporary private archives after verified recovery. Record sanitized evidence, omitted dependencies, rollback readiness and pending checks. No secrets, raw dumps, tenant names or production data belong in Git or public reports.

## Machine matrix

Test Linux containers on macOS, Linux, and Windows via WSL 2, covering AMD64 and ARM64. Always separate cache by architecture, compiler, and physical checkout. Test macOS Native on a Mac machine with the Mac toolchain and SDK, separate from Linux containers. Do not use Linux volumes on Mac, and do not use ports 3000, 3001, or 8080 for ERPX. Check that the development port is free and authorized before starting any real service.

## Local, LAN, and Server connection

You may create a sample PostgreSQL copy and private file store, build the primary and secondary web surfaces, save one hypothetical record, and reopen it. Local mode on Mac uses a supervised Rust server, PostgreSQL, and matching files. Always start in local-only mode first.

When LAN sharing is enabled, a second device must authenticate independently at no cost and may access only authorized tasks and data. Do not expose the database directly to clients or ship private keys with the install package. Server mode connects to an existing installation; do not create a new database over an existing one without authorization. The default installer-produced Local install is API-only; serving the web bundle from the Local process requires an explicitly configured `webBundleDir`.

LAN TLS decision (lead, 2026-12-17, P04-READY L0(d)): per-install fingerprint pinning. A LAN listener exists only behind TLS whose certificate fingerprint is pinned by the joining device at first pairing; Account cookies never traverse a plaintext LAN bind. Native client pinning is implemented (2026-12-17): a configured fingerprint is normalized and required over https, the presented leaf must match it, and curl additionally enforces the fetched chain and SPKI pin; a mismatched pin, plain http with a pin, or an invalid client configuration refuses before the request is sent, on native and wasm alike. The browser (wasm) transport rejects a configured fingerprint outright. A physical second-device join remains unrecorded (C11 partial in [p04-ready-plan.md](../delivery/p04-ready-plan.md)), so LAN sharing stays unavailable in practice until that proof lands — never by downgrading to plaintext or a trusted-network assumption. LAN sharing scope is RFC1918 IPv4 only: `validate_lan_address` refuses IPv6 by construction, and IPv6/ULA acceptance is not P04 scope (lead disposition, [p04-ready-plan.md](../delivery/p04-ready-plan.md) disposition 3). One owner-approved opt-in exception (P04-LOCAL): with explicit Tailscale configuration (`lanTailscaleEnabled` plus one confirmed peer node key), the LAN listen may instead be a verified local Tailscale IPv4 address (`100.64/10`) reachable only by that single peer device, re-verified per request against the trusted local Tailscale daemon with fail-closed denial on any mismatch or lookup error; plain LAN validation still rejects the `100.64/10` range, Tailscale IPv6 stays out of scope, and all defaults are unchanged.

## Optional trusted edge identity (closed by default)

This section is a manual for operators only. It does not enable or activate anything, and no contributor needs it to use the Foundation workspace. The Foundation workspace in [the Dev Container manual](../../../../.devcontainer/foundation/README.md#contributor-quickstart) runs no edge, no native API, and no database; it uses synthetic fixtures only.

### Closed defaults

- The edge (`platform/edge/src/main.rs`) binds loopback only, default `127.0.0.1:3310`. `ERPX_EDGE_ADDR` must be loopback and must not use a reserved port. Every upstream (`ERPX_EDGE_UPSTREAM`, and the optional native and web upstreams) must be plain loopback HTTP with no credentials, query, or fragment.
- Cloudflare trust is off unless the operator sets `ERPX_EDGE_TRUST_CF_FROM_LOOPBACK` to `1` or `true`. Unset, empty, `0`, and `false` all mean off; any other value is a startup error. When off, the edge ignores the identity key variable entirely, even if it is set to an invalid value.
- Whether trust is on or off, the edge strips every client-supplied identity header before forwarding, in both directions: `cf-connecting-ip`, `forwarded`, `true-client-ip`, `x-client-ip`, `x-erpx-public-ip`, `x-forwarded-for`, `x-real-ip`, `x-forwarded-host`, `x-forwarded-proto`, `x-forwarded-port`, `x-original-host`, and `x-erpx-edge-proof`. Callers therefore cannot inject a client address or a proof, and tunnel-added forwarded authority headers cannot reach upstreams that reject untrusted proxy metadata.
- With trust off, the edge asserts only the loopback peer address, and only on the booking, marketing-public, and auth shapes. The submission and presentation shapes assert nothing, so those native handlers receive no trusted client address.
- The native side is closed the same way. With no identity key configured, its gate strips all identity headers from the booking, submission, and presentation routers before any handler runs. A key value that is present but malformed (not 64 hex characters, or all zero) fails native assembly instead of being ignored.

### What the operator opt-in changes

Turning trust on is a deployment decision for the lead, never a default and never done by this manual. It requires all of the loopback isolation preconditions below. When it is on, the edge also requires the identity key (below) and fails closed at startup without a valid one. It then signs only two exact shapes, and only when the peer is loopback, a single well-formed `cf-connecting-ip` value is present, and the holding slug in the path matches the single `Host` holding: booking `GET|POST /api/public/booking/{slug}/{action}` and submission `POST /api/v1/holdings/{slug}/marketing/public-forms/{form_id}/submissions`. The proof header is an HMAC-SHA256 tag over the method, the raw `Host` authority, the original path and query, the resolved address, and the current time; the native side accepts it only within a 30-second clock skew. The auth shape asserts an address but is never signed, because legacy auth is not native. The presentation shape is routed native only while activated and carries no address and no proof. The marketing-public shape `/api/public/marketing/{slug}/{form_id}` is not mounted in native composition today, so it stays legacy assert-only and is never signed or routed native. In single-upstream proxy mode the edge signs as well, so that mode is safe only when the sole upstream is the native composition itself.

On the native side, a request carrying a proof is trusted only after verification: any other identity header, a duplicate header, a missing key, or a bad tag is rejected, the presented headers are stripped, and a single normalized claimed address is inserted for the handler. A `POST` to booking or submission with a configured key but no proof is rejected. Presentation accepts no proof at all. The LAN listener additionally strips identity headers unconditionally on the scoped public paths; it never creates trust.

### Safe key provisioning

No key value, token, or example credential appears in this manual or belongs in Git, an image, a Compose file, a shell argument, or a log. Provision the shared 32-byte key as follows, when a lead has separately decided to opt in:

1. Generate 32 bytes with the operating system cryptographic random source (for example `openssl rand -hex 32`), writing the output directly to a root-only secret file outside the checkout. Never print it to a terminal, script, or ticket.
2. Store that file only in the operator secret manager or a root-owned file with mode `0600`, never in the repository, image layers, or cache volumes.
3. Inject the same value, as the `ERPX_EDGE_IDENTITY_KEY_HEX` environment variable, into both the edge process and the native process at startup. Both sides must hold the identical value; the variable name is the only thing written here.
4. Start both processes in the same change window and confirm fail-closed behaviour from their startup errors and denied responses, without logging the value. A mismatch is an outage (denied public writes), not a bypass.
5. Rotate by generating a new value, distributing it to both sides the same way, and restarting both. Proofs signed with the old value stop verifying at once, apart from the 30-second skew window.
6. Revoke by removing the value from both sides and restarting both, which returns the system to the closed defaults above. Removing it from only one side also fails closed, as described in step 4.

Both hosts need synchronised clocks, and the `Host` authority must reach the native side byte-for-byte as the edge received it; do not normalise case or ports in between.

### Loopback Cloudflare proxy isolation

The code enforces loopback binds, loopback upstreams, and header stripping. It cannot enforce who else on the same host may connect to a loopback port, so the following deployment preconditions are part of the opt-in, not properties of the code:

1. Only the designated Cloudflare Tunnel process may connect to the edge port, and its origin must be the configured loopback edge address. No other local user or process, port forward, or share may reach that port.
2. Use proxied (orange-cloud) records only for hostnames routed to the edge. Cloudflare must be the sole writer of `cf-connecting-ip` on those hostnames; a DNS-only record pointing at the edge would let any client forge the header the operator opted to trust.
3. The native listener must be reachable only from the edge over loopback, apart from its own authenticated local and LAN TLS paths in [Local, LAN, and Server connection](#local-lan-and-server-connection). Direct-to-native callers bypass the edge scrub; with a key configured the native gate still requires a valid proof for public writes, and without one per-address limits must be treated as bypassable by local callers.
4. Keep clocks synchronised (NTP) on both processes so the 30-second proof skew does not reject legitimate traffic or widen the acceptance window.

### Shared development tunnel connector (operator-only, current state)

Separate from the edge trust opt-in above, the shared `erpx-local` tunnel connector now runs in Docker on the `colima-erpx-foundation` context, and the host `com.erpx.tunnel` connector is disabled and unloaded. Run exactly one connector at a time — never a second tunnel. The operating procedure — read-only checks, restart, token-directory isolation, and rollback — is in [the tunnel manual](../../../../ops/cloudflare/erpx-local/README.md). In brief:

- Only the five registered development hostnames (`acme.jesadakorn.com`, `northstar.jesadakorn.com`, `admin.jesadakorn.com`, `account-dev-erpx.jesadakorn.com`, `console-dev-erpx.jesadakorn.com`) are forwarded to the host gateway on loopback 3100, and their public `/api/health` endpoints return 200. Staging hostnames and `erpx-internal.jesadakorn.com` return the generic 404 at the proxy.
- Ports: container-loopback 3100 forwards as above and container-loopback 3103 returns the generic 404 only; no port is published to the host. The host gateway on 3100, private-api on 3197, jobs, and the database remain authoritative until a separate verified cutover, and there is no tunnel route to private-api, private production, jobs, or the database. Moving the connector promotes no other work in progress to a supported path.
- The token lives only in a dedicated directory containing only `erpx-local.token` (directory mode `0700`, file mode `0600`, operator-owned, mounted read-only). Never mount a home or shared configuration directory, and never put the token in the repository, arguments, environment, image, or logs.
- Rollback to the host connector must run `launchctl enable system/com.erpx.tunnel` before bootstrap, because the host connector is currently disabled; the manual gives the exact safe sequence.
- Connector status is not DNS state: a 200 or a generic 404 proves only what the live connector and proxy answered for a name that still resolves. Remote DNS deletion for retired names is not verified by these checks and must not be claimed from them. Cloudflare remains operator-only and is not a contributor prerequisite; the Foundation Linux workspace is the default for every contributor.

### Development database migration (opt-in only)

Starting the Foundation workspace performs no database provisioning, migration, or seeding. Database work happens only in the separate keyed contributor container, and only when the lead explicitly opts in:

1. Start services with `scripts/local/dev-container-services.sh up` (or `up --workspace`) on the host, with `ERPX_DEV_WORKSPACE_KEY` set to the unique lowercase checkout-and-architecture key the script requires. The script owns the keyed project, its secret lease volume, and the pinned toolchain image; it never adopts an existing data volume without its lease.
2. Inside that container, as root with working directory `/workspace/erpx`, run `scripts/local/dev-container-bootstrap.ts`. It requires the pinned Bun and Node versions, refuses workspace `.env` files and external `ERPX_*` runtime variables, and requires the mounted workspace lease. On a fresh cluster it calls `provision()` with the `erpx_dev` prefix and slots `h001` to `h003`; on an existing cluster it requires all four private manifests (`provisioning.json`, `databases.json`, `databases-jobs.json`, `databases-migrations.json`, mode `0600`) or fails closed.
3. Bootstrap then runs `scripts/local/migrate-development.ts` (up to four attempts). That script requires `ERPX_DATABASE_MANIFEST` pointing at `databases.json` with its migration and jobs siblings, validates the development environment, requires `erpx_dev_*_migration` login roles, migrates each track, grants the app and jobs roles, revokes their access to the migration table, and prints a JSON report of applied migrations per binding. The `ERPX_DEV_NATIVE_MIGRATION_BOOTSTRAP` variable accepts only unset or `1`, and the native-lease planner it enables still verifies database identity; it is not a bypass for a mismatch.
4. Bootstrap seeds synthetic data only (`dev-container-seed.ts`). It never dumps or copies an operator database. The lead-only transfer procedure in [ERPX development infrastructure migration](#erpx-development-infrastructure-migration) above is a separate, manual operation and is not part of contributor bootstrap.
5. The standalone provisioning CLI has the same development gate: with `--development` it requires the local environment and the `erpx_dev` prefix, plus an administrator connection supplied through the environment. Do not point any of these scripts at a shared, staging, or production cluster, and do not hand-edit data or manifests to bypass an identity mismatch; stop and report the blocker instead.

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
