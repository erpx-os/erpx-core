import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { loadWorkspaceGraph } from "../testing/workspace-graph";
import { evaluateBaseline, inspectArchitecture } from "./boundaries";
import { runtimeOwnerCycles } from "./owner-cycles";
import { runtimeLeafViolations } from "./runtime-leaves";

const root = path.resolve(import.meta.dirname, "../..");
const baselineFile = path.join(root, "scripts/architecture/legacy-edges.json");
const baseline = JSON.parse(fs.readFileSync(baselineFile, "utf8")) as { version: number; edges: string[] };
const rustGuardFile = path.join(root, "scripts/testing/rust_product_boundaries.py");
function rustGuard(inventory: boolean): boolean {
  const run = spawnSync("python3", [rustGuardFile, root, ...(inventory ? ["--inventory"] : [])], { encoding: "utf8" });
  if (run.stderr) process.stderr.write(run.stderr);
  if (run.error) {
    console.error(`Rust product boundaries failed to start: ${run.error.message}`);
    return false;
  }
  if (run.status !== 0) {
    console.error(`Rust product boundaries failed (exit ${run.status}).`);
    return false;
  }
  process.stdout.write(run.stdout);
  return true;
}
if (process.argv.includes("--inventory")) {
  if (!rustGuard(true)) process.exitCode = 1;
} else {
  // Resolves explicit exports and rejects app-to-app / package-to-app imports.
  const workspaceGraph = loadWorkspaceGraph(root);
  const runtimeViolations = runtimeLeafViolations(workspaceGraph);
  const ownerCycles = runtimeOwnerCycles(workspaceGraph);
  for (const cycle of ownerCycles) console.error(`Runtime owner cycle: ${cycle.owners.join(" -> ")}\n${cycle.files.join("\n")}`);
  for (const issue of runtimeViolations) console.error(`${issue.source}: runtime leaf reaches business command composition: ${issue.target}`);
  const result = evaluateBaseline(inspectArchitecture(root), baseline.edges);
  if (process.argv.includes("--prune")) {
    const stale = new Set(result.stale);
    fs.writeFileSync(baselineFile, JSON.stringify({ ...baseline, edges: baseline.edges.filter((id) => !stale.has(id)) }, null, 2) + "\n");
  } else if (result.stale.length) {
    console.error(`${result.stale.length} resolved legacy edges remain. Run architecture:prune to reduce the allowlist.`);
  }
  for (const issue of result.violations) console.error(`${issue.source}:${issue.line} ${issue.rule}: ${issue.target}`);
  const rustOk = rustGuard(false);
  if (ownerCycles.length || runtimeViolations.length || result.violations.length || (!process.argv.includes("--prune") && result.stale.length) || !rustOk) process.exitCode = 1;
  else console.log(`Architecture boundaries passed; ${baseline.edges.length - result.stale.length} exact legacy edges remain.`);
}
