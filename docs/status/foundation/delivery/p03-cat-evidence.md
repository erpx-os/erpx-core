# P03-CAT evidence — signed catalog (`platform/catalog`)

Lane: `P03-CAT` (signed catalog), evidence only. No code was changed for this lane.
Claims checked against the code in `platform/catalog/` at the SHA below and the
focused `erpx-catalog` tests run in the Foundation container. The queue entry
(`P03-CAT`, `done`, evidence `delivery/p03.md`) and the unchecked deployment item
in [p03.md](p03.md) are the claims under test; this file does not supersede them.

| Field | Value |
| --- | --- |
| Tested SHA | `6777bc0fd500ca4a67e1f903b378ca71992503be` |
| Scope | `platform/catalog/` (`erpx-catalog`), ring `=0.17.14` workspace pin |
| Container | context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, service `workspace` at `/workspace/erpx` |
| Toolchain | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)` in container |
| Working tree | `platform/catalog/` and `fixtures/external-product/` clean at this SHA (`git diff HEAD` empty for both); unrelated dirty files elsewhere were not read as evidence and were not touched |
| Date | 2026-12-18 |

## Test run

Command (host orchestration only; Cargo ran only inside the container):

```sh
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 \
docker-compose -f .devcontainer/foundation/compose.yaml exec -T \
  -e ERPX_BUN_BIN=/usr/local/bin/bun -e CARGO_BUILD_JOBS=1 \
  workspace cargo test --locked -p erpx-catalog
```

Result: **81 passed, 0 failed** (24 unit + 9 `catalog` + 3
`external_product` + 5 `persistence` + 6 `seal` + 7 `signing` + 27 `trust`;
0 doc-tests), exit 0. Transparency note: an early truncated tail in this
lane showed one conformance failure (`CommandConflict` on
replay-after-reload, while the shared checkout's Cargo build lock was
contended for over 11 minutes by parallel lanes). Two subsequent full
reruns at the same clean SHA passed 81/81, including
`reproducible_signed_install_revocation_freshness_and_shell_launch_conformance`.
The transient is recorded here rather than hidden; the verdicts below rest
on the code reading plus the passing reruns.

Static inventory before the run: 57 integration tests
(`catalog` 9, `external_product` 3, `persistence` 5, `seal` 6, `signing` 7,
`trust` 27) plus 24 unit tests in `src/` (`manifest` 4, `registry` 19,
`store` 1) = 81. Deferred per GOAL final-CI policy: workspace-wide sweeps,
TypeScript parity, composition HTTP suite, WASM builds.

## Per-criterion verdicts

Verdict key: `PASS` = code and focused test agree with the claim;
`PARTIAL` = claim holds only on a subset of paths; `OPEN` = not proven in this
lane (does not contradict the in-crate evidence).

### C1 — Ed25519 validation over the framed signed payload: PASS

`SIGNING_DOMAIN` is `erpx-catalog-manifest-v1`
([trust.rs:6](../../../../platform/catalog/src/trust.rs)). The signed payload
is `frame(domain, manifest_json)` = domain bytes, one zero byte, then the
compact JSON of the typed manifest with `signature` cleared
([trust.rs:189](../../../../platform/catalog/src/trust.rs),
[seal.rs:173](../../../../platform/catalog/src/seal.rs)). Serialization is
`serde_json::to_string` on the cleared clone, so field/array order is the
struct order in [manifest.rs:141](../../../../platform/catalog/src/manifest.rs).
`Ed25519Trust::verify` requires a 64-byte hex-decoded signature and checks it
with `ring` `ED25519` against each live pinned key
([trust.rs:151](../../../../platform/catalog/src/trust.rs)).
`valid_fixture_installs_and_opens` pins the exact payload bytes
(`CLEARED_JSON` plus domain framing) and a fixed signature vector;
`domain_separation_produces_distinct_signatures` and
`tampered_message_signature_domain_and_key_are_rejected` pin framing at the
`RingSeal` layer ([seal.rs:152](../../../../platform/catalog/src/seal.rs)).

### C2 — Host-pinned identity; the manifest cannot install a key: PASS

Pinning matches on publisher **and** owner **and** product ID
([trust.rs:140](../../../../platform/catalog/src/trust.rs)); no key material
exists in the manifest schema ([manifest.rs:141](../../../../platform/catalog/src/manifest.rs)).
Empty pin set is `UnknownSigner`. `wrong_key_product_publisher_and_owner_fail`
rejects a wrong key, product, publisher, or owner independently;
`signature_from_different_key_is_rejected` covers the sign/verify key pair
mismatch in both directions. `TrustedEntry::new` rejects non-hex or
non-32-byte keys (reported as `UnknownSigner`, see C4 note).

### C3 — Tamper evidence for manifest and package bytes: PASS

Any post-signing manifest change breaks verification:
`tampered_manifest_fails` (entrypoint, digest) and
`tampered_manifest_field_is_rejected` (entrypoint, version, digest).
Package binding is separate: `PackageTrust::verify` compares the SHA-256 hex
of the exact supplied bytes (`ring` digest, lowercase hex,
[seal.rs:181](../../../../platform/catalog/src/seal.rs)) against
`manifest.digest` before delegating to signature verification
([trust.rs:122](../../../../platform/catalog/src/trust.rs)).
`package_digest_must_match_supplied_bytes` and
`tampered_package_bytes_are_rejected` pin changed/empty package rejection;
`package_digest_matches_known_sha256_vectors` pins the `example-kitchen-package-v1`
and empty-input digests. Manifest digest format itself is validated as 64
lowercase hex in [manifest.rs:529](../../../../platform/catalog/src/manifest.rs).

### C4 — Unsigned/malformed fail closed; disposition ordering: PASS

`signature: None` is `Unsigned`; short or non-hex signatures are
`UnknownSigner` ([trust.rs:168](../../../../platform/catalog/src/trust.rs));
`unsigned_and_malformed_signatures_fail` pins both. Ordering is deliberate and
tested: revocation and expiry are decided before signature presence/length
are examined (`snapshot_disposition_wins_over_signature_state`), and for
packaged trust revocation wins over digest mismatch
(`revoked_wins_over_package_digest_mismatch`). Note for operators: malformed
hex, wrong length, an invalid manifest, an invalid PKCS8 ([signing.rs:10](../../../../platform/catalog/src/signing.rs)),
and a bad key file all collapse to `UnknownSigner(publisher)` — fail-closed,
but diagnostically lossy.

### C5 — Key expiry, exclusive boundary: PASS

`expired` is `now_unix >= expires_at` ([trust.rs:206](../../../../platform/catalog/src/trust.rs)).
`revoked_and_expired_entries_fail` (expired at `NOW`, live at `NOW+3600`),
`fresh_snapshot_keeps_key_expiry_boundary`, and the conformance test's
`expires_at(NOW+1)` live / `expires_at(NOW)` expired pair pin both sides.
Expired-only pins yield `Expired`, not `UnknownSigner`.

### C6 — Trust-snapshot freshness bounds: PASS

`TrustSnapshot::verify_fresh` rejects future-dated snapshots
(`now < issued_at`) and ages `>= max_age_secs`, so `max_age_secs = 0` is
always stale ([trust.rs:68](../../../../platform/catalog/src/trust.rs)).
`Ed25519Trust::from_snapshot` / `new_with_snapshot` refuse stale snapshots
before any entry is usable. Boundary tests cover at-issue, `max_age-1`,
exactly `max_age`, zero, future, and `u64` extremes without overflow
(`snapshot_verify_fresh_at_extreme_bounds`). Caveat, by stated design in
[p03.md](p03.md): the legacy `Ed25519Trust::new(entries, now)` constructor
skips freshness entirely and remains public. In this checkout its only
callers are tests; the production composition caller builds trust through
`from_snapshot` (adjacent code, not re-verified here — see C15).

### C7 — Revocation wins, on every mutating path: PASS

`verify` returns `Revoked` if **any** pinned entry for the identity is
revoked, even alongside a live entry for the same identity, and even if the
revoked entry is itself expired (`revoked_entry_wins_over_live_entry_for_same_identity`,
both orders, different-key revoked entry included). The registry consults
`TrustPort` before staging anything: install ([registry.rs:187](../../../../platform/catalog/src/registry.rs)),
enable (:251), rollback of the previous package (:376), replay of an
already-recorded command (:194 — replay re-verifies instead of returning the
cached receipt blindly), and revalidate/launch (:313, :364). A revoked or
digest-mismatched install records neither staging nor the command ID, so the
same command ID succeeds after trust is restored
(`revoked_snapshot_entry_blocks_install_without_recording_command`,
`wrong_package_bytes_block_install_without_recording_command`,
`replay_after_reload_reverifies_trust`,
`enable_after_reload_reverifies_revoked_and_expired_key`).

### C8 — Caller-supplied signing, no key material in the repo: PASS

`sign(pkcs8_der, manifest)` signs through the same framing and domain as
verification and returns 128-char lowercase hex
([signing.rs:10](../../../../platform/catalog/src/signing.rs)); any preset
signature on the input manifest is cleared before signing
(`preset_signature_is_cleared_before_signing`). `RingSeal::generate` /
`from_pkcs8` / `from_seed` reject empty, non-PKCS8, truncated, and all-zero
seeds/keys ([seal.rs:104](../../../../platform/catalog/src/seal.rs);
`invalid_keys_are_rejected`, `invalid_pkcs8_is_rejected`). Tests generate
keypairs at runtime; the one fixed vector is a published seed-7 public key
and signature asserted in `reproducible_signed_install_revocation_freshness_and_shell_launch_conformance`
([external_product.rs:24](../../../../platform/catalog/tests/external_product.rs)) —
a test vector, not a shipped credential. `SealKey` debug output redacts
PKCS8. No private key material was found in `platform/catalog/` or
`fixtures/external-product/`.

### C9 — Registry lifecycle: install ≠ enable ≠ open: PASS

`install` stages only after manifest validation, identity checks
(duplicate/identity-conflict per version), core checks (known permissions,
dependency versions, N/N−1 API majors via `supported`/`compatible`
[registry.rs:72](../../../../platform/catalog/src/registry.rs)), trust, and
the install gate ([registry.rs:535](../../../../platform/catalog/src/registry.rs)).
`enable` re-verifies trust and re-gates against the active/last-active
predecessor before switching; `open` then grants per surface, company list,
and per-user permissions ([registry.rs:433](../../../../platform/catalog/src/registry.rs)).
`disable` blocks `open` immediately (`NotEnabled`) while preserving rollback
history; `rollback` re-verifies the previous package's trust and gates
downgrade confirmation/reversibility/API-major before touching history;
`uninstall` takes an explicit `keep_data` choice and removes access plus
recorded commands ([registry.rs:415](../../../../platform/catalog/src/registry.rs)).
Pinned by `tests/catalog.rs` (9 tests) and the 19 `registry` unit tests
(downgrade/incompatible-upgrade denials preserve state, disabled-state
rollback chains, core-major/module/permission drift denying `open`).

### C10 — External product onto an existing Core, host unchanged: PASS (in-library)

`independently_built_external_product_installs_without_changing_host` signs
a detached fixture-crate manifest ([fixtures/external-product](../../../../fixtures/external-product/src/lib.rs),
path dependency on `platform/catalog`, own `[workspace]`) with a runtime
key, installs and enables it from the Shell surface, and asserts the host
API major, the Core product's active version and open grant, and the
unknown-permission/missing-dependency probe errors are identical before and
after ([external_product.rs:195](../../../../platform/catalog/tests/external_product.rs)).
`fixture_crate_is_detached_with_path_dependency` pins the detachment.
Nuance: "host unchanged" here means registry host state (API major, Core
record, open grant), not a hash of a built Core binary; no Core binary is
built in this crate. The same claim at the binary level belongs to the
unchecked deployment item (C15).

### C11 — Registry persistence, format 1 file store: PASS

`FileStore` writes `Snapshot { format: 1, registry }` with
`deny_unknown_fields` ([store.rs:83](../../../../platform/catalog/src/store.rs)).
Writes are atomic: unique `create_new` temp file (mode `0600` on Unix),
write + `sync_all`, rename over the target, directory sync; the target path
must be a regular file (symlink/non-file rejected before write and again
before rename) ([store.rs:234](../../../../platform/catalog/src/store.rs)).
Reads fail closed: unparseable/truncated bytes and `Registry::validate`
failures (manifests, seal-version/digest agreement, receipt↔command
agreement, [registry.rs:107](../../../../platform/catalog/src/registry.rs))
are `StoreError::Corrupt`; `format != 1` is `StoreError::Format`;
missing file is `Ok(None)` for bootstrap
([store.rs:190](../../../../platform/catalog/src/store.rs)).
`tests/persistence.rs` pins: save→reload opens the identical Shell grant
and re-enables under a fresh identical trust authority; replayed install
after reload is idempotent (`CommandConflict` on altered replay,
`DuplicateInstall` on a new command ID); rollback after reload uses
preserved history and re-verifies (revoked rollback denied, state kept);
corrupt/empty/truncated/bad-format/bad-digest snapshots fail closed without
panic; missing snapshot bootstraps and then persists. No PostgreSQL table
exists for the registry — `erpx-catalog` depends only on `serde`,
`serde_json`, and (non-WASM) `hex` + `ring`
([Cargo.toml:12](../../../../platform/catalog/Cargo.toml)).

### C12 — Persistence concurrency: stale writers cannot resurrect state: PASS

`save` validates, takes an exclusive lock file (`0600`, symlink/non-file
lock paths refused, [store.rs:161](../../../../platform/catalog/src/store.rs)),
and refuses to write when the on-disk generation differs from the caller's
(`StoreError::StaleWrite`); successful saves bump the generation. The unit
test `stale_writer_cannot_resurrect_revoked_entry` ([store.rs:372](../../../../platform/catalog/src/store.rs))
loads a stale copy, prunes the entry via `load_revalidated` under a revoked
trust, and proves the stale writer's save — and a fresh empty registry's
save — are both refused, while the current holder can still save without
resurrecting the entry. Limits: `load` itself takes no lock (the generation
check inside `save` is the guard), and the snapshot file carries no
integrity tag — internal-consistency validation only (see C14).

### C13 — Revocation at open time from persisted state: PARTIAL

Two different open paths exist ([registry.rs:364](../../../../platform/catalog/src/registry.rs)):

- `launch(trust, …)` and `revalidate`/`revalidate_all` (also used by
  `FileStore::load_revalidated`, [store.rs:113](../../../../platform/catalog/src/store.rs))
  re-run cryptographic trust verification; a revoked/expired/digest-broken
  active version is moved to `last_active` and launch denies. This path
  enforces revocation.
- `open` / `visible` / `active_version` do **not** consult a `TrustPort`.
  They trust the stored `Seal { version, digest, signer }` written at the
  last verified install/enable/replay ([registry.rs:491](../../../../platform/catalog/src/registry.rs)).
  Consequently a plain `load()` followed by `open()` still grants a product
  whose key has since been revoked, until something calls `launch`,
  `revalidate`, or `load_revalidated`. The conformance test pins the
  related deliberate behavior that a *failed* (revoked) re-enable preserves
  the previous active grant. Any production caller must therefore open a
  persisted registry through `load_revalidated`/`launch`, never bare
  `load` + `open`, if revocation freshness is required.

### C14 — Snapshot tamper-evidence: OPEN (not claimed, recorded for the lead)

Nothing in format 1 signs or MACs the snapshot. `validate()` proves the
file is internally consistent, not that it is the file the registry wrote:
a writer able to replace `registry.json` with a consistently forged
manifest + seal (`signer` only needs to be non-empty,
[registry.rs:674](../../../../platform/catalog/src/registry.rs)) + receipt
would pass `load` and `open`. The boundary is filesystem access (temp files
created `0600`; lock file `0600`). [p03.md](p03.md) claims only
corrupt-snapshot fail-closed, which C11 verifies; tamper-evidence against a
file-writing attacker is not claimed anywhere in the checked documents.
Recorded here so the lead does not read C11/C13 as covering it.

### C15 — Running-host deployment (trusted keys, current revocation data, Shell opening): OPEN

Unchanged from the unchecked item in [p03.md](p03.md) and the Limitations
section of [app.md](../contracts/app.md): no real publisher keys are
supplied to a running host in this checkout, no independently built product
has been opened from the running Dioxus Shell, and on `wasm32` the
trust/seal/signing modules and `FileStore` are compiled out entirely
([lib.rs:14](../../../../platform/catalog/src/lib.rs)), so a browser bundle
cannot verify Ed25519 locally and depends on the native verify route (in
`platform/composition`, outside this lane's scope and not re-verified here).
Within `platform/catalog` itself there is also no production caller of
`FileStore`/`RegistryStore`: every use is in tests (plus one integration
test tree under `tests/integration/shared.foundation/`). The library
contract is proven; the deployment is not. This matches, and does not
upgrade, the residual already recorded in `p03.md`/`app.md`.

## Overall verdict

For the claims made about `platform/catalog` itself — Ed25519 validation
(C1–C5), snapshot freshness and revocation precedence (C6–C7), signing API
(C8), registry lifecycle (C9–C10), and format-1 persistence including
stale-write refusal (C11–C12) — the code and the focused tests agree:
**PASS** (81/81 at the tested SHA; see the transient note in Test run).

Two qualifications the lead should carry forward: open-time revocation is
only enforced on the `launch`/`load_revalidated` path (C13, PARTIAL), and
the running-host deployment remains **OPEN** (C15), with snapshot
tamper-evidence unaddressed by design (C14). Nothing in this lane upgrades
the unchecked deployment item in [p03.md](p03.md).

## Deferred / not in scope

- Composition HTTP verify route and its 12 integration tests: outside
  `platform/catalog`; not run in this lane.
- WASM32 build of the catalog surface: not run (see C15 for the cfg gates).
- Broad workspace tests, clippy sweeps, TypeScript parity, CI: deferred to
  the final gate per GOAL.md.
- `apps/launcher` catalog client and other dirty-tree files: not read as
  evidence; `platform/catalog/` was clean at the tested SHA.

