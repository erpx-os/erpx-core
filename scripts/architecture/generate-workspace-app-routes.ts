import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { appDefinitions } from "@erpx/platform-contracts/apps";

const root = resolve(import.meta.dirname, "../..");
const file = resolve(root, "scripts/architecture/workspace-app-routes.json");
const catalogue = JSON.parse(readFileSync(file, "utf8")) as { version: number; apps: { id: string }[] };

function live(directory: string): boolean {
  const base = resolve(root, directory, "src/app");
  if (!existsSync(base)) return false;
  const walk = (dir: string): boolean =>
    readdirSync(dir, { withFileTypes: true }).some(entry =>
      entry.name.startsWith("_") ? false
        : entry.isDirectory() ? walk(resolve(dir, entry.name))
        : /^(?:page|route)\.[cm]?[jt]sx?$/.test(entry.name));
  return walk(base);
}

const ids = new Set<string>(appDefinitions.filter(app => live(app.directory)).map(app => app.id));
for (const id of ids) if (!catalogue.apps.some(app => app.id === id)) throw new Error(`WORKSPACE_APP_ROUTES_MISSING_CATALOGUE_ENTRY:${id}`);
const apps = catalogue.apps.filter(app => ids.has(app.id));
const removed = catalogue.apps.filter(app => !ids.has(app.id)).map(app => app.id);
writeFileSync(file, JSON.stringify({ version: catalogue.version, apps }, null, 2) + "\n");
console.log(JSON.stringify({ kept: apps.map(app => app.id), removed }));
