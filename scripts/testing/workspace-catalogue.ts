import { ownerWorkspacePath, workspaceManifests } from "../local/workspace-paths";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { products } from "@erpx/platform-contracts/product-registry";
import { appDefinitions } from "@erpx/platform-contracts/apps";
import { verificationSources, loadCatalogue, repositoryRoot, type Suite } from "./catalogue";
import { dependencyClosure, loadWorkspaceGraph } from "./workspace-graph";

const slots = ["CONTROL_DB", "CONTROL_READ_DB", "H001_DB", "H001_READ_DB", "H002_DB", "H002_READ_DB", "H003_DB", "H003_READ_DB"];
const sharedModules: Record<string, string[]> = {
  account: ["identity_access", "commercial"], apps: ["identity_access", "commercial", "organization"],
  admin: ["identity_access", "commercial", "brand", "organization", "platform_administration", "manage_erpx"],
  booking: ["pms"], portal: ["customer_authority", "customer_360", "support"], "legal-portal": ["legal"], forms: ["marketing"],
};
export function suiteApps(suite: Pick<Suite, "modules">): string[] {
  return appDefinitions.filter(app => {
    if (!existsSync(resolve(repositoryRoot, app.directory))) return false;
    const modules = products.find(product => product.id === app.id)?.modules ?? sharedModules[app.id];
    return modules?.some(module => suite.modules.includes(module));
  }).map(app => app.id);
}
export function inferPostgresProfile(files: string[], texts: string[]) {
  const selected = new Set<string>(), migrated = new Set<string>();
  let declared = false, dynamic = false;
  const slotPattern = slots.join("|");
  const member = `(?:\\.\\s*(${slotPattern})|\\[\\s*["'](${slotPattern})["']\\s*\\])`;
  const envArg = `(?:\\(\\s*(?:env|localEnv)(?:\\s+as\\s+[^)]*)?\\)|(?:env|localEnv))`;
  const bindPattern = new RegExp(`\\b([A-Za-z_$][\\w$]*)\\s*=\\s*(?:env|localEnv)\\s*${member}`, "g");
  const exported = new Map<string, Set<string>>();
  for (const source of texts) for (const match of source.matchAll(bindPattern)) {
    const name = match[1], escaped = name.replace(/\$/g, "\\$");
    if (!new RegExp(`\\bexport\\s+(?:const|let|var)\\s+${escaped}\\b`).test(source) && !new RegExp(`\\bexport\\s*\\{[^}]*\\b${escaped}\\b`).test(source)) continue;
    const bound = exported.get(name) ?? new Set<string>(); bound.add(match[2] ?? match[3]); exported.set(name, bound);
  }
  for (const source of texts) {
    // Full snapshot consumers enumerate env dynamically. Their reviewed source
    // declares its finite slots explicitly instead of relying on member regexes.
    const declarations = [...source.matchAll(/^\s*(?:export\s+)?const\s+postgresFixtureSlots\s*=\s*\[([^\]]*)\]\s+as\s+const/gm)];
    if ([...source.matchAll(/^\s*(?:export\s+)?const\s+postgresFixtureSlots\s*=/gm)].length !== declarations.length)
      throw new Error('INVALID_DECLARED_POSTGRES_FIXTURE_SLOTS');
    for (const declaration of declarations) {
      declared = true;
      const entries = declaration[1].trim().replace(/,\s*$/, '').split(',').map(value => value.trim());
      const names = entries.map(value => /^['"]([A-Z0-9_]+)['"]$/.exec(value)?.[1]);
      if (!names.length || names.some(name => !name || !slots.includes(name)) || new Set(names).size !== names.length)
        throw new Error('INVALID_DECLARED_POSTGRES_FIXTURE_SLOTS');
      for (const name of names) selected.add(name!);
    }
    for (const match of source.matchAll(/\b(?:env|localEnv)\s*(?:\.\s*(CONTROL(?:_READ)?_DB|H00[1-3](?:_READ)?_DB)|\[\s*["'](CONTROL(?:_READ)?_DB|H00[1-3](?:_READ)?_DB)["']\s*\])/g)) selected.add(match[1] ?? match[2]);
    for (const match of source.matchAll(/\{([^}]+)\}\s*=\s*(?:env|localEnv)\b/g)) for (const slot of slots) if (new RegExp(`\\b${slot}\\b`).test(match[1])) selected.add(slot);
    if (/\{\s*\.\.\.\s*(?:env|localEnv)\b|\bObject\s*\.\s*(?:entries|keys|values)\s*\(\s*(?:env|localEnv)\b|(?<![\w$.])(?:env|localEnv)\s*\[\s*(?!["'](?:CONTROL(?:_READ)?_DB|H00[1-3](?:_READ)?_DB)["']\s*\])/.test(source)) dynamic = true;
    const aliases = new Map<string, Set<string>>();
    const bind = (name: string, slot: string) => { const bound = aliases.get(name) ?? new Set<string>(); bound.add(slot); aliases.set(name, bound); };
    for (const match of source.matchAll(bindPattern)) bind(match[1], match[2] ?? match[3]);
    for (const match of source.matchAll(/\{([^}]+)\}\s*=\s*(?:env|localEnv)\b/g)) for (const entry of match[1].split(",")) {
      const destructured = /^\s*([A-Z0-9_]+)\s*(?::\s*([A-Za-z_$][\w$]*))?\s*(?:=.*)?$/.exec(entry);
      if (destructured && slots.includes(destructured[1])) bind(destructured[2] ?? destructured[1], destructured[1]);
    }
    const imports = new Map<string, string>();
    for (const match of source.matchAll(/\{([^}]+)\}\s*from\s*["'][^"']+["']/g)) for (const entry of match[1].split(",")) {
      const parsed = /^\s*(type\s+)?([A-Za-z_$][\w$]*)\s*(?:as\s+([A-Za-z_$][\w$]*))?\s*$/.exec(entry);
      if (parsed && !parsed[1]) imports.set(parsed[3] ?? parsed[2], parsed[2]);
    }
    for (const match of source.matchAll(new RegExp(`\\bapplyMigrations\\s*\\(\\s*(?:${envArg}\\s*${member}|([A-Za-z_$][\\w$]*))\\s*,\\s*(?:\\[\\s*\\.\\.\\.\\s*)?${envArg}\\s*\\.\\s*(STAFF_TEST_MIGRATIONS|CONTROL_TEST_MIGRATIONS)\\b`, "g"))) {
      const local = match[3] ? aliases.get(match[3]) : undefined;
      const bound = match[3] && !local ? exported.get(imports.get(match[3]) ?? "") : undefined;
      const slot = match[1] ?? match[2] ?? (local?.size === 1 ? [...local][0] : bound?.size === 1 ? [...bound][0] : undefined);
      if (slot === undefined) continue;
      if (match[4] === "STAFF_TEST_MIGRATIONS" && /^H00[1-3]_DB$/.test(slot)) migrated.add(slot);
      if (match[4] === "CONTROL_TEST_MIGRATIONS" && slot === "CONTROL_DB") migrated.add(slot);
    }
  }
  if (!selected.size || (dynamic && !declared)) for (const slot of slots) selected.add(slot);
  selected.add("CONTROL_DB");
  for (const holding of ["H001", "H002", "H003"]) if (selected.has(holding + "_DB") || selected.has(holding + "_READ_DB")) { selected.add(holding + "_DB"); selected.add(holding + "_READ_DB"); }
  const raw = files.some(file => /(?:migration|upgrade|recovery|backup|restore)/.test(file)) || texts.some(text => /\bmigrateDatabase\s*\(|["']migrations\/postgres\//.test(text)) || texts.some(text => /\b(?:DROP|CREATE)\s+TABLE\b/i.test(text));
  const migratedSlots = raw ? [] : slots.filter(slot => selected.has(slot) && migrated.has(slot));
  return { mode: raw || !migratedSlots.length ? "raw" as const : "template" as const, slots: slots.filter(slot => selected.has(slot)), migratedSlots };
}
if (import.meta.main) {
  const root = repositoryRoot, graph = loadWorkspaceGraph(root), catalogue = loadCatalogue(root);
  const nameByPath = new Map([...workspaceManifests(root)].map(([name, path]) => [path, name]));
  for (const suite of catalogue.suites) {
    const dependencies = dependencyClosure(graph, verificationSources([suite]));
    suite.apps = suiteApps(suite);
    suite.packages = [...new Set([...dependencies].flatMap(file => {
      const path = ownerWorkspacePath(file);
      const name = path && nameByPath.get(path);
      return name ? [name] : [];
    }))].sort();
    if (suite.lane === "integration" || suite.fixture === "postgres") {
      const ownFiles = new Set(suite.files);
      const fixtureTexts = [...dependencies].filter(file => (ownFiles.has(file) || file.startsWith("tests/support/") || file.startsWith("fixtures/")) &&
        !["tests/support/runtime-env.ts", "tests/support/runtime-setup.ts", "tests/support/postgres-templates.ts", "tests/support/postgres-global-setup.ts", "tests/support/native-account-sso.ts"].includes(file))
        .map(file => graph.files.get(file) ?? "");
      suite.postgres = inferPostgresProfile(suite.files, fixtureTexts);
    }
  }
  const path = resolve(root, "tests/catalogue/suite-manifest.json"), output = JSON.stringify(catalogue, null, 2) + "\n";
  if (process.argv.includes("--check")) { if (readFileSync(path, "utf8") !== output) throw new Error("WORKSPACE_CATALOGUE_STALE"); }
  else writeFileSync(path, output);
  console.log(JSON.stringify({ suites: catalogue.suites.length, postgres: catalogue.suites.filter(suite => suite.postgres).length,
    template: catalogue.suites.filter(suite => suite.postgres?.mode === "template").length,
    slots: catalogue.suites.filter(suite => suite.postgres).reduce((sum, suite) => sum + suite.postgres!.slots.length, 0) }));
}
