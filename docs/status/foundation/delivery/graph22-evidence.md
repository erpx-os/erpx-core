# GRAPH-22 · Evidence record (graph editor gestures, Chromium fixture)

Verdict in one line: web/Chromium fixture evidence at the bound commit below
supports the gesture, pending-gate, history, link, keyboard, focus-retention,
and per-editor scoping semantics it covers, but this record is not acceptance
and does not move GRAPH-22 to Done. Native macOS, production-route, and
clean fresh-at-HEAD Rust evidence remain absent (see Remaining gaps); a fresh
dirty-tree Rust run is recorded in gap 5.

Sources: the sanitized gesture evidence bundle `graph444` and the
GRAPH-357/401/442 rebuilt re-run receipt bound to
`df0f0515a42c76b3cefbd91ff40aa3b27dd46ec3`. Raw logs, screenshots, and
artifacts stay outside tracked evidence and are not reproduced here.

## Bound commit and conditions

- Branch: `codex/erpx-dioxus-foundation`.
- HEAD: `df0f0515a42c76b3cefbd91ff40aa3b27dd46ec3`
  (`[skip ci] retain keyboard focus and scope graph gestures to the active editor`,
  `platform/ui/src/graph_editor.rs` only, +207/-49).
- Real production component under test: `GraphEditor` in
  `platform/ui/src/graph_editor.rs`. The production mount in the admin
  workflow route was not used by the fixture, by design (see Scopes).
  `graph_editor.rs` was clean against HEAD at record time; unrelated tracked
  WIP was preserved untouched.
- Rust-count condition (read carefully): the source count at the bound
  commit is 52 `#[test]` functions in `graph_editor.rs`, 0 `#[tokio::test]`,
  0 `#[ignore]`; the 52nd is the focus-retention coverage added with the
  bound commit. The original executed Rust 52-pass evidence originated as
  tested WIP on base `3807570382`. A fresh run is now recorded:
  `RUSTC_WRAPPER= cargo test --locked -p erpx-ui --lib graph_editor`
  passed 52, 0 failed (1156 filtered out) at
  `df0f0515a42c76b3cefbd91ff40aa3b27dd46ec3`, on the dirty working tree
  including WIP elsewhere. It is not a clean SHA rerun and must not be
  cited as one. A clean 52-pass log at the acceptance HEAD is still
  required (Remaining gaps, item 5). The prior superseded bundle passed
  51 at `ff14913c8d7b5640e6e14fc87a5082e63d948abb`.
- Run conditions for the rebuilt browser evidence: loopback only, synthetic
  documents and labels, ephemeral browser contexts, no auth, storage, or
  backend. The wasm bundle was rebuilt at the bound commit (release web
  build, default features off, `web` feature on, isolated cargo home and
  target directory, fingerprint invalidated so `erpx_ui` and the fixture
  recompiled). The rebuilt reference wasm is byte-identical to the earlier
  bundle (sha256 `89be677634758db251d3d96054bd75f2a63a4ad07be6fe343c404e66421782d0`); old asset mtimes follow from the
  unchanged content hash.

## Scopes and counts

| Scope | Result | Detail |
|---|---|---|
| Rust (`erpx_ui` graph_editor) | 52 passed, fresh dirty-tree run at bound commit | `cargo test --locked -p erpx-ui --lib graph_editor`: 52 passed, 0 failed; not a clean SHA rerun (see Conditions, gap 5) |
| Product UI rendered tests | 57 passed, fresh dirty-tree run at bound commit | `cargo test --locked -p erpx-apps-product-ui --test rendered_tests`: 57 passed, 0 failed; same dirty-tree condition |
| Chromium core gestures (357) | 9/9 tests pass | 27 pass + 1 skip checks: mount, pointer drag, Accept/Undo/Redo, link add/undo/redo, duplicate and saturated-Task rejection, keyboard reorder/rollback/Enter/Escape, delete by button and by key, compact skip-as-no-op |
| Chromium supplemental cases (401) | 5/10 tests pass, 5 skips | Rapid undo/redo, focus retained after settle, pair state/order/toolbar isolation, pair drag isolation. Skips are recorded, never silent passes (see Remaining gaps, item 1) |
| Chromium effect checks (442) | 7/7 tests pass, 18/18 checks | Rebuilt re-run green after correcting one check-window setup (see below); includes both corrective focus checks and all prior assertions |

Counts for 357 and 401 are unchanged in the rebuilt re-run. Results were
rewritten for the re-run. The loopback test port was free after the runs.

## Rebuilt re-run at the bound commit

The re-run rebuilt the web bundle from the bound commit before executing the
three suites, so the browser evidence binds to that commit rather than to a
cached earlier build. Outcomes:

- Core gestures (357): 9 passed; 28 checks (27 pass, 1 skip by design).
- Supplemental cases (401): 5 passed, 5 skipped (requestAnimationFrame-window
  skips by design); 30 checks (25 pass, 5 skip).
- Effect checks (442): first attempt 6 passed, 1 failed on a check-window
  bug in the new check only (a replacement focus event was taken for the
  animation-frame blur; the final-state assertions had passed). The check
  was corrected to chain refocus then blur, and the re-run is green:
  7 passed, 18/18 checks.
- Both corrective checks pass against `graph-editor-effect442`:
  `focus:accidental-loss-restores` and `focus:post-flush-blur-no-trap`.
  Prior assertions are preserved, including `focus:blur-no-restore-observed`.
- Because the rebuilt bundle is byte-identical to the earlier bundle, the
  re-run excludes the stale-bundle mechanism identified as (c) in the
  corrective-focus analysis. The during-`focus_id` blur pin remains
  diagnostic only: mechanisms (a) and (b) are still indistinguishable.
  No product change is gated on this per that analysis; reconciling
  (a)/(b) is optional unless the reviewer still wants it.

## Gesture semantics covered

Fixture mount contract (not the production route): loopback-only fixture
documents with `can_edit=true` and a Wide preview width so the canvas
renders; documents are built directly as `GraphDocumentView` values (chain
and branch shapes, plus pair/unmountable variants for the supplemental
suite). The change callback feeds the emitted document back as the
`document` prop; equal-prop suppression preserves pending/undo/redo state.

- Pending gate: every successful edit sets `pending` — Accept/Discard appear,
  Undo enabled, Redo/Add-task disabled; a second edit needs Accept first.
  Undo while pending is a rollback (no redo entry); Discard likewise.
- Pointer drag: line endpoints and tile positions move by px-to-unit
  conversion against the canvas width; connections and order unchanged.
- Link: the Link button or Enter arms a source; Enter/click on a target adds
  a `Next` edge. Duplicate and saturated-Task links are rejected with the
  validation alert, no mutation, link stays armed; Escape disarms. Only
  unbounded-out kinds (Condition/Split) can gain a link.
- Keyboard: focused-tile ArrowRight/Home reorder; Ctrl+Z/Ctrl+Shift+Z
  undo/redo; Delete removes the node and shortcuts neighbours, pending Undo
  restores exactly.
- Rapid history: bursts walk the whole accepted history exactly;
  floor/ceiling overflow presses are no-ops; a new pending edit clears redo
  and redo-while-pending is a no-op; a Ctrl+Z burst on a pending edit is a
  rollback, then history undo, then floor no-op, leaving exactly one redo
  entry.
- Focus retention and per-editor scoping (bound commit): each editor gets a
  unique scope; focus, canvas-width, and pointer-capture lookups resolve
  inside that editor's root, never by global id lookup. Immediate focus is
  followed by a scheduled restore guarded by a monotonic stamp: restore
  fires only if the stamp is still current and focus was lost to
  body/none — an intentional move to a sentinel or another tile is not
  stolen, blur to body is restored, and the acted tile is preferred, then
  the selected node, then the selected edge. Escape, delete, undo, redo, and
  reorder retain acted-tile focus. Non-wasm builds keep cfg no-op stubs.

## Remaining gaps

1. Supplemental skips (401, still 5): the deferred-effect window is
   unobservable through animation-frame probes because production restore
   routes through the effect queue. Move-to-sentinel/other-tile,
   blur-restores, and unmount-before-effect semantics are implemented at the
   bound commit and probed, and the 442 suite now passes the two corrective
   accidental-loss/post-flush-blur checks, but the five 401 cases remain
   recorded skips in that suite and the during-`focus_id` blur distinction
   between mechanisms (a) and (b) is unresolved (only (c) is excluded).
2. Native macOS: no Blitz/desktop gesture evidence in this record
   (web/Chromium only). The criterion requires Web and macOS live passes
   through the production admin route.
3. Production path: the fixture mounts `GraphEditor` directly with no
   `GraphClient`/publication backend, by design. Publish persistence,
   permission-denied (`Viewer`) mount, and server re-check are proven only
   by Rust tests, not by this harness, and no production-route browser pass
   is claimed.
4. Unobservable in-harness: `pointercancel`/`lostpointercapture`,
   multi-touch/secondary-pointer drags, HTML5 order-handle drag, back-edge
   gesture creation (linking always creates `Next`), and Compact xy-drag
   (recorded skip/no-op; no canvas by design).
5. Rust evidence rebinding (narrowed, not closed): fresh dirty-tree runs
   are recorded at `df0f0515a42c76b3cefbd91ff40aa3b27dd46ec3` —
   `RUSTC_WRAPPER= cargo test --locked -p erpx-ui --lib graph_editor`
   52 passed, 0 failed (1156 filtered out), and
   `RUSTC_WRAPPER= cargo test --locked -p erpx-apps-product-ui --test
   rendered_tests` 57 passed, 0 failed — including WIP elsewhere, not a
   clean SHA rerun; non-blocking dependency compiler warnings were
   reported. A clean rerun bound to the acceptance HEAD remains required.
   The original 52-pass evidence is tested WIP on base `3807570382`
   (see Conditions), and the prior 129-pass bundle is at superseded
   `ff14913c8d`.
6. Invalid-edge criterion residual: invalid edges surface as alert text
   only, never rendered/highlighted as an edge. The reviewer must accept
   alert text as "show invalid edges before save", or it stays open.

## Status and next action

This file is a sanitized proof record only. It is not acceptance, not a
board update, and not a Done claim for GRAPH-22; Chromium fixture evidence
alone must not move GRAPH-22 to Done.

Next action for the lead: (a) decide whether to reconcile mechanisms
(a)/(b) for the during-`focus_id` blur pin or accept the diagnostic pin as
recorded; (b) dispatch a clean Rust 52-pass rerun at the acceptance HEAD
(the fresh dirty-tree run in gap 5 does not close the rebinding); (c)
require the native macOS Blitz pass and the production-route pass before
any Done decision, together with a ruling on gap 6.
