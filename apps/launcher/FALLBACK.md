# P03-RENDER automatic fallback: serving contract

Slice R2 (loader and split outputs). Renderer selection inside the app is still compile-time in `src/main.rs` and is unchanged by this slice. Two Web bundles are built, one per renderer, and a loader in `index.html` sends each visitor to the bundle the device can run. No build was run for this slice; the verifier/browser lane proves the builds and the browser matrix.

## How the loader decides

The loader script in `index.html` runs in `<head>` before anything paints. It applies these rules in order:

1. Already under `/dom/`: show the fx-loading loader (showLoading) and do nothing else; a MutationObserver removes fx-loading once #main has children. The Dioxus-injected module script boots the app. Already under `/blitz/` is probe-gated (rule 4): stay when WebGPU is usable, otherwise redirect to the `/dom/` equivalent below. This guard is what makes the same `index.html` safe inside both bundles. `/support/…` deep links and `/forms/{holding}/{form}` public-form links likewise return immediately (no loader text, no redirect), so the server can answer those verbatim paths with this `index.html` and the booted app reads the entry from the pathname.
2. `?renderer=self`: do nothing. Escape hatch for `dx serve`, which serves one bundle at `/`.
3. `?renderer=blitz` or `?renderer=dom`: redirect to that bundle. Diagnostic override; under `/blitz/`, `?renderer=blitz` stays put and forcing Blitz without WebGPU is expected to fail inside the app, while `?renderer=dom` redirects to the `/dom/` equivalent.
4. Otherwise probe WebGPU: secure context, `navigator.gpu` present, `navigator.gpu.requestAdapter()` resolves to a non-null adapter within 1500 ms. At the root, success goes to Blitz and missing API, null adapter, rejection, or timeout goes to DOM. Under `/blitz/`, success stays (the module script boots) and every failure redirects to the `/dom/` equivalent, so direct Blitz links and GPU-less headless drives land on the interactive DOM shell instead of a blank canvas panic.
5. Redirect uses `location.replace` to `/<renderer>` + the original path (or the suffix after `/blitz/` when leaving the Blitz prefix), query, and hash, so back does not revisit the loader and deep links survive.

While the probe runs at the root, a `role="status"` line says "Loading ERPX inbox…". It is styled visible only when the loader marked the page `fx-loading`; since e295005fee that includes direct `/dom/` and forced-`/blitz/` loads inside a bundle, until the app mounts (and, at the root, until the redirect fires). There is no animation, so reduced-motion users see the same static stub. With JavaScript disabled, a `<noscript>` note explains that JavaScript is required and links to both bundles. The script uses only ES5-era syntax so it parses in browsers without WebGPU.

Why inline, with no separate `fallback-loader.js`: a loose file reaches a bundle only through the shared `public/` copy (a symlink to the repo-wide public tree, outside this slice) or through a Rust asset macro (needs `src/main.rs` changes, out of scope). The inline block needs neither. Either bundle's built `index.html` doubles as the root stub because the guard in rule 1 makes it leave immediately.

## Required serving layout

One host root mounts the loader and both prefixes on the same origin:

```
index.html          copy of either built bundle index.html (loader stub)
blitz/index.html    Blitz bundle (native renderer), built with --base-path /blitz/
blitz/wasm/…
dom/index.html      DOM bundle (web renderer), built with --base-path /dom/
dom/wasm/…
```

Server duties: rewrite unknown paths under `/blitz/` and `/dom/` to that bundle's `index.html` (the loader preserves deep-link suffixes, so serving must answer them), serve `.wasm` as `application/wasm`, and send `index.html` with no-cache. Wasm and JS filenames are not content-hashed (`erpx-launcher_bg.wasm`), so give them short or no cache as well; the per-bundle prefixes already stop the two renderers colliding with each other. The service worker copied from legacy public assets scopes itself under whichever prefix served it; changing that is out of scope here.

## Build commands

`dx build` cannot split outputs by itself (see findings below), so build sequentially and copy each `public/` tree before the next build overwrites it. Run from the repo root:

```sh
dx build -r -p erpx-launcher --web --renderer native --base-path /blitz/
rm -rf dist/blitz && cp -R target/dx/erpx-launcher/release/web/public dist/blitz
dx build -r -p erpx-launcher --web --renderer web --no-default-features --features web --base-path /dom/
rm -rf dist/dom && cp -R target/dx/erpx-launcher/release/web/public dist/dom
cp dist/dom/index.html dist/index.html
```

Drop `-r` and read `debug` for the paths in the unoptimized builds from the P03 reproduce list. Confirm the copy source path with `find target/dx/erpx-launcher -name index.html` after the first build. An alternative worth one verifier check, not yet proven: `dx bundle --web --renderer native --base-path /blitz/ --out-dir dist/blitz` (and the DOM equivalent). Adopt it only if the out-dir root holds `index.html` plus `wasm/` unflattened; the bundle help says artifacts are flattened, which would break the layout above.

## dx capability findings (0.8.0-alpha.4, d1d8839)

- `dx build --help` has no `--out-dir` (grep count 0), and neither does `dx serve --help`. Both P03 reproduce builds therefore write the same `target/dx/erpx-launcher/<profile>/web/public/`, as P03 already records.
- `dx bundle --help` does have `--out-dir <OUT_DIR>`: "The directory in which the final bundle will be placed… We will flatten the artifacts into this directory".
- `dx build --help` and `dx bundle --help` both have `--base-path <BASE_PATH>`: "The base path the build will fetch assets relative to. This will override the base path set in the dioxus config". This is the supported per-build split lever.
- `dx config schema`: `ApplicationConfig.out_dir` is one `string | null` for the whole project, and `WebAppConfig` holds only `base_path` and `title`. Per-renderer out-dir or base-path is not expressible in `Dioxus.toml`, so `Dioxus.toml` is unchanged by this slice.

## Verification steps (verifier/browser lane)

1. Run the build commands above. In each built `index.html`, confirm the injected module script survived and points under its prefix (`/blitz/wasm/erpx-launcher.js`, `/dom/wasm/erpx-launcher.js`).
2. Serve `dist/` on a free loopback port with the SPA rewrite per bundle (for example `python3 -m http.server` behind a tiny rewrite, or any static host with the fallback rule). Never ports 3000, 3001, or 8080.
3. WebGPU on (default Chrome): open `/`. Expect one replace-redirect to `/blitz/`, then an interactive inbox (complete a task; open count 5 to 4). Console: `!!navigator.gpu` is `true`.
4. WebGPU off (flags vary by Chrome version; `--disable-gpu` or the WebGPU/Vulkan flags are the usual levers): confirm `!!navigator.gpu` is `false`, open `/`. Expect landing on `/dom/` with an interactive inbox and working DOM keyboard focus. Also open `/blitz/` directly under the same flags: expect a probe redirect to the `/dom/` equivalent with an interactive shell and no page error, instead of the blank canvas and WASM `RuntimeError: unreachable` panic the unguarded bundle produced.
5. Overrides: `/?renderer=dom` with WebGPU on lands on `/dom/`; `/some/deep?x=1#frag` keeps path, query, and hash under the chosen prefix; `/?renderer=self` does not redirect.
6. JavaScript disabled (DevTools override): the noscript note and both links are visible; no loader text shows.

## Known limits

- Same-origin, host-root mount assumed. The guard and redirects use absolute `/blitz/` and `/dom/` paths, so mounting the app under a subpath or a second origin breaks selection until the prefixes become relative.
- Adapter present is the gate, at the root and under `/blitz/`. A device that exposes an adapter but fails later inside Blitz surfaces as an app error, not a loader fallback; catching that needs app-side handling in a later slice.
- Insecure contexts always take DOM, including plain-http LAN deploys without WebGPU.
- `dx serve` development needs `?renderer=self`, or the loader redirects away from the dev bundle to a prefix the dev server does not serve.
- Both bundles still copy the legacy shared public assets (existing dx behaviour noted in P03); pruning that belongs to the asset-cleanup work, not this slice.
