import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, posix, relative, resolve, sep } from "node:path";

export const ownerWorkspaceDirectories = ["packages", "modules", "products", "platform"] as const;

const ownerWorkspace = /^(packages\/[^/]+|modules\/[^/]+\/(?:ui|server|iam-ui)|products\/[^/]+\/ui|platform\/(?:(?:shared|runtime)\/(?:ui|server)|(?!(?:shared|runtime|composition)(?:\/|$))[^/]+))(?=\/|$)/;

export function ownerWorkspacePath(file: string): string | undefined {
  return ownerWorkspace.exec(file)?.[1];
}

function expandWorkspace(root: string, pattern: string): string[] {
  let current = [root];
  for (const segment of pattern.split("/")) {
    const next: string[] = [];
    if (segment === "*") {
      for (const dir of current) for (const entry of readdirSync(dir, { withFileTypes: true })) if (entry.isDirectory() && !entry.name.startsWith(".")) next.push(join(dir, entry.name));
    } else {
      for (const dir of current) {
        const candidate = resolve(dir, segment);
        try { if (statSync(candidate).isDirectory()) next.push(candidate); } catch {}
      }
    }
    current = next;
  }
  return current;
}

export function workspaceManifests(root: string) {
  const config = JSON.parse(readFileSync(resolve(root, "package.json"), "utf8")) as { workspaces: string[] };
  const manifests = new Map<string, string>();
  for (const workspace of config.workspaces) {
    for (const dir of expandWorkspace(root, workspace)) {
      const manifest = join(dir, "package.json");
      try { if (!statSync(manifest).isFile()) continue; } catch { continue; }
      const file = relative(root, manifest).split(sep).join("/");
      if (!ownerWorkspacePath(file)) continue;
      const { name } = JSON.parse(readFileSync(manifest, "utf8")) as { name: string };
      if (manifests.has(name)) throw new Error("WORKSPACE_PACKAGE_IDENTITY_DUPLICATE:" + name);
      manifests.set(name, posix.dirname(file));
    }
  }
  return manifests;
}

export function workspaceSpecifierDirectory(name: string): string {
  if (name === "identity-access-iam-ui") return "modules/identity-access/iam-ui";
  const platform = /^platform-(?:(shared|runtime)-(ui|server)|(ui|workplace|front|contracts|native-sdk|catalogue))$/.exec(name);
  if (platform) return platform[1] ? ["platform", platform[1], platform[2]].join("/") : "platform/" + platform[3];
  const product = /^product-(.+)-ui$/.exec(name);
  if (product) return "products/" + product[1] + "/ui";
  const owner = /^(.+)-(ui|server)$/.exec(name);
  if (owner) return ["modules", owner[1], owner[2]].join("/");
  return "packages/" + name;
}
