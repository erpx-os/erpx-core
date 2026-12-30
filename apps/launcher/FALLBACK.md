# Launcher targets: responsive Web/WASM and macOS Blitz

One Dioxus business UI serves exactly two supported targets. No other native target is canonical. Renderer selection inside the app is compile-time (`blitz` / `web` features in `src/main.rs`); nothing switches a booted app between renderers, and nothing switches between Web and macOS.

| Aspect | Responsive Web/WASM | macOS Native Blitz |
|---|---|---|
| Runs in | Browser, responsive at any viewport width | macOS desktop app |
| Entry | Served `index.html` plus WASM bundle under `/dom/` or `/blitz/` | `cfg(all(feature = "blitz", not(target_arch = "wasm32")))` `main` in `src/main.rs` |
| Renderer | Per build: DOM web (`web` feature) or Blitz canvas (`blitz` feature compiled to WASM) | Native `launch_cfg` window (selected app, `DeniedRoot`, or `ShellRoot`) |
| Selection | Automatic WebGPU probe at the root and under `/blitz/`, plus diagnostic `?renderer=` override; `/dom/` always stays | The platform build itself; no loader |
| Deep links | `/dom/` or `/blitz/` prefix stripped before entry parse | No URL path |

Naming: the web `/blitz/` bundle is the Blitz renderer running on a browser canvas. It is not the macOS app. Only the non-WASM `blitz` build is macOS Native Blitz.

Status: this file is a serving contract, not a live-switch claim. No automatic fallback may be described as live for any deployment until that deployment's mounted loader passes Verification at that SHA. A built bundle alone is not a deployed switch.

## Web/WASM loader (browser only)

Current `index.html` behavior, in order:

1. Verbatim paths return immediately with no redirect, so the server can answer them with this `index.html` and the booted app reads the entry from the pathname: `/forgot-password`, `/reset-password`, `/support/…`, `/forms/…`, and `/book/…` on a registered development or loopback host.
2. `?renderer=self` returns immediately with no loader stub and no redirect. Escape hatch for `dx serve`, which serves one bundle at `/`.
3. Forced renderer: `?renderer=dom` or `?renderer=blitz` uses `location.replace` to that prefix plus the canonical suffix (existing `/dom` or `/blitz` prefix removed), scrubbed query, and scrubbed hash, unless already on the target prefix. Already-on-target visits show the loading stub and stay; forcing Blitz without WebGPU therefore stays and is expected to fail inside the app. Back does not revisit the loader and deep links survive.
4. Already under `/dom/` with no forced renderer: show the loading stub and stay. The DOM prefix is terminal and is never probed, which is what makes probe redirects loop-safe.
5. Automatic probe, at the root and under `/blitz/` only: it requires a secure context and `navigator.gpu.requestAdapter()` resolving non-null within 1500 ms. At the root, success goes to `/blitz/` and every failure (missing API, null adapter, rejection, timeout, insecure context) goes to `/dom/`. Under `/blitz/`, success stays so the module script boots, and every failure redirects to the `/dom/` equivalent, so direct Blitz links and GPU-less drives land on the interactive DOM shell instead of a blank canvas. A per-load done guard plus the cleared timeout allow at most one redirect per load.

While loading (including while the probe runs at the root and under `/blitz/`), a `role="status"` line says "Loading ERPX inbox…", visible only under `html.fx-loading` until `#main` has children or a canvas appears. The script uses ES5-era syntax so it parses without WebGPU. With JavaScript disabled, a `<noscript>` note states that JavaScript is required and links to both bundles.

### Automatic fallback and secret scrubbing

The probe in rule 5 is the restored automatic selection. Every loader redirect (forced or automatic) preserves suffix, scrubbed query, and scrubbed hash via `location.replace`, and strips secret parameters: keys are repeatedly decoded (`+` and `%XX`) and normalized (leading `?`/`#` and whitespace, case, `-`/`_` removed), and a parameter is dropped when its key contains `token`, `error`, `password`, or `secret`, or exactly matches `passwd`, `pwd`, `apikey`, `jwt`, `bearer`, `authorization`, `authcode`, `authorizationcode`, `sessionid`, `sessionkey`, `ticket`, `assertion`, `credential`, `credentials`, or `privatekey`. The only exception is a single `ticket` (or `binding`) parameter on a validated tickets link — canonical path `/customer-portal/<slug>/tickets` after any `/dom`/`/blitz` prefix, a valid slug, and a value that strict-decodes in one pass (no leftover `%XX` triplet, no control character) to 1–200 characters with no `/` — which is preserved verbatim across the redirect. Every other `ticket`/`binding` parameter (wrong route, invalid or duplicate value, or in the hash) is dropped, and secret parameters are dropped even on the tickets route. Separators are `&` and `;`.

Hash routes are not parameter keys: the part of the hash before any `?` is a route and is left untouched, and a bare hash segment such as `#/error-log` is preserved verbatim. Only a bare segment that exactly normalizes to a secret key (`#/token`, `#error`) collapses. Until a mounted deployment passes Verification, this behavior must not be described as live.

## macOS Native Blitz (desktop only)

The `blitz` + non-WASM `main` at HEAD calls `discover_local_client()`, builds window attributes titled "ERPX · My inbox" at 1180×840, and launches the app selected by the same `start()` routing as web (selected app, `DeniedRoot`, or `ShellRoot`) with `launch_cfg` and a default config carrying only those window attributes. It configures no font context at HEAD; the bundled NotoSansThai font context at HEAD is in the WASM `blitz` main only, so no native font bundling or system-font loading is claimed. There is no loader, no `/blitz/` or `/dom/` prefix, no WebGPU probe, and no fallback to web. Business rules, permissions, and data contracts are the same ports as web; only the platform adapter differs.

## Required serving layout (web only)

One host root mounts the loader and both prefixes on the same origin:

```
index.html          copy of either built bundle index.html (loader stub)
blitz/index.html    Blitz-canvas WASM bundle, built with --base-path /blitz/
blitz/assets/…
dom/index.html      DOM WASM bundle, built with --base-path /dom/
dom/assets/…
```

Server duties: rewrite unknown paths under `/blitz/` and `/dom/` to that bundle's `index.html` (deep-link suffixes must be answered), serve `.wasm` as `application/wasm`, send `index.html` with no-cache, and keep JS/WASM cache short or absent. Confirm asset names from the built `index.html`; current `dx` emits hashed `assets/` names. Same-origin, host-root mounting is assumed: the absolute prefixes break selection under a subpath or second origin.

## Build commands

`dx build` (0.8.0-alpha.4, d1d8839) has no `--out-dir` and both web builds write the same `public/` tree, so copy each output before the next build overwrites it. From the repo root:

```sh
dx build -r -p erpx-launcher --web --renderer native --base-path /blitz/
rm -rf dist/blitz && cp -R target/dx/erpx-launcher/release/web/public dist/blitz
dx build -r -p erpx-launcher --web --renderer web --no-default-features --features web --base-path /dom/
rm -rf dist/dom && cp -R target/dx/erpx-launcher/release/web/public dist/dom
cp dist/dom/index.html dist/index.html
dx build -r -p erpx-launcher --platform macos --renderer native
```

Drop `-r` and read `debug` for unoptimized builds. The macOS bundle lands under `target/dx/erpx-launcher/release/macos/`.

## Compatibility requirements

- Supported links keep working on either prefix: the app strips `/dom` or `/blitz` before entry parsing, and loader redirects (forced and automatic) preserve path suffix, scrubbed query, and scrubbed hash. Hash routes such as `#/error-log` survive a redirect with secret parameters stripped.
- Verbatim paths in loader rule 1 must be served the launcher `index.html`; do not redirect them into a renderer prefix.
- One business UI: renderer and target must never change permissions, data outcomes, or supported links. Validate Blitz against the same scenarios as Dioxus Web before selecting the Web renderer for each release ([ADR-059](../../docs/adr/ADR-059-dioxus-foundation.md)).
- Retain existing clients until replacement evidence and recovery checks are complete.

## Rollback requirements

- Before changing a mount or default bundle, retain the previous whole bundle pair (`index.html` plus its JS/WASM, from one build) and the previous macOS app.
- Web rollback is a serving change: serve the retained pair again, or use `?renderer=dom` diagnostically. Never mix files across builds or prefixes, and keep `/dom/` available while `/blitz/` is a candidate default.
- Renderer rollback requires no data or configuration migration. Do not delete either prefix or the prefix-strip handling until replacement evidence and a recovery check pass.
- macOS rollback is reinstalling the retained previous app; there is no loader fallback.

## Verification (required before any live-switch claim)

1. Run the build commands. In each built `index.html`, confirm the injected module script survived and points under its own prefix.
2. Serve `dist/` on a free loopback port with the per-bundle SPA rewrite. Never ports 3000, 3001, or 8080.
3. Forced overrides: `?renderer=dom` and `?renderer=blitz` land on the matching prefix, already-on-target visits stay put, `?renderer=self` does not redirect, and a deep link keeps path, query, and hash.
4. JavaScript disabled: only the noscript note with both bundle links shows; no loader text.
5. Automatic fallback: WebGPU present lands the root on `/blitz/`; adapter missing, null, rejected, timed out, or insecure context lands on `/dom/`; a direct `/blitz/` visit without a usable adapter redirects to its interactive `/dom/` equivalent with no blank-canvas panic. Exactly one redirect per load: the landing prefix stays put. Hash check: `#/error-log` survives the redirect while `?token=…` and `#/…?token=…` values are stripped. A valid `/customer-portal/<slug>/tickets?ticket=<binding>` link keeps its binding across the redirect, while `ticket` on any other route, or with an invalid or duplicate binding, is stripped.

## Known limits

- Adapter-present is only the gate, at the root and under `/blitz/`. A device that exposes an adapter but fails later inside Blitz surfaces as an app error, not a loader fallback; catching that needs app-side handling in a later slice.
- Explicit `?renderer=blitz` without WebGPU stays on Blitz by diagnostic choice and is expected to fail inside the app; use `?renderer=dom` for the safe path.
- `dx serve` development serves one bundle at `/`; use `?renderer=self` there, or the probe redirects toward `/blitz/` or `/dom/` prefixes the dev server may not serve.
- Both web bundles still copy the legacy shared public assets (existing `dx` behaviour); pruning belongs to asset-cleanup work, not this contract.
