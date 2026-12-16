import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, expect, it } from "vitest";
import { analyzeSource, analyzeSources, formatHuman, formatJsonLine, isTestSource, kpiPrefix, scanRepository } from "../../../scripts/testing/ts-execution-kpi";

const commands = "@erpx/workflow-server/public/commands";
const importOnly = `import { executeCommand } from "${commands}";\nexport const held = executeCommand;\n`;
const aliasCall = `import { executeCommand as nativeExecuteCommand } from "${commands}";\nexport function post(db: unknown) { return nativeExecuteCommand(db); }\n`;
const nativeCall = `import { nativeExecuteCommand } from "${commands}";\nexport function post(db: unknown) { return nativeExecuteCommand(db); }\n`;
const decoys = `// executeCommand(db)\n/* nativeExecuteCommand(db) */\nconst note = "executeCommand(db)";\nimport { executeCommand } from "${commands}";\nexport function run(db: unknown) { return executeCommand(db); }\n`;
const roots: string[] = [];
function fixtureRoot(): string {
  const root = mkdtempSync(join(tmpdir(), "erpx-ts-execution-kpi-")); roots.push(root); return root;
}
function writeFixture(root: string, path: string, source: string): void {
  const file = join(root, path); mkdirSync(dirname(file), { recursive: true }); writeFileSync(file, source);
}
afterEach(() => { for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true }); });

it("counts invocations, not imports, comments or string literals", () => {
  expect(analyzeSource("a.ts", importOnly)).toEqual({ imports: ["executeCommand"], calls: { executeCommand: 0, nativeExecuteCommand: 0 }, callSites: 0 });
  expect(analyzeSource("a.ts", decoys)).toEqual({ imports: ["executeCommand"], calls: { executeCommand: 1, nativeExecuteCommand: 0 }, callSites: 1 });
  expect(analyzeSource("a.ts", aliasCall)).toEqual({ imports: ["executeCommand"], calls: { executeCommand: 1, nativeExecuteCommand: 0 }, callSites: 1 });
  expect(analyzeSource("a.ts", nativeCall)).toEqual({ imports: ["nativeExecuteCommand"], calls: { executeCommand: 0, nativeExecuteCommand: 1 }, callSites: 1 });
});

it("attributes aliased calls to the imported symbol and ignores local lookalikes", () => {
  const local = "function executeCommand(db: unknown) { return db; }\nexport const run = (db: unknown) => executeCommand(db);\n";
  expect(analyzeSource("a.ts", local).callSites).toBe(0);
  const twice = `import { executeCommand as run } from "${commands}";\nrun(db);\nrun(db);\n`;
  expect(analyzeSource("a.ts", twice)).toEqual({ imports: ["executeCommand"], calls: { executeCommand: 2, nativeExecuteCommand: 0 }, callSites: 2 });
});

it("ignores type-only imports and counts namespace calls from a commands module", () => {
  const typeOnly = `import type { executeCommand } from "${commands}";\nconst note = "executeCommand(db)";\n`;
  expect(analyzeSource("a.ts", typeOnly).callSites).toBe(0);
  expect(analyzeSource("a.ts", typeOnly).imports).toEqual([]);
  const namespace = `import * as commands from "${commands}";\nexport const run = (db: unknown) => commands.executeCommand(db);\n`;
  expect(analyzeSource("a.ts", namespace).callSites).toBe(1);
});

it("excludes test paths from every owner count", () => {
  expect(isTestSource("modules/a/server/src/x.test.ts")).toBe(true);
  expect(isTestSource("modules/a/server/src/x.spec.ts")).toBe(true);
  expect(isTestSource("modules/a/server/src/testing/oracle.ts")).toBe(true);
  expect(isTestSource("modules/a/server/src/adapters/x.ts")).toBe(false);
  const kpi = analyzeSources([
    { path: "modules/agent/server/src/adapters/import-only.ts", source: importOnly },
    { path: "modules/agent/server/src/adapters/alias.ts", source: aliasCall },
    { path: "modules/agent/server/src/adapters/native.ts", source: nativeCall },
    { path: "modules/agent/server/src/adapters/skipped.test.ts", source: aliasCall },
    { path: "modules/agent/ui/src/adapters/out-of-scope.ts", source: aliasCall },
    { path: "modules/finance/server/src/adapters/decoys.ts", source: decoys },
  ]);
  expect(kpi.owners.map(owner => owner.owner)).toEqual(["agent", "finance"]);
  expect(kpi.owners[0]).toEqual({ owner: "agent", tsFiles: 3, importFiles: 3, callFiles: 2, callSites: 2, calls: { executeCommand: 1, nativeExecuteCommand: 1 } });
  expect(kpi.owners[1]).toEqual({ owner: "finance", tsFiles: 1, importFiles: 1, callFiles: 1, callSites: 1, calls: { executeCommand: 1, nativeExecuteCommand: 0 } });
  expect(kpi.totals).toEqual({ owners: 2, tsFiles: 4, importFiles: 4, callFiles: 3, callSites: 3, calls: { executeCommand: 2, nativeExecuteCommand: 1 } });
});

it("scans only modules/*/server/src in a fixture repository", () => {
  const root = fixtureRoot();
  writeFixture(root, "modules/alpha/server/src/a.ts", aliasCall);
  writeFixture(root, "modules/alpha/server/src/a.test.ts", aliasCall);
  writeFixture(root, "modules/alpha/server/src/testing/oracle.ts", aliasCall);
  writeFixture(root, "modules/beta/server/src/b.ts", importOnly);
  writeFixture(root, "modules/gamma/ui/src/c.ts", aliasCall);
  const kpi = scanRepository(root);
  expect(kpi.layout).toBe("modules/*/server/src/**/*.ts");
  expect(kpi.owners.map(owner => owner.owner)).toEqual(["alpha", "beta"]);
  expect(kpi.owners[0]).toMatchObject({ tsFiles: 1, importFiles: 1, callFiles: 1, callSites: 1 });
  expect(kpi.owners[1]).toMatchObject({ tsFiles: 1, importFiles: 1, callFiles: 0, callSites: 0 });
  expect(kpi.totals).toEqual({ owners: 2, tsFiles: 2, importFiles: 2, callFiles: 1, callSites: 1, calls: { executeCommand: 1, nativeExecuteCommand: 0 } });
});

it("prints a stable machine-readable JSON line and a human summary", () => {
  const kpi = analyzeSources([{ path: "modules/alpha/server/src/a.ts", source: aliasCall }]);
  const line = formatJsonLine(kpi);
  expect(line.startsWith(kpiPrefix)).toBe(true);
  expect(JSON.parse(line.slice(kpiPrefix.length))).toEqual(kpi);
  expect(formatJsonLine(analyzeSources([{ path: "modules/alpha/server/src/a.ts", source: aliasCall }]))).toBe(line);
  expect(formatHuman(kpi)).toContain("alpha\t1\t1\t1\t1\t1\t0");
  expect(formatHuman(kpi)).toContain("TOTAL\t1\t1\t1\t1\t1\t0");
});
