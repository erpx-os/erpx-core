# P03-CUT evidence — Rust edge proxy Account/Holding flows (`platform/edge`)

Lane: `P03-CUT` (Rust gateway cutover), evidence only. No code was changed for
this lane. Claims checked against the code in `platform/edge/` (plus the
signing primitive it consumes in `platform/shared/server/src/edge_identity.rs`)
at the SHA below and the focused tests run in the Foundation container. The
queue entry (`P03-CUT`, `done`, evidence `delivery/p03.md`), the `P03-CUT`
bullets in [p03.md](p03.md), and the P03 row in `GOAL.md` (prove Account and
Holding through the Rust gateway with authentication, denial, replay, logout,
streaming, WebSockets and rollback) are the claims under test; this file does
not supersede them.

| Field | Value |
| --- | --- |
| Tested SHA | `6777bc0fd500ca4a67e1f903b378ca71992503be` |
| Scope | `platform/edge/` (`erpx-edge` lib + bin); signing primitive in `platform/shared/server/src/edge_identity.rs` (`edge-identity` feature) |
| Container | context `colima-erpx-foundation`, key `checkout-arch-rust1.99.1`, service `workspace` at `/workspace/erpx` |
| Toolchain | `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo 1.99.1 (5f94df478 2026-08-27)` in container |
| Working tree | `platform/edge/`, `platform/shared/server/src/edge_identity.rs` clean at this SHA (`git diff HEAD` empty); unrelated dirty files elsewhere were not read as evidence and were not touched |
| Date | 2026-12-18 |

## Test runs

Commands (host orchestration only; Cargo ran only inside the container, with
`ERPX_BUN_BIN=/usr/local/bin/bun` and `CARGO_BUILD_JOBS=1`):

```sh
DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 \
docker-compose -f .devcontainer/foundation/compose.yaml exec -T \
  workspace sh -c 'cd /workspace/erpx && ERPX_BUN_BIN=/usr/local/bin/bun \
  CARGO_BUILD_JOBS=1 cargo test --locked -p erpx-edge'

DOCKER_CONTEXT=colima-erpx-foundation ERPX_FOUNDATION_KEY=checkout-arch-rust1.99.1 \
docker-compose -f .devcontainer/foundation/compose.yaml exec -T \
  workspace sh -c 'cd /workspace/erpx && ERPX_BUN_BIN=/usr/local/bin/bun \
  CARGO_BUILD_JOBS=1 cargo test --locked \
  -p erpx-platform-shared-server --features edge-identity --lib edge_identity'
```

Results at `6777bc0fd5`:

- `erpx-edge` library: **51 passed, 0 failed** (`test result: ok. 51 passed`).
- `erpx-edge` binary (`src/main.rs`): **2 passed, 1 failed** —
  `tests::edge_identity_requires_key_only_when_trust_enabled` FAILED. See
  "Known failure" below; the verdicts rest on the library suite plus code.
- `erpx-platform-shared-server` `edge_identity`: **4 passed, 0 failed**,
  exit 0 (`roundtrip_v4_and_v6`, `tamper_rejected`, `skew_boundary`,
  `key_parsing`).

Static inventory before the runs: 51 library tests in
[lib.rs:1581](../../../../platform/edge/src/lib.rs) (19 `#[test]` + 32
`#[tokio::test]`), 3 binary tests in
[main.rs:165](../../../../platform/edge/src/main.rs), 4 tests in
[edge_identity.rs:145](../../../../platform/shared/server/src/edge_identity.rs)
= 58 total; 57 passed, 1 failed (binary message mismatch). Both runs waited on
the shared Cargo build lock (`Blocking waiting for file lock on build
directory`, roughly 8–10 minutes wall each) because parallel lanes shared the
checkout target; test execution itself finished in 0.02s / 0.00s. Deferred per
GOAL final-CI policy: workspace-wide sweeps, TypeScript parity, the composition
HTTP suite, WASM/`dx` builds, and a live browser/gateway re-run of the L11a
matrix (prior proof cited from [p03.md](p03.md), not re-executed here).

## Per-criterion verdicts

Verdict key: `PASS` = code and focused test agree with the claim;
`PARTIAL` = claim holds only on a subset of paths or only at this layer;
`OPEN` = not proven in this lane (does not contradict the in-crate evidence).

### C1 — Signed-in requests route to the native upstream: PASS (routing layer)

The edge never authenticates; it routes on cookie presence/shape. Exactly one
`__Host-erpx-product` cookie (`PRODUCT_COOKIE`,
[lib.rs:60](../../../../platform/edge/src/lib.rs)) with a non-empty value free
of whitespace/control characters selects the native upstream;
`has_product_cookie` rejects duplicates (same or different values), empty
values, look-alike names, and a non-UTF8 `Cookie` header outright
([lib.rs:944](../../../../platform/edge/src/lib.rs)).
`select_route_with_identity` then requires an exact Holding host (see C2), the
exact slug segment `/api/v1/holdings/<slug>/...`, and a selector-safe path
(decoded `\`, control characters, `.`/`..` segments rejected by
`selector_unsafe`, [lib.rs:974](../../../../platform/edge/src/lib.rs)); the
catalog probe `CATALOG_VERIFY_PATH = /api/v1/catalog/verify`
([lib.rs:972](../../../../platform/edge/src/lib.rs)) follows the same
single-cookie rule outside the holdings prefix
([lib.rs:1030](../../../../platform/edge/src/lib.rs)).
`cutover_selects_native_only_for_authenticated_holding_api`,
`cutover_falls_back_without_exactly_one_product_cookie`,
`cutover_dispatches_native_or_fallback_without_retry`, and
`cutover_dispatches_catalog_verify_to_native_with_product_cookie` pin each
branch. Boundary: cookie validity, expiry and revocation are upstream
(Account/PDA) verdicts — no-cookie `401 UNAUTHENTICATED`,
product-cookie-only `409 WORK_ROLE_REQUIRED`, stamped-context `200` in
[p03.md](p03.md) were proven against the PDA/gateway in the L11a re-run and
are not re-proven by edge unit tests, which only prove where the request goes.

### C2 — Denied requests fail closed before any upstream call: PASS

`decide` ([lib.rs:201](../../../../platform/edge/src/lib.rs)) plus the `gate`
middleware ([lib.rs:304](../../../../platform/edge/src/lib.rs)) deny, with a
generic body (`Not Found\n`, `Method not allowed\n`, `Bad Gateway\n`) and
refusal headers (`Cache-Control: private, no-store`, `Referrer-Policy:
no-referrer`, `X-Content-Type-Options: nosniff`, `x-robots-tag: noindex,
nofollow`, `Content-Security-Policy: default-src 'none'; ...`,
[lib.rs:252](../../../../platform/edge/src/lib.rs)):

- non-exact hosts: `exact_host` lowercases, allows only an optional `:443`,
  and rejects trailing dots, `..`, `/ \ @ , ;`, whitespace/control and
  over-length values ([lib.rs:78](../../../../platform/edge/src/lib.rs));
  duplicate `Host` headers collapse to empty and deny as unknown;
- the retired Console host (`console-dev-erpx.jesadakorn.com`,
  [lib.rs:59](../../../../platform/edge/src/lib.rs)): only `GET`/`HEAD`
  `/api/health` and `/api/ready` escape (`ConsoleHealth`); everything else is
  a generic 404 — `retired_console_is_generic_except_health` and
  `router_forwards_registered_and_refuses_retired`;
- wrong-audience SSO: `/sso/authorize` on a Holding host, `/sso/start` and
  `/sso/callback` on the Account host, and any non-`GET` `/sso/authorize` on
  the Account host are generic 404s (`sso_paths_are_bound_to_their_host`,
  `non_get_sso_authorize_on_account_host_is_generic_404`); `POST /login` on a
  Holding host is `405` (`login_redirect_validates_next`);
- traversal/smuggling: wrong slug, encoded separators, `.`/`..` segments,
  backslashes and bad percent-encoding fall back or are refused 404
  (`cutover_falls_back_for_wrong_slug_host_or_smuggled_path`,
  `web_route_allowlist_and_rejection`,
  `account_recovery_route_rejects_near_miss_and_encoded`). Encoded bundle
  claims (`/%62litz/...`) decode to `Legacy`, never to a bundle serve, unless
  the decoded path is unsafe, in which case they are `Rejected`;
- gate refusals never reach upstream: `proxy_gate_refusals_never_reach_upstream`
  asserts zero upstream calls for unknown/retired hosts while the Console
  health escape forwards exactly once.

Safe-return handling is part of denial surface: `sanitize_inner`
([lib.rs:137](../../../../platform/edge/src/lib.rs)) rejects protocol-relative
and absolute `next` values (origin must stay `https://sso-return.invalid`),
backslashes, controls, whitespace/BOM and values over 4096 bytes, blocks
`/sso*`, `/api/auth*`, `/login*` and `/product-entry*` returns, and strips the
`code`/`state`/`token`/`session_token`/`_rsc` query keys before
`GET /login` issues its `303` to `/sso/start`
(`login_redirect_validates_next`, `sso_start_carries_only_sanitized_next`,
`router_login_and_sso_start`).

### C3 — Cookie boundaries on forwarded, web and recovery paths: PASS

Three different treatments, each pinned by tests:

- Forwarded API requests: `filtered` strips hop-by-hop headers plus every
  `Connection`-listed token and the client-IP/proof header set
  (`cf-connecting-ip`, `forwarded`, `true-client-ip`, `x-client-ip`,
  `x-erpx-edge-proof`, `x-erpx-public-ip`, `x-forwarded-for`, `x-real-ip`;
  [lib.rs:386](../../../../platform/edge/src/lib.rs),
  [lib.rs:517](../../../../platform/edge/src/lib.rs)) while preserving `Host`,
  `Cookie`, `Origin` and `Idempotency-Key` end to end.
  `filtered_strips_hop_by_hop_only` and
  `proxy_preserves_end_to_end_and_strips_hop_by_hop` assert the echo upstream
  sees the cookie/origin/idempotency key and none of the hop headers, on both
  directions; `tcp_upstream_preserves_repeated_set_cookie` pins repeated
  `Set-Cookie` order through the real TCP transport. The `__Host-` attributes
  themselves (`Secure`, `Path=/`) are set by the issuing upstream; the edge
  only parses name/value shape (C1).
- Web bundle requests (`/blitz`, `/dom`): `serve_web` removes `Cookie`,
  `Authorization`, `x-erpx-context-proof`, the edge proof, both asserted-IP
  headers and `Referer` before calling the web upstream, scrubs `token`/`error`
  query parameters (percent-decoded, case-insensitive), and deletes any
  `Set-Cookie` from the web response
  ([lib.rs:1399](../../../../platform/edge/src/lib.rs)).
  `web_cutover_strips_cookies_and_authorization_from_bundle_requests` and
  `scrub_web_target_strips_token_and_error_names` pin this; non-`GET`/`HEAD`
  bundle methods and traversal claims return the generic 404 without calling
  the web upstream (`web_cutover_serves_bundle_without_hijacking_legacy`).
- Account recovery pages (`/forgot-password`, `/reset-password` on the Account
  host only, behind the `ERPX_EDGE_ACCOUNT_RECOVERY` opt-in): served from the
  web bundle with the query rewritten to the bundle index (reset token
  stripped), `Cache-Control: private, no-store`, `Referrer-Policy:
  no-referrer` and `nosniff` forced, and no secret reflected in response
  headers — `account_recovery_page_serves_bundle_with_token_safe_headers`.
  Without the opt-in the same paths stay legacy
  (`account_recovery_stays_legacy_without_opt_in`).

### C4 — Logout: PARTIAL (edge forwards once; revocation is upstream)

There is no logout/sign-out branch in `platform/edge/` (no `sign-out`,
`sign_out` or `logout` symbol in the crate). Account-host requests other than
the denied SSO paths forward to Account (`ForwardAccount`,
[lib.rs:216](../../../../platform/edge/src/lib.rs)); Holding auth paths are
never selected native and go to the fallback upstream (listed in
`cutover_never_selects_native_outside_holding_api`). Because `filtered`
preserves the `Cookie` header verbatim and the proxy never retries (C6), a
sign-out `POST` reaches the Account/PDA service exactly once with its session
cookie, and revocation/clearing is that service's verdict. The recorded
residual in [p03.md](p03.md) stands unchanged: direct holding-host sign-out
through the gateway returns the gateway bootstrap gate's JSON `404`, while
account sign-out `200` followed by replay `401` is proven. The edge neither
causes nor cures the Holding-host `404`; it forwards the path to the fallback
upstream that denies it. Holding-host logout therefore stays `OPEN` upstream,
account logout transport is `PASS` at this layer.

### C5 — Replay: PARTIAL (proof window bounded; no single-use store)

Two distinct replays must not be conflated:

- Session replay after sign-out. The `401` on replayed cookie + stamped
  context headers in [p03.md](p03.md) is the PDA/Account session check doing
  the denying. At the edge, forged IP/proof headers are stripped on every
  request and re-asserted only for recognized public shapes from a loopback
  peer (`resolve_identity_ip`, [lib.rs:481](../../../../platform/edge/src/lib.rs);
  `forged_ip_headers_are_stripped_from_non_public_requests`,
  `forged_proof_is_stripped_from_non_public_requests`,
  `public_form_booking_default_asserts_peer_ip_only`), so a replay gains no
  extra authority at this layer. But cookie-presence routing (C1) still sends
  a replayed product cookie to the native upstream; denial depends entirely
  on upstream revocation state. Edge tests prove the strip/route behavior;
  the `401` itself is prior upstream proof, not re-run here.
- Edge-proof replay. When `ERPX_EDGE_TRUST_CF_FROM_LOOPBACK=1` with a valid
  key, the edge signs Booking (`GET`/`POST`) and Submission (`POST`) public
  shapes only (`signed_proof`, [lib.rs:809](../../../../platform/edge/src/lib.rs)):
  HMAC-SHA256 over length-framed domain `erpx-edge-identity-v1`, version,
  timestamp, method, the raw `Host` authority (case and `:443` preserved —
  `public_form_booking_cutover_signs_raw_host_incl_port` proves a proof for
  `ACME.JESADAKORN.COM:443` does not verify for the bare host and vice versa),
  the full path-and-query, and the IP with IPv4-mapped IPv6 normalized
  ([edge_identity.rs:34](../../../../platform/shared/server/src/edge_identity.rs)).
  `verify` requires canonical `v1:<unix>:<64 lowercase hex>`, a 32-byte tag,
  constant-time comparison, and `|skew| <= MAX_SKEW_SECS` (30s, both
  directions; `skew_boundary` passes ±30 and fails ±31)
  ([edge_identity.rs:49](../../../../platform/shared/server/src/edge_identity.rs)).
  `tamper_rejected` covers method, host, path, IP, tag, version and empty
  inputs; `key_parsing` pins 64-hex nonzero keys. The downstream consumer
  (read-only corroboration, outside this lane's write scope) is the
  composition gate in
  `platform/composition/src/private_development_api/edge_identity.rs`, which
  denies `403 EDGE_PROOF_INVALID` / `EDGE_IDENTITY_REQUIRED` when keyed,
  strips all three identity headers after verification, and re-inserts only
  the single claimed IP; its seven tests were read, not executed here.
  Residual: there is no nonce or single-use store anywhere in the sign/verify
  path, so a captured proof verifies again inside the ±30s window for the
  identical method/authority/path/IP. Single-use replay rejection is `OPEN`;
  the bounded window plus full binding is the mitigation, and authenticated
  APIs still require the upstream session check (above).

### C6 — Rollback: PASS for config rollback; no automatic failover by design

Rollback at this layer is an operator config action, and startup fails closed
on half-configuration ([main.rs:95](../../../../platform/edge/src/main.rs)):

- no `ERPX_EDGE_NATIVE_UPSTREAM` / `ERPX_EDGE_WEB_UPSTREAM` → single-upstream
  `proxy_with_identity` (pre-cutover behavior);
- native only → `proxy_cutover`; web present → `proxy_cutover_web`, plus
  `proxy_cutover_web_recovery` only with `ERPX_EDGE_ACCOUNT_RECOVERY=1`;
  recovery without a web upstream is a startup error;
- `ERPX_EDGE_TRUST_CF_FROM_LOOPBACK=1` without a 64-hex nonzero
  `ERPX_EDGE_IDENTITY_KEY_HEX` is a startup error (see Known failure for the
  message mismatch); invalid/non-loopback/non-`http` upstreams with
  credentials, query, fragment or non-`/` paths are rejected by
  `TcpUpstream::parse` ([lib.rs:549](../../../../platform/edge/src/lib.rs),
  `upstream_validation`), as are non-loopback or reserved-port listen
  addresses ([main.rs:6](../../../../platform/edge/src/main.rs)). The edge is
  stateless, so rollback is unset-env-and-restart with no data step.

Per-request selection is deterministic (host + path + cookie presence +
activated-identity flag in `select_route_with_identity` /
`select_web_route` / `select_account_recovery_route`); unmet conditions go to
`Fallback`/`Legacy` (`cutover_falls_back_*`,
`web_cutover_without_web_exchange_falls_back_unchanged`,
`account_recovery_stays_legacy_without_opt_in`,
`anonymous_public_shapes_route_native_only_when_activated` for the
identity-gated public shapes). There is deliberately **no** health-based
automatic rollback: each request calls exactly one exchange, a native
transport failure returns `502 Bad Gateway` with zero fallback calls
(`cutover_native_failure_is_bad_gateway_without_fallback_retry`), an upstream
`500` passes through without retry
(`proxy_returns_upstream_500_without_retry`), and a dead single upstream is
`502` (`proxy_transport_failure_is_bad_gateway`). The catalog registry
rollback/replay bullets under `P03-CAT` in [p03.md](p03.md) are a separate
`platform/catalog` mechanism and are not claimed here.

### C7 — Streaming responses and WebSockets: OPEN at the edge layer

`GOAL.md` lists streaming and WebSockets among the P03 outcomes. The TCP
transport streams request bodies frame by frame (`write_body`, chunked when no
`Content-Length`, [lib.rs:580](../../../../platform/edge/src/lib.rs)) but
buffers each response body fully into `Vec<u8>`
([lib.rs:752](../../../../platform/edge/src/lib.rs)), and a `101 Switching
Protocols` response is an error (`upstream upgrade unsupported`,
[lib.rs:744](../../../../platform/edge/src/lib.rs)) that `forward` maps to
`502`. No edge test claims upgrade or streamed responses; this matches the
open note already recorded in [p03.md](p03.md). Closing it needs a streaming
transport design in the edge crate, not a test-only change.

## Known failure

`cargo test -p erpx-edge` is red in the binary suite (2 passed, 1 failed) at
the tested SHA:

```text
thread 'tests::edge_identity_requires_key_only_when_trust_enabled' panicked at platform/edge/src/main.rs:224:13:
assertion `left == right` failed:
  left: Some("ERPX_EDGE_IDENTITY_KEY_HEX is required when ERPX_EDGE_TRUST_CF_FROM_LOOPBACK=1")
 right: Some("ERPX_EDGE_IDENTITY_KEY_HEX must be 64 hex characters and nonzero")
test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

Cause, from code: `edge_identity_from` filters out the empty string before
looking up the key, so `Some("")` returns the "is required" error
([main.rs:78](../../../../platform/edge/src/main.rs)), while the test loop at
[main.rs:223](../../../../platform/edge/src/main.rs) expects the
"must be 64 hex characters and nonzero" error for `"", "zz"` and the all-zero
key. Both branches fail startup closed, so this is an error-message contract
mismatch with no security effect (empty is treated as missing). The library
verdicts above are unaffected (51/51). Fix belongs to a code lane: either drop
`""` from the must-be-64 loop (keeping `None`/`""` → "is required") or change
the filter/message in `edge_identity_from` — without weakening the
trust-requires-key check itself.

## Deferred and next actions for the lead

Deferred in this lane (per GOAL final-CI policy, recorded not hidden):
workspace-wide test sweeps, TypeScript parity, execution of the composition
`edge_identity` suite, live gateway/browser re-run of the L11a cookie matrix,
`dx` renderer builds, and native Linux AMD64 / WSL2 timings.

Suggested follow-ups, in dependency order:

1. Fix the binary test/message mismatch above in a code lane and re-run
   `cargo test --locked -p erpx-edge` to green (53/53 expected).
2. Decide the holding-host sign-out `404` residual (gateway bootstrap gate)
   upstream; the edge forwarding is already correct.
3. Decide whether public Booking/Submission proofs need a single-use store,
   or record the ±30s replay window as accepted residual.
4. If the P03 exit gate requires streaming/WebSockets at the edge, schedule
   the streaming transport work (C7); today every upgrade is a `502`.

