import { existsSync, readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { assertExplicitSelectionIncluded, loadCatalogue, listSelection, reachesDatabaseFixture, repositoryRoot as root, selectSuites, validateCatalogue, type Suite } from "./catalogue";
import { parseTestArguments } from "./arguments";
import { exactNativeCasePattern, resolveRegisteredCase, suiteForRegisteredCase } from "./exact-case-selection";
import { impactFromGit } from "./impact";
import { vitestChildEnvironment } from "./runner-environment";
import { attachmentToolEnvironment } from "./runtime-tooling";
import { writeJsonOutput } from "./json-output";
import { assertTestPlacement } from "./layout";
import { runDevelopmentTests } from "./development";
import { assertCargoBatchSuites, cargoBatchCommand, cargoBatchFailedResults, cargoBatchGroups, cargoBatchResults, cargoCaseResults, cargoChildEnvironment, cargoRunnerCommand, cargoTargetInvocations, type CargoBatchEntry } from './cargo';

if (Bun.version !== "1.4.3") throw new Error("Tests require Bun 1.4.3.");
const options = parseTestArguments(process.argv.slice(2));
if (options.caseSelector && ["impact", "dev"].includes(options.command)) throw new Error("EXACT_CASE_SELECTION_NOT_AVAILABLE_FOR_IMPACT");
if (options.command === "dev") process.exit(await runDevelopmentTests(options));
const cargoBatchCount = options.forwarded.filter(arg => arg === "--batch").length;
if (cargoBatchCount > 1) throw new Error("DUPLICATE_CARGO_BATCH");
const cargoBatch = cargoBatchCount === 1;
if (cargoBatch) options.forwarded = options.forwarded.filter(arg => arg !== "--batch");
const catalogue = loadCatalogue();
validateCatalogue(catalogue);
assertTestPlacement(catalogue.suites);
if (options.check) { console.log(`TEST_CATALOGUE_VALID:${catalogue.modules.length} modules, ${catalogue.suites.length} suites`); process.exit(0); }
function requestedBrowserProject(args: readonly string[]): "desktop" | "mobile" | undefined {
  const values: string[] = [];
  for (let index = 0; index < args.length; index++) {
    const arg = args[index];
    if (arg.startsWith("--project=")) values.push(arg.slice("--project=".length));
    else if (arg === "--project") {
      const value = args[++index];
      if (!value || value.startsWith("-")) throw new Error("TEST_OPTION_VALUE_REQUIRED:--project");
      values.push(value);
    }
  }
  if (values.length > 1) throw new Error("DUPLICATE_TEST_PROJECT_SELECTION");
  if (!values.length) return undefined;
  if (values[0] !== "desktop" && values[0] !== "mobile") throw new Error("UNKNOWN_BROWSER_PROJECT");
  return values[0];
}
const requestedProject = options.caseSelector ? requestedBrowserProject(options.forwarded) : undefined;
const registeredCase = options.caseSelector ? resolveRegisteredCase(options.caseSelector, { project: requestedProject }) : undefined;
const caseSuite = registeredCase ? suiteForRegisteredCase(catalogue, registeredCase) : undefined;
if (caseSuite && options.lane && caseSuite.lane !== options.lane) throw new Error(`TEST_CASE_LANE_MISMATCH:${options.caseSelector}:${caseSuite.lane}:${options.lane}`);
if (registeredCase?.runner === "vitest" && requestedProject) throw new Error("BROWSER_PROJECT_ONLY_FOR_PLAYWRIGHT_CASE");
let suites: Suite[];
if (options.command === "impact") {
  const impact = impactFromGit(options.base!, root, options.head);
  if (options.json) writeJsonOutput({ ...impact, execution: impact.mode === "full"
    ? { caseOrders: ["forward", "reverse"], mode: "acceptance", declaredFailureRestart: true, zeroRetries: true }
    : { caseOrder: options.caseOrder ?? "forward", mode: "acceptance" } });
  else console.log(`TEST_IMPACT:${impact.mode}:${impact.reasons.join(",")}`);
  if (options.list) { if (!options.json && impact.suites.length) console.log(listSelection(impact.suites)); process.exit(0); }
  if (impact.mode === "none") process.exit(0);
  if (impact.mode === "full") {
    throw new Error("AUTOMATIC_FULL_ACCEPTANCE_DISABLED:use bun run test:dev or test:ci; production acceptance requires release:acceptance --candidate=<clean-sha>");
  }
  suites = impact.suites;
} else {
  suites = selectSuites(catalogue, registeredCase ? { ...options, files: [...(options.files ?? []), registeredCase.file] } : options);
  if (caseSuite) suites = suites.filter(suite => suite.id === caseSuite.id);
  if (options.command === "tests" && !registeredCase) suites = suites.filter(suite => suite.lane === "unit" || suite.lane === "integration");
  if (!suites.length) throw new Error("EMPTY_TEST_SELECTION");
  assertExplicitSelectionIncluded(options, suites);
}
if (cargoBatch) assertCargoBatchSuites(suites, options.command !== "impact" && !!(options.files?.length || options.suiteIds?.length || options.modules?.length || options.caseSelector));
if (options.list) {
  const browserSelection = suites.some(suite => ["e2e", "journeys", "uat"].includes(suite.lane));
  if (options.json) writeJsonOutput(browserSelection ? { suites, ...(registeredCase ? { selectedCase: registeredCase } : {}), execution: { caseOrder: options.caseOrder ?? "forward", mode: "acceptance" } } : registeredCase ? { suites, selectedCase: registeredCase } : suites);
  else {
    console.log(listSelection(suites));
    if (registeredCase) console.log(`TEST_SELECTED_CASE:${registeredCase.runner}:${registeredCase.file}:${registeredCase.title}${registeredCase.project ? `:${registeredCase.project}` : ""}`);
    if (browserSelection) console.log(`TEST_BROWSER_EXECUTION_ORDER:${options.caseOrder ?? "forward"}`);
  }
  process.exit(0);
}

const candidates = [process.env.ERPX_NODE_BIN, resolve(root, ".runtime/node/node-v26.11.1-darwin-arm64/bin/node"), resolve(root, ".runtime/deployment/runtime/node/bin/node")].filter((path): path is string => !!path && existsSync(path));
const node = candidates[0];
if (suites.some(suite => suite.framework !== 'cargo')) {
  if (!node) throw new Error("Pinned Node is missing. Set ERPX_NODE_BIN to Node 26.11.1.");
  const version = Bun.spawnSync([node, "--version"]);
  if (version.exitCode !== 0 || version.stdout.toString().trim() !== "v26.11.1") throw new Error("Tests require Node 26.11.1.");
}

const attachmentMode = process.env.ERPX_TEST_ATTACHMENTS_V2 ?? "false";
if (!["false", "true"].includes(attachmentMode)) throw new Error("INVALID_TEST_ATTACHMENT_MODE");
const env: Record<string, string | undefined> = { ...process.env, ERPX_NODE_BIN: node, ERPX_BUN_BIN:process.execPath, NODE_ENV: "test", ERPX_ATTACHMENTS_V2: attachmentMode, ERPX_ATTACHMENT_UPLOAD_FREEZE: "false" };
function nativeServiceConfiguration(): void {
  // Lanes inherit only the shell environment, so native owner transports
  // would stay unconfigured even when the developer wired them locally.
  // Backfill missing ERPX_NATIVE_* keys from ignored local env files;
  // explicit shell exports always win and nothing is written back to disk.
  for (const file of [".env.test.local", ".env.test", ".env.local"]) {
    const path = resolve(root, file);
    if (!existsSync(path)) continue;
    const text = readFileSync(path, "utf8");
    const pattern = /^\s*(?:export\s+)?(ERPX_NATIVE_[A-Z0-9_]+)\s*=\s*('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*"|[^\s#]+)\s*$/gm;
    for (let match = pattern.exec(text); match; match = pattern.exec(text)) {
      const [, name, raw] = match;
      if (env[name] !== undefined) continue;
      env[name] = raw.replace(/^(["'])(.*)\1$/, "$2");
    }
  }
}
nativeServiceConfiguration();

// Per-suite native composition for integration lanes (harness step 2).
// Opt-in only via ERPX_TEST_NATIVE_COMPOSITION=1: boots one private-api
// instance on leased DBs through boot-suite-composition.ts --serve, injects
// its printed env matrix so native transports reach the leased databases
// instead of the shared dev DB, and tears everything down afterwards.
// Suites outside COMPOSITION_SUITES fail closed rather than running blind.
const COMPOSITION_SUITES = ["inventory.transit.integration", "commercial.provider-legacy-grants.integration", "shared.work.native-snapshot.integration", "files.rust-attachment-scan-postgres.integration"];
type CompositionHandle = { child: ReturnType<typeof Bun.spawn>; env: Record<string, string> };
async function startSuiteComposition(suite: string): Promise<CompositionHandle> {
  const child = Bun.spawn([process.execPath, resolve(root, "scripts/testing/boot-suite-composition.ts"), `--suite=${suite}`, "--serve"], {
    cwd: root, stdin: "pipe", stdout: "pipe", stderr: "inherit", env,
  });
  const reader = child.stdout.getReader();
  const decoder = new TextDecoder();
  let buffer = "", inMatrix = false;
  const matrix: Record<string, string> = {};
  const deadline = Date.now() + 600_000;
  for (;;) {
    if (Date.now() > deadline) { child.kill("SIGKILL"); throw new Error("SUITE_COMPOSITION_BOOT_TIMEOUT"); }
    const next = await reader.read();
    if (next.done) break;
    buffer += decoder.decode(next.value, { stream: true });
    let end = buffer.indexOf("\n");
    while (end >= 0) {
      const line = buffer.slice(0, end).trim();
      buffer = buffer.slice(end + 1);
      if (line === "BOOT_SUITE_ENV_MATRIX_END") { reader.releaseLock(); return { child, env: matrix }; }
      if (inMatrix) {
        const match = /^export (ERPX_(?:NATIVE|TEST)_[A-Z0-9_]+)='(.*)'$/.exec(line);
        if (!match) { child.kill("SIGKILL"); throw new Error(`SUITE_COMPOSITION_MATRIX_INVALID:${line.slice(0, 80)}`); }
        matrix[match[1]] = match[2];
      } else if (line === "BOOT_SUITE_ENV_MATRIX_BEGIN:test.ts injects these shell exports for the lane") inMatrix = true;
      end = buffer.indexOf("\n");
    }
  }
  child.kill("SIGKILL");
  throw new Error("SUITE_COMPOSITION_MATRIX_MISSING");
}
async function stopSuiteComposition(handle: CompositionHandle): Promise<void> {
  try {
    const stdin = handle.child.stdin;
    if (stdin !== undefined && typeof stdin !== "number") await stdin.end();
  } catch { /* already gone */ }
  const done = handle.child.exited.then(() => true);
  const timeout = new Promise<false>(resolve => setTimeout(() => resolve(false), 120_000));
  if (await Promise.race([done, timeout])) {
    if (handle.child.exitCode !== 0) throw new Error(`SUITE_COMPOSITION_TEARDOWN_FAILED:${handle.child.exitCode}`);
    return;
  }
  handle.child.kill("SIGKILL");
  await handle.child.exited;
  throw new Error("SUITE_COMPOSITION_TEARDOWN_TIMEOUT");
}
function databaseCredentials(): void {
  if (!env.ERPX_TEST_ADMIN_URL) for (const file of [".env.test.local", ".env.test", ".env.local"]) {
    const path = resolve(root, file);
    if (!existsSync(path)) continue;
    const value = readFileSync(path, "utf8").match(/^\s*(?:export\s+)?ERPX_TEST_ADMIN_URL\s*=\s*(.*?)\s*$/m)?.[1];
    if (value) { env.ERPX_TEST_ADMIN_URL = value.replace(/^(["'])(.*)\1$/, "$2"); break; }
  }
  if (!env.ERPX_TEST_ADMIN_URL) throw new Error("Configure ERPX_TEST_ADMIN_URL for the isolated local test administrator.");
}
async function execute(argv: string[], childEnv: Record<string, string | undefined>): Promise<number> {
  const child = Bun.spawn(argv, { cwd: root, env: childEnv, stdin: "inherit", stdout: "inherit", stderr: "inherit" });
  const interrupt = (signal: "SIGINT" | "SIGTERM") => child.kill(signal);
  const onInt = () => interrupt("SIGINT"), onTerm = () => interrupt("SIGTERM");
  process.on("SIGINT", onInt); process.on("SIGTERM", onTerm);
  try { return await child.exited; }
  finally { process.off("SIGINT", onInt); process.off("SIGTERM", onTerm); }
}

for (const kind of ["unit", "integration", "provider"] as const) {
  const selected = suites.filter(suite => suite.lane === kind && suite.framework !== 'cargo');
  if (!selected.length) continue;
  if (!node) throw new Error("Pinned Node is missing. Set ERPX_NODE_BIN to Node 26.11.1.");
  if (kind === "integration") databaseCredentials();
  // Every external lane is a deliberate invocation. Missing dependencies fail before collecting skipped tests.
  if (kind === "provider") {
    for (const suite of selected) Object.assign(env, suite.provider!.environment);
    if (env.ERPX_TEST_STRIPE_SANDBOX === "1") {
      const binding = env.ERPX_TEST_STRIPE_KEY_BINDING ?? "STRIPE_SECRET_KEY";
      if (!["STRIPE_SECRET_KEY", "POS_STRIPE_TEST_SECRET_KEY"].includes(binding) || !env[binding]?.startsWith("sk_test_")) throw new Error("EXISTING_STRIPE_SANDBOX_TEST_KEY_REQUIRED");
      env.STRIPE_SECRET_KEY = env[binding];
    }
    for (const suite of selected) for (const variable of suite.provider!.required) if (!env[variable]) throw new Error(`PROVIDER_PREREQUISITE_REQUIRED:${suite.id}:${variable}`);
  }
  // Provider specs may mix PostgreSQL billing and non-database LDAP/cache checks.
  const parallel = selected.filter(suite => !suite.serial);
  const groups = kind === "provider"
    ? [parallel.filter(suite => !suite.files.some(file => reachesDatabaseFixture(file, root))), parallel.filter(suite => suite.files.some(file => reachesDatabaseFixture(file, root))), ...selected.filter(suite => suite.serial).map(suite => [suite])]
    : [parallel, ...selected.filter(suite => suite.serial).map(suite => [suite])];
  let composition: CompositionHandle | undefined;
  if (kind === "integration" && env.ERPX_TEST_NATIVE_COMPOSITION === "1" && selected.length) {
    for (const suite of selected) if (!COMPOSITION_SUITES.includes(suite.id)) throw new Error(`NATIVE_COMPOSITION_SUITE_UNSUPPORTED:${suite.id}`);
    composition = await startSuiteComposition(selected[0].id);
  }
  let laneExit = 0;
  try {
  for (const group of groups) {
    if (!group.length) continue;
    const postgres = kind === "integration" || group.some(suite => suite.files.some(file => reachesDatabaseFixture(file, root)));
    if (postgres) databaseCredentials();
    const selectedFiles = group.flatMap(suite => suite.files);
    const patternIndex = options.forwarded.findIndex(arg => ["-t", "--testNamePattern"].includes(arg) || arg.startsWith("--testNamePattern="));
    const namePattern = registeredCase?.runner === "vitest" ? exactNativeCasePattern(registeredCase.title) : patternIndex < 0 ? undefined : options.forwarded[patternIndex].split("=").slice(1).join("=") || options.forwarded[patternIndex + 1];
    const defaultReporter = options.forwarded.some(arg => arg === "--reporter" || arg.startsWith("--reporter=")) ? [] : ["--reporter", "default"];
    // The shared native Account/SSO fixture publishes the loopback transports
    // (ERPX_NATIVE_WORKFLOW_WAVE3_CONFIG and the owner-write configs) that any
    // suite depending on a native owner read needs. Customer Authority exercises
    // commerce saveMaster -> workflow replayCommand, so it must join the proxy
    // cohort or it fails closed with NATIVE_WORKFLOW_READ_UNAVAILABLE. The
    // identity throttle exercises the native identity owner-write on CONTROL_DB,
    // so it must join too or its counter lands in the shared dev database while
    // its oracle reads the disposable suite database; its manifest declares the
    // H001 slots the proxy requires.
    const nativeAccountProxy = kind === "integration" && selected.some(suite => suite.id.startsWith("legal.")
      || suite.id === "identity_access.product-sso.integration"
      || suite.id === "identity_access.throttle.integration"
      || suite.id === "customer_authority.customer-access.integration"
      || suite.id === "people_payroll.lifecycle.integration"
      || suite.id === "identity_access.active-work-context.integration"
      || suite.id === "identity_access.account-work-context.integration"
      || suite.id === "shared.workplace-journeys.engineering-workplace-platform-attachments.integration"
      || suite.id === "operations.staff-work.integration"
      || suite.id === "organization.channels.integration"
      || suite.id === "organization.organization.integration"
      || suite.id === "people_payroll.expense.integration"
      || suite.id === "people_payroll.employee-services.integration"
      || suite.id === "shared.business-attachments.engineering-business-attachments.integration"
      || suite.id === "finance.company-money-service.integration"
      || suite.id === "shared.evidence.engineering-recovery.integration"
      || suite.id === "collaboration.social-beta.integration"
      || suite.id === "collaboration.messaging.integration"
      || suite.id === "commercial.usage-projection.integration"
      || suite.id === "finance.assets.integration"
      || suite.id === "identity_access.account-invitation-delivery.integration"
      || suite.id === "identity_access.holding-addresses.integration"
      || suite.id === "identity_access.iam.integration"
      || suite.id === "identity_access.product-workspace.integration"
      || suite.id === "identity_access.workspace-context-resolution.integration"
      || suite.id === "learning.learning.integration"
      || suite.id === "manufacturing.production.integration"
      || suite.id === "projects.project-structure.integration"
      || suite.id === "sales.commerce-foreign-goods.integration"
      || suite.id === "shared.evidence.engineering-migration-upgrade.integration"
      || suite.id === "shared.evidence.engineering-platform-access.integration"
      || suite.id === "support.evidence.integration"
      || suite.id === "operations.work-projections.integration"
      || suite.id === "people_payroll.self-service-journeys.integration"
      || suite.id === "people_payroll.core.integration"
      || suite.id === "maintenance.maintenance-preventive.integration"
      || suite.id === "crm.crm.integration"
      || suite.id === "crm.marketing-analytics.integration"
      || suite.id === "shared.executive.executive-canvas.integration"
      || suite.id === "marketing.marketing.integration"
      || suite.id === "finance.generic-payments.integration"
      || suite.id === "talent.talent.integration"
      || suite.id === "procurement.procurement-rfqs.integration"
      || suite.id === "pms.pms.integration"
      || suite.id === "shared.ui.workspace-preferences.integration"
      || suite.id === "shared.attachments.file-orphan-preservation.integration"
      || suite.id === "shared.attachments.attachments-v2.integration"
      || suite.id === "shared.attachments.crm-atomic-guard.integration");
    const integrationBase = { ...env };
    for (const name of ["ERPX_CLAMAV_PROVIDER", "ERPX_CLAMSCAN_BIN", "ERPX_CLAMD_SOCKET", "ERPX_CLAMAV_DATABASE_DIR", "ERPX_CLAMAV_VERSION"]) delete integrationBase[name];
    const integrationEnvironment = kind === "integration" ? { ...integrationBase, ...attachmentToolEnvironment(root), ...(nativeAccountProxy ? { ERPX_NATIVE_ACCOUNT_TEST_PROXY: "1" } : {}), ...(composition ? composition.env : {}) } : env;
    const childEnv = vitestChildEnvironment({ ...integrationEnvironment, ERPX_SELECTED_TEST_FILES: JSON.stringify(selectedFiles), ERPX_SELECTED_PROVIDER: kind === "provider" ? "1" : "0", ERPX_TEST_NAME_PATTERN: namePattern }, postgres);
    const exactPatternArgs = registeredCase?.runner === "vitest" ? ["--testNamePattern", exactNativeCasePattern(registeredCase.title)] : [];
    const exit = await execute([node, resolve(root, "node_modules/vitest/vitest.mjs"), "run", "--config", postgres ? "tests/config/vitest.integration.config.mts" : "tests/config/vitest.unit.config.mts", ...options.forwarded, ...exactPatternArgs, ...defaultReporter, "--reporter", resolve(root, "scripts/testing/required-cases-reporter.ts")], childEnv);
    if (exit !== 0) { laneExit = exit; break; }
  }
  } finally {
    if (composition) await stopSuiteComposition(composition);
  }
  if (laneExit !== 0) process.exit(laneExit);
}
const cargoCompositions = new Map<string, CompositionHandle>();
let cargoExit: number | undefined, cargoError: unknown, teardownError: unknown, hasCargoError = false, hasTeardownError = false;
try {
if (cargoBatch) {
  const entries: CargoBatchEntry[] = [];
  for (const suite of suites.filter(suite => suite.framework === 'cargo')) {
    if (suite.lane === 'integration') databaseCredentials();
    let composition = cargoCompositions.get(suite.id);
    if (!composition && env.ERPX_TEST_NATIVE_COMPOSITION === "1" && suite.lane === "integration" && COMPOSITION_SUITES.includes(suite.id)) {
      composition = await startSuiteComposition(suite.id);
      cargoCompositions.set(suite.id, composition);
    }
    const cargoEnvironment = cargoChildEnvironment(suite, { ...env, ...(composition?.env ?? {}) });
    for (const invocation of cargoTargetInvocations(suite, root, options.forwarded)) entries.push({ suite: suite.id, package: suite.cargo!.package, target: invocation.target, file: invocation.file, arguments: invocation.arguments, environment: cargoEnvironment });
  }
  groupLoop: for (const group of cargoBatchGroups(entries)) {
    const child = Bun.spawn(cargoBatchCommand(root, group), { cwd: root, env: group.environment, stdin: 'inherit', stdout: 'pipe', stderr: 'inherit' });
    const onInt = () => child.kill('SIGINT'), onTerm = () => child.kill('SIGTERM');
    process.on('SIGINT', onInt); process.on('SIGTERM', onTerm);
    let output = '', exit: number;
    try {
      const reader = child.stdout.getReader(), decoder = new TextDecoder();
      while (true) {
        const { value, done } = await reader.read(); if (done) break;
        process.stdout.write(value); output += decoder.decode(value, { stream: true });
        if (output.length > 16 * 1024 * 1024) { child.kill('SIGTERM'); throw new Error('CARGO_TEST_OUTPUT_LIMIT'); }
      }
      output += decoder.decode(); exit = await child.exited;
    } finally { process.off('SIGINT', onInt); process.off('SIGTERM', onTerm); }
    let allResults: ReturnType<typeof cargoBatchResults>, batchError: unknown, hasBatchError = false;
    try { allResults = cargoBatchResults(output, group); } catch (error) { batchError = error; hasBatchError = true; allResults = cargoBatchFailedResults(group); }
    let failed: CargoBatchEntry | undefined;
    for (const [index, entry] of group.entries.entries()) {
      const results = allResults[index];
      const receipt = { ...results, passed: exit === 0 && results.passed, suite: entry.suite, package: entry.package, target: entry.target, exitCode: exit };
      const directory = resolve(root, '.scratch/dev/test-suites/cargo', new Date().toISOString().replace(/[:.]/g, '-'));
      mkdirSync(directory, { recursive: true, mode: 0o700 });
      writeFileSync(resolve(directory, `${entry.suite}-${entry.target}.json`), JSON.stringify(receipt, null, 2) + '\n', { mode: 0o600 });
      if (!receipt.passed && !failed) failed = entry;
    }
    if (hasBatchError) throw batchError;
    if (exit !== 0) { cargoExit = exit; break groupLoop; }
    if (failed) throw new Error(`CARGO_REQUIRED_CASES_NOT_EXECUTED:${failed.suite}:${failed.target}`);
  }
} else suiteLoop: for (const suite of suites.filter(suite => suite.framework === 'cargo')) {
  if (suite.lane === 'integration') databaseCredentials();
  let composition = cargoCompositions.get(suite.id);
  if (!composition && env.ERPX_TEST_NATIVE_COMPOSITION === "1" && suite.lane === "integration" && COMPOSITION_SUITES.includes(suite.id)) {
    composition = await startSuiteComposition(suite.id);
    cargoCompositions.set(suite.id, composition);
  }
  const cargoEnvironment=cargoChildEnvironment(suite,{...env,...(composition?.env ?? {})});
  for (const invocation of cargoTargetInvocations(suite, root, options.forwarded)) {
    const child = Bun.spawn(cargoRunnerCommand(root, invocation.arguments), { cwd: root, env: cargoEnvironment, stdin: 'inherit', stdout: 'pipe', stderr: 'inherit' });
    const onInt = () => child.kill('SIGINT'), onTerm = () => child.kill('SIGTERM');
    process.on('SIGINT', onInt); process.on('SIGTERM', onTerm);
    let output = '', exit: number;
    try {
      const reader = child.stdout.getReader(), decoder = new TextDecoder();
      while (true) {
        const { value, done } = await reader.read(); if (done) break;
        process.stdout.write(value); output += decoder.decode(value, { stream: true });
        if (output.length > 16 * 1024 * 1024) { child.kill('SIGTERM'); throw new Error('CARGO_TEST_OUTPUT_LIMIT'); }
      }
      output += decoder.decode(); exit = await child.exited;
    } finally { process.off('SIGINT', onInt); process.off('SIGTERM', onTerm); }
    const results = cargoCaseResults(output, invocation.file);
    const receipt = { ...results, passed: exit === 0 && results.passed, suite: suite.id, package: suite.cargo!.package, target: invocation.target, exitCode: exit };
    const directory = resolve(root, '.scratch/dev/test-suites/cargo', new Date().toISOString().replace(/[:.]/g, '-'));
    mkdirSync(directory, { recursive: true, mode: 0o700 });
    writeFileSync(resolve(directory, `${suite.id}-${invocation.target}.json`), JSON.stringify(receipt, null, 2) + '\n', { mode: 0o600 });
    if (exit !== 0) { cargoExit = exit; break suiteLoop; }
    if (!receipt.passed) throw new Error(`CARGO_REQUIRED_CASES_NOT_EXECUTED:${suite.id}:${invocation.target}`);
  }
}
} catch (error) {
  cargoError = error; hasCargoError = true;
}
for (const handle of [...cargoCompositions.values()].reverse()) {
  try { await stopSuiteComposition(handle); } catch (error) { if (!hasTeardownError) { teardownError = error; hasTeardownError = true; } }
}
if (hasCargoError) throw cargoError;
if (hasTeardownError) throw teardownError;
if (cargoExit !== undefined) process.exit(cargoExit);
const browser = suites.filter(suite => ["e2e", "journeys", "uat"].includes(suite.lane));
if (browser.length) {
  const exit = await execute([process.execPath, resolve(root, "scripts/testing/browser-runner.ts"), ...browser.flatMap(suite => ["--suite", suite.id]), ...options.forwarded, ...(options.caseSelector ? ["--case", options.caseSelector] : []), ...(options.caseOrder ? ["--case-order", options.caseOrder] : [])], env);
  if (exit !== 0) process.exit(exit);
}
