import { workspaceManifests, workspaceSpecifierDirectory } from "../local/workspace-paths";
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { loadCatalogue, repositoryRoot, validateCatalogue, type Suite } from "./catalogue";
import { appDefinitions } from "@erpx/platform-contracts/apps";
import { loadProviderRehearsals } from "./provider-rehearsals";
import { trackedTemporaryFiles } from "../docs/documentation-integrity";

/** File placement follows the declared lane and owner, including shared owners. */
export function assertTestPlacement(suites: readonly Pick<Suite, "id" | "lane" | "owner" | "files">[]): void {
  for (const suite of suites) {
    if (!/^[a-z][a-z0-9_.-]*$/.test(suite.owner)) throw new Error(`INVALID_TEST_OWNER_PATH:${suite.id}`);
    const prefix = `tests/${suite.lane}/${suite.owner}/`;
    for (const file of suite.files) {
      if (!file.startsWith(prefix) || file.slice(prefix.length).includes("/") || file.split("/").includes(".."))
        throw new Error(`TEST_PLACEMENT_MISMATCH:${suite.id}:${file}:${prefix}`);
    }
  }
}

export function checkRepositoryLayout(root = repositoryRoot): void {
  const temporaryFiles = trackedTemporaryFiles(root);
  if (temporaryFiles.length) throw new Error(`TRACKED_TEMPORARY_FILES:${temporaryFiles.join(",")}`);
  for (const entry of readdirSync(resolve(root, "."), { withFileTypes: true })) {
    if (!entry.isFile() || statSync(resolve(root, entry.name)).size !== 0) continue;
    let tracked = true;
    try { execFileSync("git", ["ls-files", "--error-unmatch", "--", entry.name], { cwd: root, stdio: "ignore" }); }
    catch { tracked = false; }
    if (!tracked) throw new Error(`UNTRACKED_ZERO_BYTE_ROOT_FILE:${entry.name}`);
  }
  const catalogue = loadCatalogue(root);
  validateCatalogue(catalogue, root);
  assertTestPlacement(catalogue.suites);
  for (const rehearsal of loadProviderRehearsals(root, catalogue.modules)) {
    if (!rehearsal.source.startsWith(`tests/provider/${rehearsal.owner}/`))
      throw new Error(`PROVIDER_REHEARSAL_PLACEMENT_MISMATCH:${rehearsal.id}`);
  }
  for (const directory of ["tests", "scripts", "src/lib"]) {
    if (!existsSync(resolve(root, directory))) continue;
    for (const entry of readdirSync(resolve(root, directory), { withFileTypes: true })) {
      if (entry.isFile() && /\.(?:[cm]?[jt]sx?|json)$/.test(entry.name))
        throw new Error(`UNCATEGORIZED_REPOSITORY_FILE:${directory}/${entry.name}`);
    }
  }
  const mixedComponents = resolve(root, "src/components/modules");
  if (existsSync(mixedComponents) && readdirSync(mixedComponents).length)
    throw new Error("MIXED_COMPONENT_OWNER_DIRECTORY");
  function checkServer(directory: string): void {
    for (const entry of readdirSync(resolve(root, directory), { withFileTypes: true })) {
      const file = `${directory}/${entry.name}`;
      if (file === "src/server/modules") continue;
      if (entry.isDirectory()) checkServer(file);
      else if (/\.tsx?$/.test(file))
        throw new Error(`LEGACY_SERVER_LOCATION:${file}`);
    }
  }
  if (existsSync(resolve(root, "src/server"))) checkServer("src/server");
  if (existsSync(resolve(root, "apps"))) {
    const registered = new Map<string, string>(appDefinitions.map(app => [app.directory, app.package] as const));
    for (const entry of readdirSync(resolve(root, "apps"), { withFileTypes: true })) {
      if (entry.name === ".DS_Store" && entry.isFile()) {
        let ignored = false;
        try { execFileSync("git", ["check-ignore", "-q", "--", "apps/.DS_Store"], { cwd: root, stdio: "ignore" }); ignored = true; }
        catch { ignored = false; }
        if (ignored) continue;
      }
      if (!entry.isDirectory()) throw new Error(`UNCATEGORIZED_APP_ROOT:apps/${entry.name}`);
      if (!registered.has(`apps/${entry.name}`)) throw new Error(`UNREGISTERED_APP:apps/${entry.name}`);
    }
    const retired = new Map<string, string>([
      ["apps/sales", "products/sales/ui"],
      ["apps/support", "products/support/ui"],
      ["apps/recruit", "products/recruit/ui-dioxus"],
      ["apps/legal", "products/legal/ui"],
      ["apps/legal-portal", "products/legal-portal/ui-dioxus"],
    ]);
    const pagesRetired = new Map<string, string>([
      ["apps/account", "products/account/ui"],
      ["apps/booking", "products/booking/ui"],
      ["apps/portal", "products/portal/ui-dioxus"],
      ["apps/forms", "products/forms/ui"],
    ]);
    const retiredPackages = new Set(["products/account/ui"]);
    const shell = ["package.json", "next.config.mjs", "tsconfig.json"];
    const pages = ["src/app/layout.tsx", "src/app/page.tsx", "src/proxy.ts"];
    const composition = [...shell, ...pages];
    function checkReplacement(directory: string, replacement: string): void {
      if (!existsSync(resolve(root, replacement, "Cargo.toml")) || !existsSync(resolve(root, replacement, "src/lib.rs")))
        throw new Error(`RETIRED_TS_APP_REPLACEMENT_MISSING:${directory}:${replacement}`);
      const pkg = readFileSync(resolve(root, replacement, "Cargo.toml"), "utf8").match(/^\[package\][\s\S]*?^name = "([^"]+)"/m)?.[1];
      if (pkg !== `erpx-${directory.split("/")[1]}-product-ui`)
        throw new Error(`RETIRED_TS_APP_REPLACEMENT_MISSING:${directory}:${replacement}`);
    }
    for (const [directory, replacement] of retired) {
      if (!registered.has(directory)) throw new Error(`RETIRED_TS_APP_UNREGISTERED:${directory}`);
      for (const file of composition)
        if (existsSync(resolve(root, directory, file))) throw new Error(`RETIRED_TS_APP_RESURRECTED:${directory}:${file}`);
      if (existsSync(resolve(root, directory, "src"))) throw new Error(`RETIRED_TS_APP_RESURRECTED:${directory}:src`);
      checkReplacement(directory, replacement);
    }
    for (const [directory, replacement] of pagesRetired) {
      if (!registered.has(directory)) throw new Error(`RETIRED_TS_APP_UNREGISTERED:${directory}`);
      for (const file of pages)
        if (existsSync(resolve(root, directory, file))) throw new Error(`RETIRED_TS_APP_RESURRECTED:${directory}:${file}`);
      checkReplacement(directory, replacement);
    }
    for (const [directory, name] of registered) {
      if (retired.has(directory)) continue;
      for (const file of pagesRetired.has(directory) ? shell : composition)
        if (!existsSync(resolve(root, directory, file))) throw new Error(`APP_COMPOSITION_FILE_REQUIRED:${directory}:${file}`);
      const manifest = JSON.parse(readFileSync(resolve(root, directory, "package.json"), "utf8"));
      if (manifest.name !== name || manifest.private !== true) throw new Error(`APP_PACKAGE_IDENTITY_CHANGED:${directory}`);
    }
    const manifests = workspaceManifests(root);
    for (const directory of retiredPackages)
      if (![...manifests.values()].includes(directory)) throw new Error(`RETIRED_TS_PACKAGE_UNREGISTERED:${directory}`);
    for (const [name, path] of manifests) {
      const directory = resolve(root, path);
      const manifest = JSON.parse(readFileSync(resolve(directory, "package.json"), "utf8"));
      if (retiredPackages.has(path)) {
        if (workspaceSpecifierDirectory(name.slice("@erpx/".length)) !== path || manifest.private !== true || manifest.exports)
          throw new Error("RETIRED_TS_PACKAGE_RESURRECTED:" + path);
        checkReplacement(path, path);
        continue;
      }
      if (workspaceSpecifierDirectory(name.slice("@erpx/".length)) !== path || manifest.private !== true || !manifest.exports)
        throw new Error("WORKSPACE_PACKAGE_IDENTITY_CHANGED:" + path);
      if (path.endsWith("/server") || path.startsWith("packages/server-")) {
        const lib = resolve(directory, "src/lib.rs");
        const rust = existsSync(resolve(directory, "Cargo.toml")) && existsSync(lib)
          ? new Set([...readFileSync(lib, "utf8").matchAll(/^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([a-z][a-z0-9_]*)\s*;/gm)].map(m => m[1]))
          : new Set<string>();
        for (const folder of readdirSync(resolve(directory, "src"), { withFileTypes: true })) {
          if (!folder.isDirectory() || ["domain", "application", "adapters", "public", "testing"].includes(folder.name)) continue;
          const feature = rust.has(folder.name) && readdirSync(resolve(directory, "src", folder.name)).some(f => f.endsWith(".rs"));
          if (!feature) throw new Error("SERVER_OWNER_PLACEMENT:" + path + "/" + folder.name);
        }
      }
    }
  }
}

if (import.meta.main) {
  checkRepositoryLayout();
  console.log("Repository layout passed: test lanes/owners, providers and support categories.");
}
