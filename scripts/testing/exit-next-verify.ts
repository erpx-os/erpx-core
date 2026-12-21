import { execFileSync } from "node:child_process";
import { repositoryRoot } from "./catalogue";
import { writeJsonOutput } from "./json-output";

export type ExitNextLeg = { id: string; verdict: "pass" | "fail" | "unknown"; evidence: string[] };
export type ExitNextReport = {
  schema: 1;
  head: string;
  mode: "case" | "handler";
  subject: string;
  legs: ExitNextLeg[];
  verdict: "RETIRE_READY" | "NOT_VERIFIED" | "UNKNOWN";
  limitation: string;
};

function git(args: string[]): string {
  return execFileSync("git", args, { cwd: repositoryRoot, encoding: "utf8", maxBuffer: 67108864 });
}

function gitMaybe(args: string[]): string | undefined {
  try { return git(args); } catch { return undefined; }
}

function headContent(path: string): string | undefined {
  return gitMaybe(["show", `HEAD:${path}`]);
}

function inHeadTree(path: string): boolean {
  return (gitMaybe(["ls-tree", "HEAD", "--", path]) ?? "").trim().length > 0;
}

function grepFiles(pattern: string, fixed = true): string[] {
  const args = ["grep", "-I", "-l", "--full-name"];
  if (fixed) args.push("-F");
  args.push("-e", pattern, "HEAD", "--");
  const out = gitMaybe(args);
  if (out === undefined) return [];
  return out.split("\n").map(line => line.replace(/^HEAD:/, "")).filter(Boolean).sort();
}

function parseCsv(text: string): Record<string, string>[] {
  const lines = text.split("\n").filter(line => line.length > 0);
  const header = splitCsvLine(lines[0] ?? "");
  return lines.slice(1).map(line => {
    const cells = splitCsvLine(line);
    const row: Record<string, string> = {};
    header.forEach((key, index) => { row[key] = cells[index] ?? ""; });
    return row;
  });
}

function splitCsvLine(line: string): string[] {
  const cells: string[] = [];
  let cell = "";
  let quoted = false;
  for (let index = 0; index < line.length; index++) {
    const ch = line[index]!;
    if (quoted) {
      if (ch === '"' && line[index + 1] === '"') { cell += '"'; index++; }
      else if (ch === '"') quoted = false;
      else cell += ch;
    } else if (ch === '"') quoted = true;
    else if (ch === ",") { cells.push(cell); cell = ""; }
    else cell += ch;
  }
  cells.push(cell);
  return cells;
}

function leg(id: string, verdict: ExitNextLeg["verdict"], evidence: string[]): ExitNextLeg {
  return { id, verdict, evidence };
}

function firstSpecifier(content: string | undefined): string | undefined {
  if (!content) return undefined;
  const match = content.match(/from\s+["']([^"']+)["']/);
  return match?.[1];
}

function suiteEntry(testId: string): Record<string, unknown> | undefined {
  const raw = headContent("tests/catalogue/suite-manifest.json");
  if (!raw) return undefined;
  const manifest = JSON.parse(raw) as { suites?: Record<string, unknown>[] };
  return (manifest.suites ?? []).find(suite => suite.id === testId);
}

function bodyMarkers(body: string): Record<string, boolean> {
  return {
    deniedStatus: /(?:403|401|denied|forbidden)/i.test(body),
    sqlReread: /(?:query_as|SELECT\s+|pool|sqlx)/i.test(body),
    replay: /(?:replay|idempoten)/i.test(body),
    staleVersion: /(?:stale|version conflict|optimistic|409)/i.test(body),
    noWriteOnDenial: /(?:after_denied|no.?write|count\(\*\)::bigint)/i.test(body),
    screenParity: /(?:standalone|Shell|Open in ERPX|Dioxus|screen)/i.test(body),
    canonicalLink: /(?:canonical|page\.goto|navigate|href)/i.test(body),
  };
}

function verifyCase(sourceId: string, head: string): ExitNextReport {
  const routesText = headContent("docs/status/foundation/inventory/routes.csv") ?? "";
  const casesText = headContent("docs/status/foundation/trace/cases.csv") ?? "";
  const route = parseCsv(routesText).find(row => row.source_id === sourceId);
  const kase = parseCsv(casesText).find(row => row.source_id === sourceId);
  const legs: ExitNextLeg[] = [];
  if (!route || !kase) {
    legs.push(leg("V0-identity", "fail", [`source_id ${sourceId} absent from routes.csv or cases.csv at HEAD`]));
    return finish(head, "case", sourceId, legs);
  }
  const sourcePath = route.source_path ?? "";
  const present = inHeadTree(sourcePath);
  legs.push(leg("V0-identity", present ? "pass" : "fail", [
    `case ${kase.case_id} source_path ${sourcePath}`,
    present ? "legacy file present in HEAD tree" : "legacy file ABSENT from HEAD tree while register row remains",
    `canonical_url_path ${kase.canonical_url_path}`,
    `parallel_slot ${route.parallel_slot || "(none)"} is_url_alias ${kase.is_url_alias ?? ""} alias_group_id ${kase.alias_group_id ?? ""}`,
  ]));
  const legacyBody = present ? headContent(sourcePath) : undefined;
  const targetSpecifier = firstSpecifier(legacyBody);
  const sliceFiles = new Set([sourcePath]);
  let targetPath: string | undefined;
  if (targetSpecifier?.startsWith("@erpx/")) {
    const rest = targetSpecifier.slice("@erpx/".length);
    const slash = rest.indexOf("/");
    const pkg = rest.slice(0, slash);
    const sub = rest.slice(slash + 1);
    const owner = pkg.replace(/-(ui|server)$/, "");
    const candidates = [
      `modules/${owner}/ui/src/${sub}`,
      `modules/${owner}/server/src/${sub}`,
      `modules/${pkg}/src/${sub}`,
      `products/${owner}/ui/src/${sub}`,
      `products/${owner}/ui-dioxus/src/${sub}`,
      `platform/${owner}/src/${sub}`,
      `platform/${pkg}/src/${sub}`,
    ];
    for (const candidate of candidates) {
      if (inHeadTree(`${candidate}.tsx`)) { targetPath = `${candidate}.tsx`; break; }
      if (inHeadTree(`${candidate}.ts`)) { targetPath = `${candidate}.ts`; break; }
    }
    if (targetPath) sliceFiles.add(targetPath);
  }
  const importers = targetSpecifier ? grepFiles(targetSpecifier) : [];
  const outside = importers.filter(file => !sliceFiles.has(file));
  const workplaceManifests = grepFiles('"@erpx/platform-workplace"', true).filter(file => file.endsWith("package.json"));
  legs.push(leg("V1-consumers", outside.length === 0 ? "pass" : "fail", [
    `re-export target ${targetSpecifier ?? "(none parsed)"} resolved ${targetPath ?? "(unresolved)"}`,
    `importers at HEAD ${importers.length}: ${importers.join(", ") || "(none)"}`,
    `importers outside slice ${outside.length}: ${outside.join(", ") || "(none)"}`,
    `manifests depending on @erpx/platform-workplace at HEAD ${workplaceManifests.length} (RUNTIME zero-consumer condition)`,
    present && sourcePath.startsWith("apps/") ? "legacy file is an app-hosted route served by the Next gateway until a replacement serves the canonical path" : "",
  ].filter(Boolean)));
  const testId = route.test_id || kase.test_id || "";
  const suite = testId ? suiteEntry(testId) : undefined;
  const suiteFiles = (suite?.files as string[] | undefined) ?? [];
  const suitePresent = suiteFiles.filter(file => inHeadTree(file));
  const cargo = suite?.cargo as { targets?: string[] } | undefined;
  const composition = headContent("platform/composition/Cargo.toml") ?? "";
  const registered = (cargo?.targets ?? []).filter(target => composition.includes(`name = "${target}"`));
  const selectRs = headContent("apps/launcher/src/select.rs") ?? "";
  const slug = matchingSlug(selectRs, route.legacy_app ?? "");
  legs.push(leg("V2-replacement", testId && suite && suitePresent.length > 0 && registered.length > 0 && slug ? "pass" : "fail", [
    `test_id ${testId || "(empty)"}`,
    `suite entry ${suite ? "present" : "ABSENT"} files ${suiteFiles.join(", ") || "(none)"} present-at-head ${suitePresent.join(", ") || "(none)"}`,
    `composition [[test]] registered ${registered.join(", ") || "(none)"}`,
    `launcher select slug for app ${route.legacy_app} ${slug ?? "ABSENT"}`,
    `proposed crate ${kase.rust_crates_proposed} verified_owner ${route.verified_owner || "(empty)"}`,
  ]));
  const bodies = suitePresent.map(file => headContent(file) ?? "").join("\n");
  const markers = bodyMarkers(bodies);
  const needed = ["deniedStatus", "sqlReread", "replay", "screenParity", "canonicalLink"];
  const missing = needed.filter(key => !markers[key as keyof typeof markers]);
  legs.push(leg("V3-behavior", missing.length === 0 ? "pass" : "fail", [
    `executed-by-this-tool: no (host read-only check; cargo/Postgres runs are container-bound and were not invoked)`,
    `body markers ${JSON.stringify(markers)}`,
    missing.length ? `missing required markers ${missing.join(", ")}` : "all required markers present in read test bodies (association read, not a recorded pass at this candidate)",
    `stale-version marker ${markers.staleVersion} (informational; section 4 data row requires stale rejection)`,
  ]));
  const verdictFields = [
    `verification_status=${kase.verification_status}`,
    `signoff_status=${kase.signoff_status}`,
    `permission_status=${kase.permission_status}`,
    `expected_allow=${kase.expected_allow || "(empty)"}`,
    `expected_deny=${kase.expected_deny || "(empty)"}`,
    `expected_failure=${kase.expected_failure || "(empty)"}`,
    `verified_owner=${route.verified_owner || "(empty)"}`,
    `permission=${route.permission || "(empty)"}`,
    `evidence=${route.evidence || "(empty)"}`,
    `reason_if_retired=${route.reason_if_retired || "(empty)"}`,
  ];
  const registerPass = kase.verification_status === "verified" && kase.signoff_status === "signed_off"
    && kase.permission_status !== "pending_owner_review" && kase.expected_allow !== ""
    && kase.expected_deny !== "" && kase.expected_failure !== "" && route.verified_owner !== ""
    && route.evidence !== "" && route.reason_if_retired !== "";
  legs.push(leg("V4-register", registerPass ? "pass" : "fail", verdictFields));
  const history = gitMaybe(["log", "--all", "--format=%H", "-1", "--", sourcePath])?.trim();
  legs.push(leg("V5-rollback", present || history ? "pass" : "fail", [
    present ? "legacy file present at HEAD; retaining it is the rollback state" : `latest committed touch ${history || "(none)"}; rollback is git revert of the deletion commit`,
  ]));
  return finish(head, "case", sourceId, legs);
}

function matchingSlug(selectRs: string, legacyApp: string): string | undefined {
  if (!selectRs || !legacyApp) return undefined;
  if (selectRs.includes(`"${legacyApp}"`)) return legacyApp;
  if (legacyApp === "launcher" && selectRs.includes('"apps"')) return "apps";
  return undefined;
}

function verifyHandler(apiPath: string, head: string): ExitNextReport {
  const raw = headContent("docs/status/next-api-route-retirement.json") ?? "{}";
  const register = JSON.parse(raw) as { sourceSha?: string; routes?: Record<string, unknown>[] };
  const row = (register.routes ?? []).find(r => r.path === apiPath);
  const legs: ExitNextLeg[] = [];
  if (!row) {
    legs.push(leg("V0-identity", "fail", [`api path ${apiPath} absent from next-api-route-retirement.json at HEAD`]));
    return finish(head, "handler", apiPath, legs);
  }
  const handler = String(row.handler ?? "");
  const present = inHeadTree(handler);
  legs.push(leg("V0-identity", "pass", [
    `handler ${handler} present-at-head ${present} (register status ${String(row.status)})`,
    `methods ${JSON.stringify(row.methods)} class ${String(row.class)} catchAll ${String(row.catchAll)}`,
    `register sourceSha ${register.sourceSha ?? ""} head ${head} stale=${register.sourceSha !== head}`,
  ]));
  const consumers = (row.consumers as string[] | undefined) ?? [];
  const liveConsumers = consumers.filter(file => inHeadTree(file));
  const workplaceManifests = grepFiles('"@erpx/platform-workplace"', true).filter(file => file.endsWith("package.json"));
  legs.push(leg("V1-consumers", liveConsumers.length === 0 && !present ? "pass" : "fail", [
    `register consumers ${consumers.length} live-at-head ${liveConsumers.length}: ${liveConsumers.join(", ") || "(none)"}`,
    `handler present ${present}`,
    `manifests depending on @erpx/platform-workplace at HEAD ${workplaceManifests.length}`,
  ]));
  const rust = (row.rust as Record<string, unknown>[] | undefined) ?? [];
  const rustClean = rust.length > 0 && rust.every(entry => entry.executesSql === true && !String(entry.owner ?? "").includes("unmounted"));
  legs.push(leg("V2-replacement", row.deleteReady === true && rustClean ? "pass" : "fail", [
    `deleteReady ${String(row.deleteReady)} blockers ${JSON.stringify(row.blockers ?? [])}`,
    `rust entries ${rust.length} all-executesSql-and-mounted ${rustClean}`,
    `gatewayEntries ${JSON.stringify(row.gatewayEntries ?? [])}`,
  ]));
  legs.push(leg("V3-behavior", "unknown", [
    "handler register asserts a route-gone/native-payload test in the deleteReady definition; this tool does not execute it",
    "no per-case test_id join exists for workplace/package API handlers in cases.csv; equivalence must be read from the named test body by the lead",
  ]));
  const casesText = headContent("docs/status/foundation/trace/cases.csv") ?? "";
  const caseHit = casesText.includes(handler);
  legs.push(leg("V4-register", "fail", [
    `cases.csv row for handler ${caseHit ? "present" : "ABSENT"} (handler surfaces sit outside the case denominator)`,
    `register stale=${register.sourceSha !== head}; counts in the register are a scout snapshot, not candidate evidence`,
  ]));
  const history = gitMaybe(["log", "--all", "--format=%H", "-1", "--", handler])?.trim();
  legs.push(leg("V5-rollback", present || history ? "pass" : "fail", [
    present ? "handler present at HEAD; retaining it is the rollback state" : `latest committed touch ${history || "(none)"}; rollback is git revert of the deletion commit`,
  ]));
  return finish(head, "handler", apiPath, legs);
}

function finish(head: string, mode: ExitNextReport["mode"], subject: string, legs: ExitNextLeg[]): ExitNextReport {
  const verdict: ExitNextReport["verdict"] = legs.some(entry => entry.verdict === "unknown")
    ? (legs.some(entry => entry.verdict === "fail") ? "NOT_VERIFIED" : "UNKNOWN")
    : legs.every(entry => entry.verdict === "pass") ? "RETIRE_READY" : "NOT_VERIFIED";
  return {
    schema: 1,
    head,
    mode,
    subject,
    legs,
    verdict,
    limitation: "Read-only HEAD-tree verification. Passing legs prove registered, mounted and body-read evidence only; executed behavior at a clean candidate with a different reviewer remains the lead final-gate duty. This tool retires nothing.",
  };
}

function main(): void {
  const args = process.argv.slice(2);
  const caseArg = args.find(arg => arg.startsWith("--case="))?.slice("--case=".length);
  const handlerArg = args.find(arg => arg.startsWith("--handler="))?.slice("--handler=".length);
  if ((caseArg && handlerArg) || (!caseArg && !handlerArg) || args.length !== 1) {
    throw new Error("USAGE: bun scripts/testing/exit-next-verify.ts --case=<source_id> | --handler=<api_path>");
  }
  const head = git(["rev-parse", "HEAD"]).trim();
  const report = caseArg ? verifyCase(caseArg, head) : verifyHandler(handlerArg!, head);
  writeJsonOutput(report);
  process.exit(report.verdict === "RETIRE_READY" ? 0 : 1);
}

if (import.meta.main) {
  try { main(); } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    process.exit(2);
  }
}
