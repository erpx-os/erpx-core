import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, expect, it } from "vitest";
import { edgeSpecifiersOf, formatJsonLine, isTestSource, reachabilityPrefix, scanRepository, specifiersOf } from "../../../scripts/testing/ts-reachability.ts";

const commands = "@erpx/workflow-server/public/commands";
const callSource = `import { executeCommand } from "${commands}";\nexport function run(db: unknown) { return executeCommand(db); }\n`;
const roots: string[] = [];
function fixtureRoot(): string {
  const root = mkdtempSync(join(tmpdir(), "erpx-ts-reachability-")); roots.push(root);
  writeFixture(root, "modules/workflow/server/package.json", JSON.stringify({ name: "@erpx/workflow-server", exports: { "./public/commands": "./src/public/commands.ts" } }));
  writeFixture(root, "modules/workflow/server/src/public/commands.ts", "export function executeCommand(db: unknown) { return db; }\n");
  return root;
}
function writeFixture(root: string, path: string, source: string): void {
  const file = join(root, path); mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, source);
}
function callFor(report: ReturnType<typeof scanRepository>, path: string) {
  const call = report.calls.find(entry => entry.path === path);
  if (!call) throw new Error(`CALL_NOT_REPORTED:${path}`);
  return call;
}
afterEach(() => { for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true }); });

it("resolves relative edges through an app entry and reports call-site reachability", () => {
  const root = fixtureRoot();
  writeFixture(root, "apps/demo/src/app/page.tsx", `import { run } from "../server/action";\nexport default run;\n`);
  writeFixture(root, "apps/demo/src/server/action.ts", `import { run } from "../../../../modules/alpha/server/src/handler";\nexport { run };\n`);
  writeFixture(root, "modules/alpha/server/src/handler.ts", callSource);
  const report = scanRepository(root);
  const call = callFor(report, "modules/alpha/server/src/handler.ts");
  expect(specifiersOf("import { x } from \"./leaf\"; export * from \"../other\";\n")).toEqual(["../other", "./leaf"]);
  expect(call.callSites).toBe(1);
  expect(call.reachable).toBe(true);
  expect(call.valueReachable).toBe(true);
  expect(call.reachableFromSample).toContain("apps/demo/src/app/page.tsx");
  expect(call.valueReachableFromSample).toContain("apps/demo/src/app/page.tsx");
});

it("resolves workspace package specifiers through the owning exports map", () => {
  const root = fixtureRoot();
  writeFixture(root, "modules/example/server/package.json", JSON.stringify({ name: "@erpx/example-server", exports: { "./public/do": "./src/public/do.ts" } }));
  writeFixture(root, "modules/example/server/src/public/do.ts", callSource);
  writeFixture(root, "apps/demo/src/app/api/do/route.ts", `import { run } from "@erpx/example-server/public/do";\nexport const GET = run;\n`);
  const report = scanRepository(root);
  const call = callFor(report, "modules/example/server/src/public/do.ts");
  expect(call.reachable).toBe(true);
  expect(call.valueReachable).toBe(true);
  expect(call.valueReachableFromSample).toContain("apps/demo/src/app/api/do/route.ts");
});

it("excludes test files from production roots", () => {
  const root = fixtureRoot();
  writeFixture(root, "apps/demo/src/server/live.ts", "export const live = 1;\n");
  writeFixture(root, "apps/demo/src/server/skipped.test.ts", "export const test = 1;\n");
  writeFixture(root, "apps/demo/src/server/skipped.spec.ts", "export const spec = 1;\n");
  writeFixture(root, "tests/unit/demo.test.ts", "export const test = 1;\n");
  expect(isTestSource("apps/demo/src/server/skipped.test.ts")).toBe(true);
  expect(isTestSource("apps/demo/src/server/skipped.spec.ts")).toBe(true);
  expect(isTestSource("modules/a/server/src/testing/oracle.ts")).toBe(true);
  expect(isTestSource("apps/demo/src/server/live.ts")).toBe(false);
  const report = scanRepository(root);
  expect(report.roots.count).toBe(1);
  expect(report.roots.samples).toEqual(["apps/demo/src/server/live.ts"]);
});

it("reports a module only reachable from a test as unreachable", () => {
  const root = fixtureRoot();
  writeFixture(root, "modules/alpha/server/src/orphan.ts", callSource);
  writeFixture(root, "tests/unit/orphan.test.ts", `import { run } from "../../modules/alpha/server/src/orphan";\nexport const runTest = run;\n`);
  const report = scanRepository(root);
  const call = callFor(report, "modules/alpha/server/src/orphan.ts");
  expect(call.reachable).toBe(false);
  expect(call.valueReachable).toBe(false);
  expect(call.reachableFromSample).toEqual([]);
  expect(call.valueReachableFromSample).toEqual([]);
  expect(call.importerCount).toBe(1);
});

it("excludes type-only and inline type bindings from value edges but keeps them in module edges", () => {
  const edges = edgeSpecifiersOf([
    `import type { T } from "./a";`,
    `export type * from "./b";`,
    `import { type U } from "./c";`,
    `import { type V, run } from "./d";`,
    `export { type W } from "./e";`,
    `export * from "./f";`,
  ].join("\n"));
  expect(edges.find(edge => edge.specifier === "./a")).toMatchObject({ value: false, typeOnly: true });
  expect(edges.find(edge => edge.specifier === "./b")).toMatchObject({ value: false, typeOnly: true });
  expect(edges.find(edge => edge.specifier === "./c")).toMatchObject({ value: false, typeOnly: true });
  expect(edges.find(edge => edge.specifier === "./d")).toMatchObject({ value: true, typeOnly: false });
  expect(edges.find(edge => edge.specifier === "./e")).toMatchObject({ value: false, typeOnly: true });
  expect(edges.find(edge => edge.specifier === "./f")).toMatchObject({ value: true, typeOnly: false });

  const root = fixtureRoot();
  writeFixture(root, "modules/alpha/server/src/type-only.ts", callSource);
  writeFixture(root, "modules/alpha/server/src/mixed.ts", callSource);
  writeFixture(root, "apps/demo/src/app/type-only/page.tsx", `import type { run } from "../../../../../modules/alpha/server/src/type-only";\nexport default 1;\n`);
  writeFixture(root, "apps/demo/src/app/mixed/page.tsx", `import { type Unused, run } from "../../../../../modules/alpha/server/src/mixed";\nexport default run;\n`);
  const report = scanRepository(root);
  const typeOnly = callFor(report, "modules/alpha/server/src/type-only.ts");
  const mixed = callFor(report, "modules/alpha/server/src/mixed.ts");
  expect(typeOnly.reachable).toBe(true);
  expect(typeOnly.valueReachable).toBe(false);
  expect(report.typeOnlyOnly).toContain("modules/alpha/server/src/type-only.ts");
  expect(report.edges.skippedTypeOnly).toBeGreaterThan(0);
  expect(mixed.reachable).toBe(true);
  expect(mixed.valueReachable).toBe(true);
  expect(report.totals.typeOnlyOnlyCallFiles).toBe(1);
});

it("roots POST route files but excludes GET-only routes from mutation reachability", () => {
  const withPost = fixtureRoot();
  writeFixture(withPost, "modules/alpha/server/src/post-handler.ts", callSource);
  writeFixture(withPost, "apps/demo/src/app/api/route.ts", `import { run } from "../../../../../modules/alpha/server/src/post-handler";\nexport async function POST() { return run(); }\n`);
  const postReport = scanRepository(withPost);
  expect(postReport.mutationRoots.byKind["mutation-route"]).toBe(1);
  expect(callFor(postReport, "modules/alpha/server/src/post-handler.ts").mutationReachable).toBe(true);
  expect(callFor(postReport, "modules/alpha/server/src/post-handler.ts").mutationReachableFromSample).toContain("apps/demo/src/app/api/route.ts");

  const getOnly = fixtureRoot();
  writeFixture(getOnly, "modules/alpha/server/src/get-only.ts", callSource);
  writeFixture(getOnly, "apps/demo/src/app/api/route.ts", `import { run } from "../../../../../modules/alpha/server/src/get-only";\nexport async function GET() { return run(); }\n`);
  const getReport = scanRepository(getOnly);
  const call = callFor(getReport, "modules/alpha/server/src/get-only.ts");
  expect(getReport.mutationRoots.count).toBe(0);
  expect(call.valueReachable).toBe(true);
  expect(call.mutationReachable).toBe(false);
  expect(getReport.notMutationReachable).toContain("modules/alpha/server/src/get-only.ts");
});

it("reports executeCommand calls inside exported functions and whether their names are called outside tests", () => {
  const root = fixtureRoot();
  writeFixture(root, "modules/alpha/server/src/exported.ts", [
    `import { executeCommand } from "${commands}";`,
    `export async function save(db: unknown) { return executeCommand(db); }`,
    `async function internal(db: unknown) { return executeCommand(db); }`,
    `export const run = (db: unknown) => internal(db);`,
  ].join("\n"));
  writeFixture(root, "apps/demo/src/app/api/route.ts", `import { save } from "../../../../../modules/alpha/server/src/exported";\nexport async function POST() { return save({}); }\n`);
  const report = scanRepository(root);
  const call = callFor(report, "modules/alpha/server/src/exported.ts");
  expect(call.callSites).toBe(2);
  expect(call.exportedCallNames).toContain("save");
  expect(call.exportedCallNames).not.toContain("internal");
  expect(call.exportedNamesCalledOutsideTests).toContain("save");
});

it("counts unresolved relative imports instead of dropping them", () => {
  const root = fixtureRoot();
  writeFixture(root, "apps/demo/src/app/missing/page.tsx", `import "./missing";\nexport default 1;\n`);
  const report = scanRepository(root);
  expect(report.unresolved.relative).toBe(1);
  expect(report.unresolved.samples).toEqual(expect.arrayContaining([{ kind: "relative", from: "apps/demo/src/app/missing/page.tsx", specifier: "./missing" }]));
  const line = formatJsonLine(report);
  expect(line.startsWith(reachabilityPrefix)).toBe(true);
  expect(JSON.parse(line.slice(reachabilityPrefix.length))).toEqual(report);
});
