#!/usr/bin/env node
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const HOSTS = new Map([
  ["acme.jesadakorn.com", "acme"],
  ["northstar.jesadakorn.com", "northstar"],
  ["erpx-internal.jesadakorn.com", "erpx"],
]);
const FALLBACK_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const CODES = ["WORK_CONTEXT_CHANGED", "SESSION_EXPIRED", "COMPANY_REQUIRED", "WORK_ROLE_REQUIRED", "UNAUTHENTICATED", "WORKSPACE_PREFERENCE_CHANGED"];

function emit(obj) {
  process.stdout.write(JSON.stringify(obj) + "\n");
}

function hash12(text) {
  return createHash("sha256").update(text, "utf8").digest("hex").slice(0, 12);
}

function intEnv(name, fallback, min, max) {
  const raw = process.env[name];
  if (raw === undefined || raw === "") return fallback;
  const value = Number(raw);
  if (!Number.isInteger(value) || value < min || value > max) return null;
  return value;
}

function fail(msg) {
  emit({ step: "infra", ok: false, error: msg });
  process.exit(3);
}

function originMatches(urlValue, expected) {
  try {
    return new URL(urlValue).origin === expected;
  } catch {
    return false;
  }
}

function pageOriginMatches(page, expected) {
  try {
    return new URL(page.url()).origin === expected;
  } catch {
    return false;
  }
}

function helpText() {
  return [
    "Usage: node scripts/testing/foundation/window_isolation_probe.mjs [--help|--check|--self-test]",
    "Opt-in only: set ERPX_WINDOW_ISOLATION_PROBE=1 to launch browsers. Without it the probe prints a pending gate and exits 2.",
    "Opens two visible independent Playwright-core browser contexts on the registered dev Holding origin (default https://acme.jesadakorn.com/dom/).",
    "You sign in manually in each visible window through the normal sign-in flow. The probe never reads credentials, cookies, or storage, never fills forms, and never clicks Mark read, Save start page, or Sign out.",
    "Readings are taken only while the page origin equals the configured Holding origin. Sign-in transit through the central account host is waited through without reading that page, and the window B reload must succeed on the same origin.",
    "Window A and window B must show the authenticated Dioxus inbox with differing workspace labels (company, role, or branch) and differing inbox rows and counts.",
    "The probe then asks you to switch window A to a different company or role through the normal UI in that window, observes the label change, reloads window B over a successful response, and records isolation only from a fresh authenticated inbox; a changed B stays inconclusive because external writes are possible, and typed stale-context refusal stays a separate pending gate.",
    "Evidence lines are JSON on stdout with counts and SHA-256 hash prefixes only. Raw labels, task titles, identifiers, credentials, path values, and error texts are never printed.",
    "Exit codes: 0 help, --check ok, or --self-test ok; 1 --self-test failures; 2 PENDING gate (probe never emits a full PASS or a causal FAIL); 3 infra or timeout.",
    "Env: ERPX_WINDOW_ORIGIN, ERPX_WINDOW_PATH (default /dom/), ERPX_WINDOW_CHROME_PATH, ERPX_WINDOW_LOGIN_TIMEOUT_MS, ERPX_WINDOW_SWITCH_TIMEOUT_MS, ERPX_WINDOW_SNAPSHOT_TIMEOUT_MS, ERPX_WINDOW_OVERALL_TIMEOUT_MS, ERPX_WINDOW_VIEWPORT_WIDTH.",
    "ERPX_WINDOW_ORIGIN must be a bare https origin on a registered host with no path beyond /, no query, and no fragment. ERPX_WINDOW_PATH must be a plain slash path of letters, digits, dash, underscore, dot, and tilde; traversal, encoded, backslash, double-slash, query, and fragment forms fail closed.",
    "Registered hosts: acme.jesadakorn.com, northstar.jesadakorn.com, erpx-internal.jesadakorn.com. Loopback, account, retired, admin, ezze, and staging hosts fail closed as probe origins by design.",
    "--check validates configuration only. --self-test additionally covers config refusals, same-origin matching, denied reload, missing and stale evidence, and isolation success pending review. Both launch no browser and open no network connection.",
  ].join("\n");
}

function parseConfig() {
  const originRaw = process.env.ERPX_WINDOW_ORIGIN || "https://acme.jesadakorn.com";
  let url;
  try {
    url = new URL(originRaw);
  } catch {
    return { error: "ERPX_WINDOW_ORIGIN is not a valid URL" };
  }
  if (/[\s\\\u0000-\u001f\u007f]/.test(originRaw) || originRaw.includes("?") || originRaw.includes("#")) return { error: "origin is not a bare origin" };
  if (url.protocol !== "https:") return { error: "origin must use https" };
  if (url.username || url.password) return { error: "origin must not carry credentials" };
  if (url.port && url.port !== "443") return { error: "origin port must be the https default" };
  if (url.pathname !== "/" || url.search || url.hash) return { error: "origin must not carry a path, query, or fragment" };
  const host = url.hostname.toLowerCase();
  const slug = HOSTS.get(host);
  if (!slug) return { error: "origin host is not a registered Holding host" };
  let path = process.env.ERPX_WINDOW_PATH || "/dom/";
  if (!path.startsWith("/")) path = "/" + path;
  if (!/^\/[A-Za-z0-9._~/-]*$/.test(path) || path.includes("//") || path.split("/").some((seg) => seg === "." || seg === "..")) return { error: "probe path is invalid" };
  const loginMs = intEnv("ERPX_WINDOW_LOGIN_TIMEOUT_MS", 180000, 10000, 600000);
  const switchMs = intEnv("ERPX_WINDOW_SWITCH_TIMEOUT_MS", 180000, 10000, 600000);
  const snapMs = intEnv("ERPX_WINDOW_SNAPSHOT_TIMEOUT_MS", 60000, 5000, 300000);
  const overallMs = intEnv("ERPX_WINDOW_OVERALL_TIMEOUT_MS", 600000, 30000, 1800000);
  const width = intEnv("ERPX_WINDOW_VIEWPORT_WIDTH", 1440, 320, 3840);
  if (loginMs === null || switchMs === null || snapMs === null || overallMs === null || width === null) {
    return { error: "a timeout or viewport env value is not an in-range integer" };
  }
  const chromeEnv = process.env.ERPX_WINDOW_CHROME_PATH || "";
  return {
    host,
    slug,
    path,
    origin: "https://" + host,
    target: "https://" + host + path,
    loginMs,
    switchMs,
    snapMs,
    overallMs,
    width,
    chromePath: chromeEnv || (existsSync(FALLBACK_CHROME) ? FALLBACK_CHROME : ""),
  };
}

async function readRaw(page) {
  return page.evaluate(() => {
    const text = (el) => (el ? (el.textContent || "").replace(/\s+/g, " ").trim() : "");
    const all = (sel) => Array.from(document.querySelectorAll(sel));
    const users = all("header .fx-user").map(text).filter(Boolean);
    let workspace = users.slice(1).join(" ");
    if (!workspace) {
      const cap = document.querySelector("#fx-tile-ctx-0 .fx-tile-caption");
      workspace = text(cap);
    }
    const value = (id) => {
      const el = document.getElementById(id);
      const span = el ? el.querySelector(".fx-tile-value") : null;
      const digits = text(span).replace(/[^0-9]/g, "");
      return digits === "" ? null : Number(digits);
    };
    const rows = all("ul.fx-list button.fx-row").map((el) => el.getAttribute("aria-label") || "");
    const alerts = all('[role="alert"]').map(text).filter(Boolean);
    const titles = all(".fx-signin-title").map(text).filter(Boolean);
    const summary = document.querySelector('section[aria-label="Task summary"]');
    const signOut = document.getElementById("fx-sign-out");
    const h1 = text(document.querySelector("h1"));
    const canvasOnly = !document.querySelector(".fx-root") && !!document.querySelector("canvas");
    const body = text(document.body).slice(0, 4000);
    return {
      users,
      workspace,
      open: value("fx-tile-sum-0"),
      done: value("fx-tile-sum-1"),
      total: value("fx-tile-sum-2"),
      rows,
      alerts,
      titles,
      hasSummary: !!summary,
      hasSignOut: !!signOut,
      h1,
      canvasOnly,
      bodyHasClear: body.includes("Your inbox is clear"),
      bodyHasNoMatch: body.includes("No tasks match this view"),
    };
  });
}

function classify(raw) {
  const joined = raw.alerts.join(" ") + " " + raw.titles.join(" ");
  const codes = CODES.filter((code) => joined.includes(code));
  const has = (needle) => joined.includes(needle);
  let blocker = null;
  if (codes.includes("WORK_CONTEXT_CHANGED") || has("work context changed")) blocker = "STALE_CONTEXT";
  else if (raw.titles.includes("Sign-in required") || codes.includes("SESSION_EXPIRED") || codes.includes("UNAUTHENTICATED")) blocker = "SIGN_IN";
  else if (raw.titles.includes("Choose a workspace")) blocker = "WORKSPACE_CHOICE";
  else if (raw.titles.includes("Area not available")) blocker = "AREA_DENIED";
  else if (raw.titles.includes("Task not found")) blocker = "TASK_NOT_FOUND";
  else if (raw.titles.includes("Not available here yet")) blocker = "NOT_AVAILABLE";
  else if (raw.alerts.length > 0) blocker = "UI_ALERT";
  const authed = raw.hasSummary && raw.open !== null && raw.total !== null && blocker === null;
  return { blocker, codes, authed };
}

function snapshotOf(raw) {
  const label = raw.workspace;
  const sorted = [...raw.rows].sort();
  return {
    labelHash: label ? hash12(label) : null,
    labelParts: label ? label.split("·").map((part) => part.trim()).filter(Boolean).length : 0,
    rowsHash: hash12(sorted.join("\n")),
    rowCount: raw.rows.length,
    open: raw.open,
    done: raw.done,
    total: raw.total,
    hasSignOut: raw.hasSignOut,
    clear: raw.bodyHasClear,
  };
}

function remaining(deadline) {
  return Math.max(0, deadline - Date.now());
}

async function poll(page, expectedOrigin, timeoutMs, done) {
  const end = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < end) {
    let raw = null;
    if (pageOriginMatches(page, expectedOrigin)) {
      try {
        raw = await readRaw(page);
      } catch {
        raw = null;
      }
    }
    if (raw && pageOriginMatches(page, expectedOrigin)) {
      const cls = classify(raw);
      last = { raw, cls, snap: snapshotOf(raw) };
      if (done(last)) return last;
    } else if (!pageOriginMatches(page, expectedOrigin)) {
      last = null;
    }
    await page.waitForTimeout(600).catch(() => {});
  }
  return last;
}

async function openWindow(browser, cfg, name) {
  const ctx = await browser.newContext({
    viewport: { width: cfg.width, height: Math.round(cfg.width * 0.625) },
  });
  const page = await ctx.newPage();
  page.setDefaultTimeout(cfg.snapMs);
  await page.goto(cfg.target, { waitUntil: "load", timeout: cfg.snapMs });
  emit({ step: "window-open", window: name, host: cfg.host, width: cfg.width });
  return { ctx, page };
}

async function awaitWindow(page, name, cfg, deadline, manualText) {
  process.stderr.write(manualText + "\n");
  const budget = Math.min(cfg.loginMs, remaining(deadline));
  if (budget <= 0) return null;
  let canvasRun = 0;
  let got = await poll(page, cfg.origin, budget, (s) => {
    if (s.cls.authed) return true;
    if (s.raw.canvasOnly) {
      canvasRun += 1;
      return canvasRun >= 5;
    }
    canvasRun = 0;
    return false;
  });
  if (got && !pageOriginMatches(page, cfg.origin)) got = null;
  if (!got) return { raw: null, cls: { blocker: "NO_UI", codes: [], authed: false }, snap: null };
  emit({
    step: "window-state",
    window: name,
    authed: got.cls.authed,
    blocker: got.cls.blocker,
    codes: got.cls.codes,
    hasSignOut: got.raw.hasSignOut,
    h1MyInbox: got.raw.h1 === "My inbox",
    snap: got.snap,
  });
  return got;
}

function gateFor(cls) {
  if (!cls) return "PENDING_GATE_NO_UI";
  if (cls.blocker === "STALE_CONTEXT") return "PENDING_GATE_STALE_CONTEXT";
  if (cls.blocker === "SIGN_IN") return "PENDING_GATE_MANUAL_LOGIN";
  if (cls.blocker === "WORKSPACE_CHOICE") return "PENDING_GATE_WORKSPACE_CHOICE";
  if (cls.blocker === "AREA_DENIED") return "PENDING_GATE_AREA_DENIED";
  if (cls.blocker === "TASK_NOT_FOUND") return "PENDING_GATE_TASK_NOT_FOUND";
  if (cls.blocker === "NOT_AVAILABLE") return "PENDING_GATE_NOT_AVAILABLE";
  if (cls.blocker === "UI_ALERT") return "PENDING_GATE_UI_ALERT";
  return "PENDING_GATE_NO_UI";
}

function verdict(emitObj) {
  emit({ step: "verdict", ...emitObj });
  process.exitCode = emitObj.verdict === "PASS" ? 0 : emitObj.verdict === "FAIL" ? 1 : 2;
}

export function evaluateStatus(input) {
  const src = input && typeof input === "object" ? input : {};
  const labelsDiffer = src.labelsDiffer === true;
  const rowsDiffer = src.rowsDiffer === true;
  const countsDiffer = src.countsDiffer === true;
  const aSwitched = src.aSwitched === true;
  const staleDemonstrated = src.staleDemonstrated === true;
  const reloadOk = src.reloadOk === true;
  const bAuthed = src.bAuthed === true;
  const bUnchanged = src.bUnchanged === true ? true : src.bUnchanged === false ? false : null;
  const base = { labelsDiffer, rowsDiffer, countsDiffer, aSwitched, staleDemonstrated, reloadOk, bAuthed, bUnchanged, isolationObserved: false, fullC7: false };
  if (!labelsDiffer) return { verdict: "PENDING", gates: ["PENDING_GATE_CONTEXTS_NOT_DIFFERING"], checks: { ...base } };
  if (!rowsDiffer || !countsDiffer) return { verdict: "PENDING", gates: ["PENDING_GATE_FIXTURE_ROWS_NOT_DIFFERING"], checks: { ...base } };
  if (staleDemonstrated && !aSwitched) return { verdict: "PENDING", gates: ["PENDING_GATE_STALE_CONTEXT"], checks: { ...base } };
  if (!aSwitched) return { verdict: "PENDING", gates: ["PENDING_GATE_SWITCH_NOT_OBSERVED"], checks: { ...base } };
  if (!reloadOk) return { verdict: "PENDING", gates: ["PENDING_GATE_B_RELOAD_FAILED"], checks: { ...base } };
  if (!bAuthed) return { verdict: "PENDING", gates: [src.bBlocker === "STALE_CONTEXT" ? "PENDING_GATE_STALE_CONTEXT" : "PENDING_GATE_B_NOT_AUTHED_AFTER_RELOAD"], checks: { ...base } };
  if (bUnchanged === false) return { verdict: "PENDING", gates: ["PENDING_GATE_B_CHANGED_INCONCLUSIVE"], checks: { ...base } };
  if (bUnchanged !== true) return { verdict: "PENDING", gates: ["PENDING_GATE_B_RELOAD_FAILED"], checks: { ...base } };
  if (!staleDemonstrated) return { verdict: "PENDING", gates: ["PENDING_GATE_STALE_CONTEXT_NOT_DEMONSTRATED"], checks: { ...base, isolationObserved: true } };
  return { verdict: "PENDING", gates: ["PENDING_GATE_C7_REVIEW_REQUIRED"], checks: { ...base, isolationObserved: true } };
}

function runSelfTest() {
  const names = ["ERPX_WINDOW_ORIGIN", "ERPX_WINDOW_PATH", "ERPX_WINDOW_LOGIN_TIMEOUT_MS", "ERPX_WINDOW_SWITCH_TIMEOUT_MS", "ERPX_WINDOW_SNAPSHOT_TIMEOUT_MS", "ERPX_WINDOW_OVERALL_TIMEOUT_MS", "ERPX_WINDOW_VIEWPORT_WIDTH"];
  const saved = names.map((name) => [name, process.env[name]]);
  const results = [];
  const check = (name, ok) => results.push({ name, ok: ok === true });
  const cfgWith = (values) => {
    for (const name of names) delete process.env[name];
    for (const [key, value] of Object.entries(values)) process.env[key] = value;
    return parseConfig();
  };
  try {
    const def = cfgWith({});
    check("config-default", !def.error && def.host === "acme.jesadakorn.com" && def.slug === "acme" && def.origin === "https://acme.jesadakorn.com" && def.target === "https://acme.jesadakorn.com/dom/");
    const internal = cfgWith({ ERPX_WINDOW_ORIGIN: "https://erpx-internal.jesadakorn.com" });
    check("config-erpx-internal-slug", !internal.error && internal.slug === "erpx" && internal.origin === "https://erpx-internal.jesadakorn.com");
    const north = cfgWith({ ERPX_WINDOW_ORIGIN: "https://northstar.jesadakorn.com" });
    check("config-northstar", !north.error && north.slug === "northstar");
    check("config-admin-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "https://admin.jesadakorn.com" }).error);
    check("config-ezze-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "https://ezze-dev.jesadakorn.com" }).error);
    check("config-origin-path-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "https://acme.jesadakorn.com/dom/" }).error);
    check("config-origin-query-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "https://acme.jesadakorn.com/?next=/dom/" }).error);
    check("config-origin-fragment-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "https://acme.jesadakorn.com/#top" }).error);
    check("config-origin-http-denied", !!cfgWith({ ERPX_WINDOW_ORIGIN: "http://acme.jesadakorn.com" }).error);
    check("config-path-traversal-denied", !!cfgWith({ ERPX_WINDOW_PATH: "/dom/../admin/" }).error);
    check("config-path-encoded-denied", !!cfgWith({ ERPX_WINDOW_PATH: "/dom/%2e%2e/admin/" }).error);
    check("config-path-backslash-denied", !!cfgWith({ ERPX_WINDOW_PATH: "/dom\\admin/" }).error);
    check("config-path-double-slash-denied", !!cfgWith({ ERPX_WINDOW_PATH: "//acme.jesadakorn.com/dom/" }).error);
    check("config-path-query-denied", !!cfgWith({ ERPX_WINDOW_PATH: "/dom/?next=admin" }).error);
    check("origin-match-holding", originMatches("https://acme.jesadakorn.com/dom/", "https://acme.jesadakorn.com"));
    check("origin-account-not-read", !originMatches("https://account-dev-erpx.jesadakorn.com/sign-in", "https://acme.jesadakorn.com"));
    check("origin-foreign-denied", !originMatches("https://evil.example/dom/", "https://acme.jesadakorn.com") && !originMatches("not a url", "https://acme.jesadakorn.com"));
    const denied = evaluateStatus({ labelsDiffer: true, rowsDiffer: true, countsDiffer: true, aSwitched: true, staleDemonstrated: true, reloadOk: false, bAuthed: false, bBlocker: null, bUnchanged: null });
    check("denied-reload", denied.verdict === "PENDING" && denied.gates.includes("PENDING_GATE_B_RELOAD_FAILED"));
    check("missing-labels-evidence", evaluateStatus({}).gates.includes("PENDING_GATE_CONTEXTS_NOT_DIFFERING"));
    check("missing-rows-evidence", evaluateStatus({ labelsDiffer: true }).gates.includes("PENDING_GATE_FIXTURE_ROWS_NOT_DIFFERING"));
    check("stale-evidence", evaluateStatus({ labelsDiffer: true, rowsDiffer: true, countsDiffer: true, aSwitched: false, staleDemonstrated: true, reloadOk: false, bAuthed: false, bBlocker: null, bUnchanged: null }).gates.includes("PENDING_GATE_STALE_CONTEXT"));
    check("switch-not-observed", evaluateStatus({ labelsDiffer: true, rowsDiffer: true, countsDiffer: true, aSwitched: false, staleDemonstrated: false, reloadOk: false, bAuthed: false, bBlocker: null, bUnchanged: null }).gates.includes("PENDING_GATE_SWITCH_NOT_OBSERVED"));
    const success = evaluateStatus({ labelsDiffer: true, rowsDiffer: true, countsDiffer: true, aSwitched: true, staleDemonstrated: true, reloadOk: true, bAuthed: true, bBlocker: null, bUnchanged: true });
    check("isolation-success-pending-review", success.verdict === "PENDING" && success.gates.includes("PENDING_GATE_C7_REVIEW_REQUIRED") && success.checks.isolationObserved === true && success.checks.fullC7 === false);
    const observed = evaluateStatus({ labelsDiffer: true, rowsDiffer: true, countsDiffer: true, aSwitched: true, staleDemonstrated: false, reloadOk: true, bAuthed: true, bBlocker: null, bUnchanged: true });
    check("isolation-observed-stale-pending", observed.verdict === "PENDING" && observed.gates.includes("PENDING_GATE_STALE_CONTEXT_NOT_DEMONSTRATED") && observed.checks.isolationObserved === true);
  } finally {
    for (const [name, value] of saved) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  }
  const failed = results.filter((result) => !result.ok).map((result) => result.name);
  emit({ step: "self-test", ok: failed.length === 0, total: results.length, passed: results.length - failed.length, failed });
  process.exitCode = failed.length === 0 ? 0 : 1;
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes("--help") || args.includes("-h")) {
    process.stdout.write(helpText() + "\n");
    process.exitCode = 0;
    return;
  }
  if (args.includes("--self-test")) {
    runSelfTest();
    return;
  }
  const cfg = parseConfig();
  if (cfg.error) fail("config: " + cfg.error);
  emit({ step: "config", host: cfg.host, slug: cfg.slug, width: cfg.width });
  if (args.includes("--check")) {
    emit({ step: "check", ok: true });
    process.exitCode = 0;
    return;
  }
  if (process.env.ERPX_WINDOW_ISOLATION_PROBE !== "1") {
    verdict({ verdict: "PENDING", gates: ["PENDING_GATE_NOT_OPTED_IN"], checks: {} });
    return;
  }
  const deadline = Date.now() + cfg.overallMs;
  let browser = null;
  const live = [];
  try {
    try {
      const { chromium } = await import("playwright-core");
      browser = await chromium.launch({
        headless: false,
        executablePath: cfg.chromePath || undefined,
        args: ["--window-size=" + cfg.width + "," + Math.round(cfg.width * 0.7)],
      });
    } catch {
      fail("BROWSER_LAUNCH_FAILED");
    }
    const winA = await openWindow(browser, cfg, "A");
    live.push(winA);
    const gotA = await awaitWindow(winA.page, "A", cfg, deadline, "Window A (first window): sign in through the normal sign-in flow in this window, choose your workspace, and open the inbox. The probe waits for the authenticated inbox and never asks for your password.");
    if (!gotA || !gotA.raw) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_NO_UI"], checks: { stage: "A" } });
      return;
    }
    if (gotA.raw.canvasOnly && !gotA.cls.authed) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_RENDERER"], checks: { stage: "A", renderer: "canvas-no-dom" } });
      return;
    }
    if (!gotA.cls.authed) {
      verdict({ verdict: "PENDING", gates: [gateFor(gotA.cls)], checks: { stage: "A" } });
      return;
    }
    if (!gotA.snap.labelHash) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_WORKSPACE_LABEL_MISSING"], checks: { stage: "A", bothAuthed: true } });
      return;
    }
    const winB = await openWindow(browser, cfg, "B");
    live.push(winB);
    const gotB = await awaitWindow(winB.page, "B", cfg, deadline, "Window B (second window): sign in through the normal sign-in flow in this window and establish a DIFFERENT company, role, or branch than window A, then open the inbox. Use a separate existing session per window; do not reuse window A credentials through the probe.");
    if (!gotB || !gotB.raw) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_NO_UI"], checks: { stage: "B", a: gotA.snap } });
      return;
    }
    if (gotB.raw.canvasOnly && !gotB.cls.authed) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_RENDERER"], checks: { stage: "B", renderer: "canvas-no-dom", a: gotA.snap } });
      return;
    }
    if (!gotB.cls.authed) {
      verdict({ verdict: "PENDING", gates: [gateFor(gotB.cls)], checks: { stage: "B", a: gotA.snap } });
      return;
    }
    if (!gotB.snap.labelHash) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_WORKSPACE_LABEL_MISSING"], checks: { stage: "B", a: gotA.snap, b: gotB.snap } });
      return;
    }
    const labelsDiffer = gotA.snap.labelHash !== gotB.snap.labelHash;
    const rowsDiffer = gotA.snap.rowsHash !== gotB.snap.rowsHash;
    const countsDiffer = gotA.snap.total !== gotB.snap.total || gotA.snap.open !== gotB.snap.open;
    emit({ step: "compare-initial", labelsDiffer, rowsDiffer, countsDiffer, a: gotA.snap, b: gotB.snap });
    if (!labelsDiffer) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_CONTEXTS_NOT_DIFFERING"], checks: { labelsDiffer, rowsDiffer, countsDiffer } });
      return;
    }
    if (!rowsDiffer || !countsDiffer) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_FIXTURE_ROWS_NOT_DIFFERING"], checks: { labelsDiffer, rowsDiffer, countsDiffer } });
      return;
    }
    process.stderr.write("Switch step: in window A only, switch to a different company or role through the normal UI for this window (for example the gateway work-role picker), then return to this inbox page and reload it so the new workspace label shows. Do not change window B. The probe observes the window A workspace label change; it performs no switch itself because the Dioxus inbox screen has no company-switch control and clicking area tiles, Save start page, or task actions would change view or business data instead.\n");
    const before = gotA.snap.labelHash;
    const switchBudget = Math.min(cfg.switchMs, remaining(deadline));
    let switched = switchBudget > 0 ? await poll(winA.page, cfg.origin, switchBudget, (s) => (s.cls.authed && s.snap.labelHash && s.snap.labelHash !== before) || s.cls.blocker === "STALE_CONTEXT") : null;
    if (switched && !pageOriginMatches(winA.page, cfg.origin)) switched = null;
    if (!switched || !switched.raw) {
      verdict({ verdict: "PENDING", gates: ["PENDING_GATE_SWITCH_TIMEOUT"], checks: { labelsDiffer, rowsDiffer, countsDiffer, aSwitched: false } });
      return;
    }
    emit({ step: "switch-observed", blocker: switched.cls.blocker, codes: switched.cls.codes, a: switched.snap });
    if (switched.cls.blocker === "STALE_CONTEXT") {
      verdict(evaluateStatus({ labelsDiffer, rowsDiffer, countsDiffer, aSwitched: false, staleDemonstrated: switched.cls.codes.includes("WORK_CONTEXT_CHANGED"), reloadOk: false, bAuthed: false, bBlocker: null, bUnchanged: null }));
      return;
    }
    if (!switched.cls.authed || !switched.snap.labelHash || switched.snap.labelHash === before) {
      verdict(evaluateStatus({ labelsDiffer, rowsDiffer, countsDiffer, aSwitched: false, staleDemonstrated: false, reloadOk: false, bAuthed: false, bBlocker: null, bUnchanged: null }));
      return;
    }
    const aAfter = switched.snap;
    process.stderr.write("Refreshing window B now to recheck that window A switch left it unchanged.\n");
    let reloadOk = false;
    try {
      const response = await winB.page.reload({ waitUntil: "load", timeout: cfg.snapMs });
      reloadOk = response !== null && response.ok() && originMatches(response.url(), cfg.origin) && pageOriginMatches(winB.page, cfg.origin);
    } catch {
      reloadOk = false;
    }
    let gotB2 = null;
    if (reloadOk) {
      const refreshBudget = Math.min(Math.max(cfg.snapMs, 120000), remaining(deadline));
      gotB2 = refreshBudget > 0 ? await poll(winB.page, cfg.origin, refreshBudget, (s) => (s.cls.authed && s.raw.h1 === "My inbox") || s.cls.blocker === "STALE_CONTEXT") : null;
      if (gotB2 && !pageOriginMatches(winB.page, cfg.origin)) gotB2 = null;
    }
    const bAuthed = !!(gotB2 && gotB2.raw && gotB2.cls.authed && gotB2.raw.h1 === "My inbox");
    const bUnchanged = bAuthed ? gotB2.snap.labelHash === gotB.snap.labelHash && gotB2.snap.rowsHash === gotB.snap.rowsHash && gotB2.snap.total === gotB.snap.total && gotB2.snap.open === gotB.snap.open && gotB2.snap.done === gotB.snap.done : null;
    if (bAuthed) emit({ step: "compare-b-after-refresh", bUnchanged, bBefore: gotB.snap, bAfter: gotB2.snap });
    const result = evaluateStatus({ labelsDiffer, rowsDiffer, countsDiffer, aSwitched: true, staleDemonstrated: false, reloadOk, bAuthed, bBlocker: gotB2 && gotB2.raw ? gotB2.cls.blocker : null, bUnchanged });
    result.checks.aAfter = aAfter;
    result.checks.bBefore = gotB.snap;
    if (bAuthed) result.checks.bAfter = gotB2.snap;
    verdict(result);
  } catch {
    if (process.exitCode === 3) return;
    emit({ step: "infra", ok: false, error: "PROBE_INFRA_FAILED" });
    process.exitCode = 3;
  } finally {
    for (const w of live) {
      await w.ctx.close().catch(() => {});
    }
    if (browser) await browser.close().catch(() => {});
  }
}

const isCli = typeof process.argv[1] === "string" && process.argv[1] !== "" && import.meta.url === pathToFileURL(resolve(process.argv[1])).href;
if (isCli) {
  main().then(() => {
    if (process.exitCode === undefined) process.exitCode = 2;
  });
}
