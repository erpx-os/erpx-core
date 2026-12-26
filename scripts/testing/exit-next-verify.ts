import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";
import { repositoryRoot, resolveImport } from "./catalogue";
import { writeJsonOutput } from "./json-output";
import { parseWorkspaceSource } from "./workspace-imports";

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

function gitGrep(args: string[]): string {
  try { return git(args); } catch (error) {
    if ((error as { status?: unknown }).status === 1) return "";
    throw error;
  }
}

function grepFilesIn(pattern: string, paths?: string[]): string[] {
  const args = ["grep", "-I", "-l", "--full-name", "-F", "-e", pattern, "HEAD", "--", ...(paths ?? [])];
  const out = gitGrep(args);
  return out.split("\n").map(line => line.replace(/^HEAD:/, "")).filter(Boolean).sort();
}

function grepFiles(pattern: string, fixed = true): string[] {
  if (fixed) return grepFilesIn(pattern);
  const args = ["grep", "-I", "-l", "--full-name", "-e", pattern, "HEAD", "--"];
  const out = gitGrep(args);
  return out.split("\n").map(line => line.replace(/^HEAD:/, "")).filter(Boolean).sort();
}

const codePaths = ["*.ts", "*.tsx", "*.js", "*.jsx", "*.mts", "*.cts", "*.mjs", "*.cjs"];

function grepCode(pattern: string): string[] {
  return grepFilesIn(pattern, codePaths);
}

let treeCache: Set<string> | undefined;

function treePaths(): Set<string> {
  if (treeCache) return treeCache;
  const out = gitMaybe(["ls-tree", "-r", "--name-only", "HEAD"]) ?? "";
  treeCache = new Set(out.split("\n").filter(Boolean));
  return treeCache;
}

type Pkg = { name: string; dir: string; exports: Record<string, string>; hasExports: boolean; deps: string[] };

let pkgCache: Pkg[] | undefined;

function pkgs(): Pkg[] {
  if (pkgCache) return pkgCache;
  const out: Pkg[] = [];
  for (const file of treePaths()) {
    if (!file.endsWith("package.json")) continue;
    const raw = headContent(file);
    if (!raw) continue;
    try {
      const data = JSON.parse(raw) as { name?: string; exports?: Record<string, unknown>; dependencies?: Record<string, unknown>; devDependencies?: Record<string, unknown>; peerDependencies?: Record<string, unknown> };
      const exp: Record<string, string> = {};
      for (const [key, value] of Object.entries(data.exports ?? {})) if (typeof value === "string") exp[key] = value;
      out.push({
        name: data.name ?? "",
        dir: file.slice(0, file.length - "package.json".length).replace(/\/$/, ""),
        exports: exp,
        hasExports: Object.keys(data.exports ?? {}).length > 0,
        deps: [...Object.keys(data.dependencies ?? {}), ...Object.keys(data.devDependencies ?? {}), ...Object.keys(data.peerDependencies ?? {})],
      });
    } catch { continue; }
  }
  pkgCache = out.sort((a, b) => b.dir.length - a.dir.length);
  return pkgCache;
}

function normPath(path: string): string {
  const parts: string[] = [];
  for (const seg of path.split("/")) {
    if (!seg || seg === ".") continue;
    if (seg === "..") {
      if (parts.length > 0 && parts[parts.length - 1] !== "..") parts.pop();
      else parts.push("..");
    }
    else parts.push(seg);
  }
  return parts.join("/");
}

function probe(path: string): string | undefined {
  const tree = treePaths();
  const exts = ["", ".tsx", ".ts", ".jsx", ".js", ".mts", ".cts", ".mjs", ".cjs", ".d.ts"];
  for (const ext of exts) if (tree.has(path + ext)) return path + ext;
  for (const ext of exts.slice(1)) if (tree.has(`${path}/index${ext}`)) return `${path}/index${ext}`;
  return undefined;
}

function resolveSpecifier(spec: string, fromFile: string): string | undefined {
  const shared = resolveImport(fromFile, spec, treePaths());
  if (shared) return shared;
  if (spec.startsWith("@erpx/")) {
    const rest = spec.slice("@erpx/".length);
    const slash = rest.indexOf("/");
    const pkgName = "@erpx/" + (slash < 0 ? rest : rest.slice(0, slash));
    const sub = slash < 0 ? "" : rest.slice(slash + 1);
    const pkg = pkgs().find(entry => entry.name === pkgName);
    if (pkg) {
      const key = "." + (sub ? "/" + sub : "");
      const mapped = pkg.exports[key];
      if (mapped) {
        const joined = normPath(`${pkg.dir}/${mapped}`);
        if (treePaths().has(joined)) return joined;
        return probe(joined.replace(/\.[a-z]+$/, ""));
      }
      if (pkg.hasExports) return undefined;
      if (sub) return probe(normPath(`${pkg.dir}/src/${sub}`)) ?? probe(normPath(`${pkg.dir}/${sub}`));
      return undefined;
    }
    const bare = pkgName.slice("@erpx/".length);
    const base = bare.replace(/-(ui|server)$/, "");
    const owners = [...new Set([bare, base, base.replace(/^product-/, ""), bare.replace(/^platform-/, ""), base.replace(/^platform-/, "")])];
    const hits = new Set<string>();
    for (const owner of owners) {
      for (const dir of [`modules/${owner}/ui/src`, `modules/${owner}/server/src`, `modules/${owner}/src`, `products/${owner}/ui/src`, `products/${owner}/ui-dioxus/src`, `platform/${owner}/src`, `apps/${owner}/src`]) {
        const hit = probe(`${dir}/${sub}`);
        if (hit) hits.add(hit);
      }
    }
    return hits.size === 1 ? [...hits][0]! : undefined;
  }
  if (spec.startsWith("./") || spec.startsWith("../")) {
    const dir = fromFile.includes("/") ? fromFile.slice(0, fromFile.lastIndexOf("/")) : "";
    return probe(normPath(`${dir}/${spec}`));
  }
  return undefined;
}

function owningPkg(file: string): Pkg | undefined {
  return pkgs().find(pkg => pkg.dir !== "" && (file === pkg.dir || file.startsWith(pkg.dir + "/")));
}

function reverseSpec(file: string): string | undefined {
  for (const pkg of pkgs()) {
    for (const [key, target] of Object.entries(pkg.exports)) {
      if (normPath(`${pkg.dir}/${target}`) === file) return pkg.name + key.slice(1);
    }
  }
  return undefined;
}

function workplaceManifestList(): string[] {
  const all = pkgs();
  return grepFiles('"@erpx/platform-workplace"', true)
    .filter(file => file.endsWith("package.json"))
    .filter(file => {
      const pkg = all.find(entry => `${entry.dir ? `${entry.dir}/` : ""}package.json` === file);
      return !(pkg?.name === "@erpx/platform-workplace" && !pkg.deps.includes("@erpx/platform-workplace"));
    });
}

function stripExt(path: string): string {
  return path.replace(/\.d\.(?:c|m)?[tj]sx?$|\.(?:c|m)?[tj]sx?$/, "");
}

function fragOf(file: string): string {
  return stripExt(file).split("/").slice(-2).join("/");
}

function specTarget(spec: string, fromFile: string): string {
  if (spec.startsWith("./") || spec.startsWith("../")) {
    const dir = fromFile.includes("/") ? fromFile.slice(0, fromFile.lastIndexOf("/")) : "";
    return stripExt(normPath(`${dir}/${spec}`));
  }
  return stripExt(spec);
}

type Specs = { all: string[]; runtime: string[]; reexports: string[]; dynamicOpen: number[] };

function parseSpecs(body: string, file = "source.ts"): Specs {
  const modules = parseWorkspaceSource(file, body).modules;
  const reexports = new Set<string>();
  const visit = (node: ts.Node) => {
    if (ts.isExportDeclaration(node) && node.moduleSpecifier && ts.isStringLiteral(node.moduleSpecifier)) reexports.add(node.moduleSpecifier.text);
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile(file, body, ts.ScriptTarget.Latest, true));
  const dynamicOpen: number[] = [];
  body.split("\n").forEach((line, index) => {
    if (/\bimport\s*\(\s*(?![\"'`])/.test(line) || /\brequire\s*\(\s*(?![\"'`])/.test(line) || /\bimport\s*\(\s*`[^`]*\$\{/.test(line) || /\brequire\s*\(\s*`[^`]*\$\{/.test(line)) dynamicOpen.push(index + 1);
  });
  return { all: [...new Set(modules.map(mod => mod.specifier))].sort(), runtime: [...new Set(modules.filter(mod => mod.runtime).map(mod => mod.specifier))].sort(), reexports: [...reexports].sort(), dynamicOpen };
}

function isNextEntry(path: string): boolean {
  return (path.includes("/src/app/") || path.includes("/src/pages/")) && /\/(page|layout|route|middleware|instrumentation|default|loading|error|global-error|not-found|forbidden|template)\.[tj]sx?$/.test(path);
}

function sliceClosure(sourcePath: string, legacyBody: string | undefined): { files: Set<string>; specs: Map<string, Specs> } {
  const files = new Set<string>([sourcePath]);
  const specs = new Map<string, Specs>();
  const queue = [sourcePath];
  while (queue.length > 0) {
    const file = queue.shift()!;
    const parsed = parseSpecs(file === sourcePath ? (legacyBody ?? "") : (headContent(file) ?? ""), file);
    specs.set(file, parsed);
    const importerDir = owningPkg(file)?.dir ?? "";
    for (const spec of parsed.runtime) {
      const resolved = resolveSpecifier(spec, file);
      if (!resolved || files.has(resolved)) continue;
      if (parsed.reexports.includes(spec) || (owningPkg(resolved)?.dir ?? "") === importerDir) { files.add(resolved); queue.push(resolved); }
    }
  }
  return { files, specs };
}

function findConsumers(slice: Set<string>, seedSpecs: string[]): string[] {
  const probes = new Set<string>(seedSpecs);
  for (const spec of seedSpecs) {
    if (spec.startsWith("@erpx/") && !spec.startsWith("@erpx/platform-workplace")) probes.add(spec.split("/").slice(0, 2).join("/"));
  }
  for (const file of slice) probes.add(fragOf(file));
  const patterns = [...probes, "\"./", "'./", "\"../", "'../", "`./", "`../", "\"@/", "'@/", "`@/"];
  const out = gitGrep(["grep", "-I", "-n", "--full-name", "-F", ...patterns.flatMap(pattern => ["-e", pattern]), "HEAD", "--", ...codePaths]);
  const hits = new Set<string>();
  for (const line of out.split("\n")) {
    const match = /^HEAD:([^:]+):\d+:(.*)$/.exec(line);
    if (!match) continue;
    const cand = match[1]!;
    if (slice.has(cand) || hits.has(cand)) continue;
    for (const quoted of match[2]!.matchAll(/["'`]([^"'`]+)["'`]/g)) {
      const spec = quoted[1]!;
      if (!spec.startsWith("./") && !spec.startsWith("../") && !spec.startsWith("@erpx/") && !spec.startsWith("@/")) continue;
      const resolved = resolveSpecifier(spec, cand);
      if (resolved !== undefined && slice.has(resolved)) hits.add(cand);
    }
  }
  return [...hits].sort();
}

function worktreeHits(needles: string[], exclude?: Set<string>): string[] {
  const raw = gitMaybe(["status", "--porcelain=v1", "-z"]);
  if (!raw) return [];
  const paths: string[] = [];
  const tokens = raw.split("\0");
  for (let index = 0; index < tokens.length; index++) {
    const entry = tokens[index]!;
    if (!entry) continue;
    const path = entry.slice(3);
    if (path) paths.push(path);
    if (entry[0] === "R" || entry[0] === "C" || entry[1] === "R" || entry[1] === "C") {
      const orig = tokens[index + 1];
      if (orig) paths.push(orig);
      index++;
    }
  }
  const hits: string[] = [];
  for (const path of paths) {
    if (exclude?.has(path)) continue;
    if (!/\.d\.(?:c|m)?[tj]sx?$|\.(?:c|m)?[tj]sx?$/.test(path)) continue;
    try {
      const body = readFileSync(join(repositoryRoot, path), "utf8");
      if (needles.some(needle => needle.length > 0 && body.includes(needle))) hits.push(path);
    } catch { continue; }
  }
  return [...new Set(hits)].sort();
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
  const slice = sliceClosure(sourcePath, legacyBody);
  const sliceList = [...slice.files].sort();
  const scanSpecs = new Map(slice.specs);
  for (const file of sliceList) {
    for (const spec of slice.specs.get(file)?.runtime ?? []) {
      const resolved = resolveSpecifier(spec, file);
      if (resolved && !scanSpecs.has(resolved)) scanSpecs.set(resolved, parseSpecs(headContent(resolved) ?? "", resolved));
    }
  }
  const scanList = [...scanSpecs.keys()].sort();
  const nextHits: string[] = [];
  const workplaceHits: string[] = [];
  const unresolved: string[] = [];
  const dynamicHits: string[] = [];
  for (const file of scanList) {
    const parsed = scanSpecs.get(file) ?? parseSpecs("", file);
    for (const spec of parsed.all) {
      if (spec === "next" || spec.startsWith("next/")) nextHits.push(`${file} -> ${spec}`);
      if (spec.startsWith("@erpx/platform-workplace")) workplaceHits.push(`${file} -> ${spec}`);
      if ((spec.startsWith("@erpx/") || spec.startsWith("./") || spec.startsWith("../") || spec.startsWith("@/") || spec.startsWith("#")) && !resolveSpecifier(spec, file)) unresolved.push(`${file} -> ${spec}`);
    }
    for (const lineNo of parsed.dynamicOpen) dynamicHits.push(`${file}:${lineNo}`);
  }
  const manifestHits = [...new Set(sliceList.map(file => owningPkg(file)).filter((pkg): pkg is Pkg => !!pkg && (pkg.deps.includes("next") || pkg.deps.includes("@erpx/platform-workplace"))).map(pkg => `${pkg.dir ? pkg.dir + "/" : ""}package.json`))].sort();
  const seedSpecs = new Set<string>();
  for (const file of sliceList) {
    for (const spec of slice.specs.get(file)?.reexports ?? []) seedSpecs.add(spec);
    const reversed = reverseSpec(file);
    if (reversed) seedSpecs.add(reversed);
  }
  const outside = findConsumers(slice.files, [...seedSpecs]);
  const worktree = worktreeHits([...seedSpecs, ...sliceList.map(file => fragOf(file))], slice.files);
  const workplaceManifests = workplaceManifestList();
  const v1Pass = outside.length === 0 && nextHits.length === 0 && workplaceHits.length === 0 && manifestHits.length === 0 && unresolved.length === 0 && dynamicHits.length === 0 && worktree.length === 0;
  const v1Verdict: ExitNextLeg["verdict"] = v1Pass ? "pass" : (outside.length === 0 && nextHits.length === 0 && workplaceHits.length === 0 && manifestHits.length === 0 && dynamicHits.length === 0 && worktree.length === 0 ? "unknown" : "fail");
  legs.push(leg("V1-consumers", v1Verdict, [
    `slice files at HEAD ${sliceList.length} scan closure ${scanList.length}: ${sliceList.join(", ") || "(none)"}`,
    `importers outside slice ${outside.length}: ${outside.join(", ") || "(none)"}`,
    `next-runtime imports in slice ${nextHits.length}: ${nextHits.join(", ") || "(none)"}`,
    `platform-workplace imports in slice ${workplaceHits.length}: ${workplaceHits.join(", ") || "(none)"}`,
    `slice-owned manifests declaring next or @erpx/platform-workplace ${manifestHits.length}: ${manifestHits.join(", ") || "(none)"}`,
    `uncovered unresolved specifiers in slice ${unresolved.length}: ${unresolved.join(", ") || "(none)"}`,
    `uncovered non-literal dynamic imports in slice ${dynamicHits.length}: ${dynamicHits.join(", ") || "(none)"}`,
    `uncovered worktree-only importers ${worktree.length}: ${worktree.join(", ") || "(none)"}`,
    `manifests depending on @erpx/platform-workplace at HEAD ${workplaceManifests.length} (RUNTIME zero-consumer condition; exact paths follow)`,
    `uncovered global workplace manifests ${workplaceManifests.length}: ${workplaceManifests.join(", ") || "(none)"}`,
    present && isNextEntry(sourcePath) ? `active Next entry at HEAD ${sourcePath}; served by the Next gateway until a replacement serves the canonical path` : "",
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
  const workplaceManifests = workplaceManifestList();
  const handlerSpec = reverseSpec(handler);
  const handlerFrag = fragOf(handler);
  const candSet = new Set<string>(consumers);
  if (handlerSpec) for (const file of grepCode(handlerSpec)) candSet.add(file);
  for (const file of grepCode(handlerFrag)) candSet.add(file);
  for (const file of grepCode(apiPath)) candSet.add(file);
  const handlerBase = handler ? stripExt(handler.split("/").pop() ?? "") : "";
  if (handlerBase) {
    for (const quote of ['"', "'", "`"]) {
      for (const prefix of ["./", "../"]) {
        for (const file of grepCode(`${quote}${prefix}${handlerBase}${quote}`)) candSet.add(file);
      }
    }
  }
  const handlerText = handler ? stripExt(handler) : "";
  const actualImporters: string[] = [];
  for (const cand of candSet) {
    if (!treePaths().has(cand)) continue;
    const body = headContent(cand);
    if (!body) continue;
    const hit = parseSpecs(body, cand).all.some(spec =>
      spec === handlerSpec ||
      (handlerFrag !== "" && (spec === handlerFrag || spec.endsWith(`/${handlerFrag}`))) ||
      (handlerText !== "" && specTarget(spec, cand) === handlerText) ||
      resolveSpecifier(spec, cand) === handler);
    if (hit) actualImporters.push(cand);
  }
  actualImporters.sort();
  const unlisted = actualImporters.filter(file => !consumers.includes(file));
  const handlerBody = present ? headContent(handler) : undefined;
  const handlerNext = handlerBody ? parseSpecs(handlerBody, handler).all.filter(spec => spec === "next" || spec.startsWith("next/")) : [];
  const handlerWorkplace = handlerBody ? parseSpecs(handlerBody, handler).all.filter(spec => spec.startsWith("@erpx/platform-workplace")) : [];
  const handlerPkg = owningPkg(handler);
  const handlerManifest = handlerPkg ? `${handlerPkg.dir ? handlerPkg.dir + "/" : ""}package.json` : "(none)";
  const handlerManifestDeps = handlerPkg ? handlerPkg.deps.filter(dep => dep === "next" || dep === "@erpx/platform-workplace") : [];
  legs.push(leg("V1-consumers", liveConsumers.length === 0 && !present && actualImporters.length === 0 ? "pass" : "fail", [
    `register consumers ${consumers.length} live-at-head ${liveConsumers.length}: ${liveConsumers.join(", ") || "(none)"}`,
    `actual importers of handler at HEAD ${actualImporters.length}: ${actualImporters.join(", ") || "(none)"}`,
    `actual importers absent from register ${unlisted.length}: ${unlisted.join(", ") || "(none)"}`,
    `handler present ${present}`,
    `handler specifier ${handlerSpec ?? "(unresolved)"} fragment ${handlerFrag}`,
    `handler next imports ${handlerNext.length}: ${handlerNext.join(", ") || "(none)"}`,
    `handler platform-workplace imports ${handlerWorkplace.length}: ${handlerWorkplace.join(", ") || "(none)"}`,
    `handler-owned manifest ${handlerManifest} next/workplace deps ${handlerManifestDeps.length}: ${handlerManifestDeps.join(", ") || "(none)"}`,
    `uncovered register-only consumer evidence: register stale=${register.sourceSha !== head} sourceSha ${register.sourceSha ?? ""}; importer matching uses exports specifier, resolved target, fragment and relative-target text equality${present ? "" : "; handler absent so matching is textual-only and dangling specifiers sharing none of that text may be missed"}`,
    `manifests depending on @erpx/platform-workplace at HEAD ${workplaceManifests.length}`,
    `uncovered global workplace manifests ${workplaceManifests.length}: ${workplaceManifests.join(", ") || "(none)"}`,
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
    limitation: "Read-only HEAD-tree verification plus working-tree import scan. V1 lists exact uncovered paths for unresolved, non-literal, worktree-only and global-manifest gaps. Passing legs prove registered, mounted and body-read evidence only; executed behavior at a clean candidate with a different reviewer remains the lead final-gate duty. This tool retires nothing.",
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
