import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
export const reachabilityPrefix = "TS_REACHABILITY_JSON:";

const skippedDirectories = new Set([
  "node_modules", ".next", ".scratch", ".git", ".cache", ".turbo", ".runtime",
  "backups", "backup", "target", "vendor", "out", "dist", "coverage",
  "__generated__", "generated", "generated-types",
]);
const sourceExtension = /\.[cm]?tsx?$/;
const ownerDirectory = /^modules\/([^/]+)\/server\/src\//;
const commandModule = /(?:^|\/)(?:commands|[^/]*-commands)$/;
const targets = ["executeCommand", "nativeExecuteCommand"] as const;
type Target = (typeof targets)[number];

export type ReachabilityCall = {
  path: string;
  callSites: number;
  calls: Record<Target, number>;
  reachable: boolean;
  reachableFromSample: string[];
  valueReachable: boolean;
  valueReachableFromSample: string[];
  mutationReachable: boolean;
  mutationReachableFromSample: string[];
  exportedCallNames: string[];
  exportedNamesCalledOutsideTests: string[];
  importerCount: number;
};
export type ReachabilityReport = {
  schema: 1;
  layout: string;
  scanned: { files: number; ts: number; tsx: number; testFiles: number; packageManifests: number };
  roots: { count: number; byKind: Record<string, number>; samples: string[] };
  mutationRoots: { count: number; byKind: Record<string, number>; samples: string[]; topFanOut: { path: string; edges: number }[] };
  edges: { count: number; filesWithEdges: number; valueCount: number; skippedTypeOnly: number; skippedTypesOnlyTarget: number };
  unresolved: {
    relative: number;
    workspace: number;
    alias: number;
    skippedExternal: number;
    skippedAsset: number;
    samples: { kind: string; from: string; specifier: string }[];
  };
  calls: ReachabilityCall[];
  totals: {
    callFiles: number;
    callSites: number;
    reachableCallFiles: number;
    reachableCallSites: number;
    unreachableCallFiles: number;
    unreachableCallSites: number;
    valueReachableCallFiles: number;
    valueReachableCallSites: number;
    valueUnreachableCallFiles: number;
    valueUnreachableCallSites: number;
    typeOnlyOnlyCallFiles: number;
    typeOnlyOnlyCallSites: number;
    mutationReachableCallFiles: number;
    mutationReachableCallSites: number;
    notMutationReachableCallFiles: number;
    notMutationReachableCallSites: number;
  };
  topUnreachable: { path: string; callSites: number }[];
  topValueUnreachable: { path: string; callSites: number }[];
  topMutationReachable: { path: string; callSites: number }[];
  reachableSources: string[];
  mutationReachableSources: string[];
  typeOnlyOnly: string[];
  notMutationReachable: string[];
  limitation: string;
};

type Source = {
  path: string;
  test: boolean;
  edges: EdgeSpecifier[];
  calls: Record<Target, number>;
  callSites: number;
  useServer: boolean;
  valueExports: boolean;
  mutationExports: string[];
  exportedCallers: string[];
  masked: string;
};
type Package = { dir: string; exports: Record<string, string> };

function normalize(path: string): string {
  return path.replaceAll("\\", "/");
}

function comparePaths(left: string, right: string): number {
  return left < right ? -1 : left > right ? 1 : 0;
}

/** Test sources and test-support trees are scanned but are never production roots. */
export function isTestSource(path: string): boolean {
  const normalized = normalize(path);
  return normalized.startsWith("tests/") || /\.(?:test|spec)\.[cm]?tsx?$/.test(normalized) || /(?:^|\/)(?:testing|__tests__)\//.test(normalized);
}

/** Blank comments while preserving string literals (needed to read import specifiers). */
function stripComments(source: string): string {
  let out = "";
  let state: "code" | "single" | "double" | "template" | "line" | "block" = "code";
  for (let index = 0; index < source.length; index++) {
    const character = source[index]!;
    const next = source[index + 1];
    if (state === "code") {
      if (character === "/" && next === "/") { state = "line"; out += "  "; index++; continue; }
      if (character === "/" && next === "*") { state = "block"; out += "  "; index++; continue; }
      if (character === "'") state = "single";
      else if (character === '"') state = "double";
      else if (character === "`") state = "template";
      out += character;
      continue;
    }
    if (state === "line") {
      if (character === "\n") { state = "code"; out += "\n"; } else out += " ";
      continue;
    }
    if (state === "block") {
      if (character === "*" && next === "/") { state = "code"; out += "  "; index++; continue; }
      out += character === "\n" ? "\n" : " ";
      continue;
    }
    out += character;
    if (character === "\\") { const escaped = source[++index]; if (escaped !== undefined) out += escaped; continue; }
    if ((state === "single" && character === "'") || (state === "double" && character === '"') || (state === "template" && character === "`")) state = "code";
  }
  return out;
}

/** Blank comments and string contents so call-like text in literals cannot be counted. */
function stripStrings(source: string): string {
  let out = "";
  let state: "code" | "single" | "double" | "template" = "code";
  for (let index = 0; index < source.length; index++) {
    const character = source[index]!;
    if (state === "code") {
      if (character === "'") state = "single";
      else if (character === '"') state = "double";
      else if (character === "`") state = "template";
      out += character;
      continue;
    }
    if (character === "\\") { const escaped = source[++index]; out += escaped === "\n" ? "\n" : " "; continue; }
    if ((state === "single" && character === "'") || (state === "double" && character === '"') || (state === "template" && character === "`")) {
      state = "code"; out += " "; continue;
    }
    out += character === "\n" ? "\n" : " ";
  }
  return out;
}

export type EdgeSpecifier = { specifier: string; value: boolean; typeOnly: boolean; namespaceOrStar: boolean };

const fromImport = /(?:^|[;\n])\s*import\s+(type\s+)?([^'";]{0,2000}?)\s*from\s*["']([^"']+)["']/g;
const fromExport = /(?:^|[;\n])\s*export\s+(type\s+)?([^'";]{0,2000}?)\s*from\s*["']([^"']+)["']/g;
const sideEffectImport = /(?:^|[;\n])\s*import\s*["']([^"']+)["']/g;
const dynamicImport = /\bimport\s*\(\s*["']([^"']+)["']\s*\)/g;
const requireCall = /\brequire\s*\(\s*["']([^"']+)["']\s*\)/g;

function clauseBindings(clause: string): { value: boolean; typeOnly: boolean; namespaceOrStar: boolean } {
  const trimmed = clause.trim();
  let value = false;
  const defaultBinding = /^([A-Za-z_$][\w$]*)\s*(?:,|$)/.exec(trimmed);
  if (defaultBinding) value = true;
  const named = /\{([^}]*)\}/.exec(trimmed);
  if (named) for (const element of named[1]!.split(",")) {
    const part = element.trim();
    if (part && !part.startsWith("type ")) value = true;
  }
  if (/^\*\s+as\s+[A-Za-z_$][\w$]*$/.test(trimmed) || /^\*$/.test(trimmed)) return { value: true, typeOnly: false, namespaceOrStar: true };
  return { value, typeOnly: !value, namespaceOrStar: false };
}

/** Imports, re-exports, literal import() and require() are module edges; value edges exclude type-only bindings. */
export function edgeSpecifiersOf(source: string): EdgeSpecifier[] {
  const code = stripComments(source);
  const found = new Map<string, EdgeSpecifier>();
  const add = (specifier: string, details: { value: boolean; typeOnly: boolean; namespaceOrStar: boolean }) => {
    const prior = found.get(specifier);
    if (!prior || (!prior.value && details.value)) found.set(specifier, { specifier, ...details });
  };
  const scan = (pattern: RegExp) => {
    pattern.lastIndex = 0;
    for (let match = pattern.exec(code); match; match = pattern.exec(code)) {
      const clause = match[2]!.trim();
      if (match[1] === "type " || /^type\s*[{*]/.test(clause)) add(match[3]!, { value: false, typeOnly: true, namespaceOrStar: false });
      else add(match[3]!, clauseBindings(clause));
    }
  };
  scan(fromImport);
  scan(fromExport);
  for (const pattern of [sideEffectImport, dynamicImport, requireCall]) {
    pattern.lastIndex = 0;
    for (let match = pattern.exec(code); match; match = pattern.exec(code)) add(match[1]!, { value: true, typeOnly: false, namespaceOrStar: false });
  }
  return [...found.values()].sort((left, right) => comparePaths(left.specifier, right.specifier));
}

/** All module specifiers, including type-only ones, for the comparison graph. */
export function specifiersOf(source: string): string[] {
  return edgeSpecifiersOf(source).map(edge => edge.specifier);
}

/** A namespace/default/star edge carries no runtime value when its target only exports types. */
export function hasValueExport(source: string): boolean {
  const code = stripComments(source);
  if (/\bexport\s+(?:default\b|const\b|let\b|var\b|function\b|async\s+function\b|class\b|abstract\s+class\b|enum\b|namespace\b|=)/.test(code)) return true;
  if (/(?:^|[;\n])\s*export\s*\*\s*from\s*["']/.test(code)) return true;
  for (const match of code.matchAll(/(?:^|[;\n])\s*export\s*\{([^}]*)\}/g)) {
    for (const element of match[1]!.split(",")) {
      const part = element.trim();
      if (part && !part.startsWith("type ")) return true;
    }
  }
  return false;
}

function countCalls(code: string, executable: string): Record<Target, number> {
  const locals = new Map<string, Target>();
  const namespaces = new Set<string>();
  const pattern = /(?:^|[;\n])\s*import\s+(type\s+)?([^'";]{0,2000}?)\s*from\s*["']([^"']+)["']/g;
  for (let match = pattern.exec(code); match; match = pattern.exec(code)) {
    const clause = match[2]!.trim();
    if (match[1] === "type " || /^type\s*[{*]/.test(clause)) continue;
    const viaCommands = commandModule.test(match[3]!);
    const named = /\{([^}]*)\}/.exec(clause);
    if (named) for (const element of named[1]!.split(",")) {
      const part = element.trim();
      if (!part || part.startsWith("type ")) continue;
      const [imported, local] = part.split(/\s+as\s+/).map(value => value!.trim());
      const target = targets.find(candidate => candidate === imported);
      if (target) locals.set(local ?? imported!, target);
    }
    const namespace = /\*\s+as\s+([A-Za-z_$][\w$]*)/.exec(clause);
    if (namespace && viaCommands) namespaces.add(namespace[1]!);
    if (!named && !namespace) {
      const defaultBinding = /^([A-Za-z_$][\w$]*)/.exec(clause);
      if (defaultBinding && viaCommands) namespaces.add(defaultBinding[1]!);
    }
  }
  const calls: Record<Target, number> = { executeCommand: 0, nativeExecuteCommand: 0 };
  for (const match of executable.matchAll(/\b([A-Za-z_$][\w$]*)\s*\(/g)) {
    const target = locals.get(match[1]!);
    if (target) calls[target]++;
  }
  for (const match of executable.matchAll(/\b([A-Za-z_$][\w$]*)\s*\.\s*(executeCommand|nativeExecuteCommand)\s*\(/g)) {
    if (namespaces.has(match[1]!)) calls[match[2] as Target]++;
  }
  return calls;
}

/** Lightweight lexical call count; comments, strings and type-only imports never count. */
export function analyzeSource(source: string): { calls: Record<Target, number>; callSites: number } {
  const code = stripComments(source);
  const calls = countCalls(code, stripStrings(code));
  return { calls, callSites: calls.executeCommand + calls.nativeExecuteCommand };
}

const mutationMethods = ["POST", "PUT", "PATCH", "DELETE"] as const;
const mutationRouteFile = /^(?:apps\/[^/]+\/src\/app\/.*|platform\/workplace\/src\/routes\/api\/.+|products\/[^/]+\/ui\/src\/routes\/api\/.+)\/route\.[cm]?tsx?$/;
const productApiFile = /^(?:platform\/workplace\/src\/routes\/api|products\/[^/]+\/ui\/src\/routes\/api)\/.+\.[cm]?tsx?$/;

/** Explicit exports of POST/PUT/PATCH/DELETE in a route file, including re-export shells. */
export function mutationExportsOf(source: string): string[] {
  const code = stripComments(source);
  const found = new Set<string>();
  for (const match of code.matchAll(/\bexport\s+(?:default\s+)?(?:async\s+)?function\s+(POST|PUT|PATCH|DELETE)\b/g)) found.add(match[1]!);
  for (const match of code.matchAll(/\bexport\s+(?:const|let|var)\s+(POST|PUT|PATCH|DELETE)\b/g)) found.add(match[1]!);
  for (const match of code.matchAll(/\bexport\s*\{([^}]*)\}/g)) for (const method of mutationMethods) if (new RegExp(`\\b${method}\\b`).test(match[1]!)) found.add(method);
  return [...found].sort(comparePaths);
}

/** Named value exports that could wrap an executeCommand invocation. */
export function exportedFunctionNamesOf(source: string): string[] {
  const code = stripComments(source);
  const names = new Set<string>();
  for (const match of code.matchAll(/\bexport\s+(?:default\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)/g)) names.add(match[1]!);
  for (const match of code.matchAll(/\bexport\s+(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=/g)) names.add(match[1]!);
  for (const match of code.matchAll(/\bexport\s*\{([^}]*)\}/g)) for (const element of match[1]!.split(",")) {
    const parts = element.trim().split(/\s+as\s+/);
    const name = (parts.at(-1) ?? "").replace(/^type\s+/, "").trim();
    if (/^[A-Za-z_$][\w$]*$/.test(name)) names.add(name);
  }
  return [...names].sort(comparePaths);
}

/** Blank string contents without changing source length so call offsets stay valid. */
function maskedSource(source: string): string {
  const code = stripComments(source);
  let out = "";
  let state: "code" | "single" | "double" | "template" = "code";
  for (const character of code) {
    if (state === "code") {
      if (character === "'") state = "single";
      else if (character === '"') state = "double";
      else if (character === "`") state = "template";
      out += character;
      continue;
    }
    if ((state === "single" && character === "'") || (state === "double" && character === '"') || (state === "template" && character === "`")) state = "code";
    out += character === "\n" ? "\n" : " ";
  }
  return out;
}

/** Exported names whose function body contains a literal executeCommand call. */
export function exportedCallersOf(source: string): string[] {
  const masked = maskedSource(source);
  const exported = new Set(exportedFunctionNamesOf(source));
  const callers = new Set<string>();
  const pattern = /\b(?:executeCommand|nativeExecuteCommand)\s*\(|\.\s*(?:executeCommand|nativeExecuteCommand)\s*\(/g;
  for (const call of masked.matchAll(pattern)) {
    const position = call.index ?? 0;
    const blocks: number[] = [];
    for (let index = 0; index < position; index++) {
      if (masked[index] === "{") blocks.push(index);
      else if (masked[index] === "}" && blocks.length) blocks.pop();
    }
    for (const block of blocks.reverse()) {
      const prefix = masked.slice(Math.max(0, block - 200), block);
      const declarations = [...prefix.matchAll(/\b(?:async\s+)?function\s+([A-Za-z_$][\w$]*)|\b([A-Za-z_$][\w$]*)\s*=\s*(?:async\s*)?[^={;]*=>/g)];
      const declaration = declarations.at(-1);
      const name = declaration?.[1] ?? declaration?.[2];
      if (name && exported.has(name)) { callers.add(name); break; }
    }
  }
  return [...callers].sort(comparePaths);
}

/** Cheap identifier scan: direct calls only; renamed imports, method calls and dynamic dispatch are not followed. */
export function calledIdentifiersOf(sources: ReadonlyMap<string, { test: boolean; masked: string }>): Set<string> {
  const called = new Set<string>();
  for (const source of sources.values()) {
    if (source.test) continue;
    const masked = source.masked;
    for (const match of masked.matchAll(/\b([A-Za-z_$][\w$]*)\s*\(/g)) {
      const name = match[1]!;
      const before = masked.slice(Math.max(0, (match.index ?? 0) - 24), match.index ?? 0);
      if (/\b(?:function|const|let|var|class)\s+$/.test(before)) continue;
      called.add(name);
    }
  }
  return called;
}

function readSources(root: string): { sources: Map<string, Source>; packages: Map<string, Package> } {
  const sources = new Map<string, Source>();
  const packages = new Map<string, Package>();
  const visit = (directory: string): void => {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      if (skippedDirectories.has(entry.name)) continue;
      const full = join(directory, entry.name);
      const path = normalize(relative(root, full));
      if (entry.isDirectory()) { visit(full); continue; }
      if (!entry.isFile()) continue;
      if (entry.name === "package.json") {
        try {
          const manifest = JSON.parse(readFileSync(full, "utf8")) as { name?: unknown; exports?: unknown };
          if (typeof manifest.name === "string" && manifest.exports && typeof manifest.exports === "object" && !Array.isArray(manifest.exports)) {
            const exported: Record<string, string> = {};
            for (const [key, value] of Object.entries(manifest.exports)) if (typeof value === "string") exported[key] = value;
            packages.set(manifest.name, { dir: normalize(dirname(path)), exports: exported });
          }
        } catch { /* malformed manifests cannot provide edges */ }
        continue;
      }
      if (!sourceExtension.test(entry.name) || entry.name.endsWith(".d.ts")) continue;
      const source = readFileSync(full, "utf8");
      const code = stripComments(source);
      const analysis = analyzeSource(source);
      sources.set(path, {
        path,
        test: isTestSource(path),
        edges: edgeSpecifiersOf(source),
        calls: analysis.calls,
        callSites: analysis.callSites,
        useServer: /^\s*["']use server["']/.test(code),
        valueExports: hasValueExport(source),
        mutationExports: mutationExportsOf(source),
        exportedCallers: exportedCallersOf(source),
        masked: maskedSource(source),
      });
    }
  };
  visit(root);
  return { sources, packages };
}

function candidates(base: string): string[] {
  const extensions = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".json"];
  const stem = /\.[cm]?js$/.test(base) ? base.replace(/\.[cm]?js$/, "") : base;
  return [base, ...extensions.map(extension => stem + extension), ...[".ts", ".tsx", ".mts", ".cts"].map(extension => `${base}/index${extension}`)];
}

type Resolution = { target?: string; kind: "relative" | "workspace" | "alias" | "external" | "asset"; unresolved: boolean };
const assetSpecifier = /\.(?:css|scss|sass|less|ico|png|jpe?g|gif|svg|webp|woff2?|ttf|eot|txt|md)$/i;

/** Resolve relative, alias and workspace-package specifiers without the TypeScript compiler API. */
export function resolveSpecifier(from: string, specifier: string, files: ReadonlySet<string>, packages: ReadonlyMap<string, Package>): Resolution {
  if (assetSpecifier.test(specifier)) return { kind: "asset", unresolved: false };
  if (specifier.startsWith(".")) {
    const base = normalize(relative("/", resolve("/", dirname(from), specifier)));
    const target = candidates(base).find(candidate => files.has(candidate));
    return target ? { target, kind: "relative", unresolved: false } : { kind: "relative", unresolved: true };
  }
  if (specifier.startsWith("@/")) {
    const base = `src/${specifier.slice(2)}`;
    const target = candidates(base).find(candidate => files.has(candidate));
    return target ? { target, kind: "alias", unresolved: false } : { kind: "alias", unresolved: true };
  }
  for (const name of [...packages.keys()].sort((left, right) => right.length - left.length)) {
    if (specifier !== name && !specifier.startsWith(`${name}/`)) continue;
    const packageData = packages.get(name)!;
    const subpath = specifier === name ? "" : specifier.slice(name.length);
    const key = subpath ? `./${subpath.replace(/^\//, "")}` : ".";
    let exported = packageData.exports[key];
    if (!exported) for (const [pattern, value] of Object.entries(packageData.exports)) {
      const star = pattern.indexOf("*");
      if (star < 0) continue;
      const prefix = pattern.slice(0, star), suffix = pattern.slice(star + 1);
      if (key.startsWith(prefix) && key.endsWith(suffix)) { exported = value.replace("*", key.slice(prefix.length, key.length - suffix.length)); break; }
    }
    const base = exported ? `${packageData.dir}/${exported.replace(/^\.\//, "")}` : `${packageData.dir}/src${subpath}`;
    const target = candidates(base).find(candidate => files.has(candidate));
    return target ? { target, kind: "workspace", unresolved: false } : { kind: "workspace", unresolved: true };
  }
  return { kind: "external", unresolved: false };
}

const rootMatchers: { kind: string; pattern: RegExp }[] = [
  { kind: "app-entry", pattern: /^apps\/[^/]+\/src\/app\/(?:.*\/)?(?:route|page|layout|template|default)\.[cm]?tsx?$/ },
  { kind: "app-server", pattern: /^apps\/[^/]+\/src\/server\/.+\.[cm]?ts$/ },
  { kind: "workplace-api", pattern: /^platform\/workplace\/src\/routes\/api\/.+\.[cm]?ts$/ },
  { kind: "product-api", pattern: /^products\/[^/]+\/ui\/src\/routes\/api\/.+\.[cm]?ts$/ },
  { kind: "product-server", pattern: /^products\/[^/]+\/ui\/src\/server\/.+\.[cm]?ts$/ },
  { kind: "jobs", pattern: /^platform\/runtime\/server\/src\/.+\/jobs[^/]*\.[cm]?ts$/ },
];

function rootKind(source: Source): string | undefined {
  if (source.test) return undefined;
  for (const matcher of rootMatchers) if (matcher.pattern.test(source.path)) return matcher.kind;
  if (source.useServer && /^apps\/[^/]+\/src\//.test(source.path)) return "server-action";
  return undefined;
}

function forwardReachable(roots: readonly string[], edges: ReadonlyMap<string, ReadonlySet<string>>): Set<string> {
  const reachable = new Set<string>();
  const queue = [...roots];
  for (const root of roots) reachable.add(root);
  for (let index = 0; index < queue.length; index++) {
    for (const target of edges.get(queue[index]!) ?? []) if (!reachable.has(target)) { reachable.add(target); queue.push(target); }
  }
  return reachable;
}

function rootSamples(target: string, reverse: ReadonlyMap<string, ReadonlySet<string>>, roots: ReadonlySet<string>): string[] {
  const found = new Set<string>();
  const visited = new Set<string>([target]);
  const queue = [target];
  for (let index = 0; index < queue.length; index++) {
    const node = queue[index]!;
    if (roots.has(node)) found.add(node);
    for (const parent of reverse.get(node) ?? []) if (!visited.has(parent)) { visited.add(parent); queue.push(parent); }
  }
  return [...found].sort().slice(0, 3);
}

/** Read-only production-entry reachability oracle for owner server command calls. */
export function scanRepository(root = repositoryRoot): ReachabilityReport {
  const { sources, packages } = readSources(root);
  const files = new Set(sources.keys());
  const moduleEdges = new Map<string, Set<string>>();
  const valueEdges = new Map<string, Set<string>>();
  const reverseModule = new Map<string, Set<string>>();
  const reverseValue = new Map<string, Set<string>>();
  const unresolved: ReachabilityReport["unresolved"] = { relative: 0, workspace: 0, alias: 0, skippedExternal: 0, skippedAsset: 0, samples: [] };
  let edgeCount = 0, valueEdgeCount = 0, skippedTypeOnly = 0, skippedTypesOnlyTarget = 0;
  const addEdge = (from: string, to: string, graph: Map<string, Set<string>>, reverse: Map<string, Set<string>>): boolean => {
    let outgoing = graph.get(from);
    if (!outgoing) { outgoing = new Set(); graph.set(from, outgoing); }
    if (outgoing.has(to)) return false;
    outgoing.add(to);
    let incoming = reverse.get(to);
    if (!incoming) { incoming = new Set(); reverse.set(to, incoming); }
    incoming.add(from);
    return true;
  };
  for (const source of sources.values()) for (const edge of source.edges) {
    const resolution = resolveSpecifier(source.path, edge.specifier, files, packages);
    if (resolution.kind === "external") { unresolved.skippedExternal++; continue; }
    if (resolution.kind === "asset") { unresolved.skippedAsset++; continue; }
    if (resolution.unresolved) {
      unresolved[resolution.kind]++;
      if (unresolved.samples.length < 40) unresolved.samples.push({ kind: resolution.kind, from: source.path, specifier: edge.specifier });
      continue;
    }
    const target = resolution.target!;
    if (addEdge(source.path, target, moduleEdges, reverseModule)) edgeCount++;
    if (edge.typeOnly) { skippedTypeOnly++; continue; }
    if (edge.namespaceOrStar && !sources.get(target)?.valueExports) { skippedTypesOnlyTarget++; continue; }
    if (addEdge(source.path, target, valueEdges, reverseValue)) valueEdgeCount++;
  }

  const byKind: Record<string, number> = {};
  const rootList: string[] = [];
  for (const source of [...sources.values()].sort((left, right) => comparePaths(left.path, right.path))) {
    const kind = rootKind(source);
    if (!kind) continue;
    rootList.push(source.path);
    byKind[kind] = (byKind[kind] ?? 0) + 1;
  }
  const rootSet = new Set(rootList);
  const reachable = forwardReachable(rootList, moduleEdges);
  const valueReachableSet = forwardReachable(rootList, valueEdges);

  const mutationByKind: Record<string, number> = {};
  const mutationRootList: string[] = [];
  for (const source of [...sources.values()].sort((left, right) => comparePaths(left.path, right.path))) {
    if (source.test) continue;
    let kind: string | undefined;
    if ((mutationRouteFile.test(source.path) || productApiFile.test(source.path)) && source.mutationExports.length) kind = "mutation-route";
    else if (source.useServer) kind = "server-action";
    else if (rootKind(source) === "jobs") kind = "jobs";
    if (!kind) continue;
    mutationRootList.push(source.path);
    mutationByKind[kind] = (mutationByKind[kind] ?? 0) + 1;
  }
  const mutationRootSet = new Set(mutationRootList);
  const mutationReachableSet = forwardReachable(mutationRootList, valueEdges);
  const mutationFanOut = mutationRootList.map(path => ({ path, edges: forwardReachable([path], valueEdges).size })).sort((left, right) => right.edges - left.edges || comparePaths(left.path, right.path)).slice(0, 20);
  const calledIdentifiers = calledIdentifiersOf(sources);

  const calls: ReachabilityCall[] = [];
  for (const source of [...sources.values()].sort((left, right) => comparePaths(left.path, right.path))) {
    if (!ownerDirectory.test(source.path) || source.callSites === 0) continue;
    const isReachable = reachable.has(source.path);
    const isValueReachable = valueReachableSet.has(source.path);
    const isMutationReachable = mutationReachableSet.has(source.path);
    calls.push({
      path: source.path,
      callSites: source.callSites,
      calls: source.calls,
      reachable: isReachable,
      reachableFromSample: isReachable ? rootSamples(source.path, reverseModule, rootSet) : [],
      valueReachable: isValueReachable,
      valueReachableFromSample: isValueReachable ? rootSamples(source.path, reverseValue, rootSet) : [],
      mutationReachable: isMutationReachable,
      mutationReachableFromSample: isMutationReachable ? rootSamples(source.path, reverseValue, mutationRootSet) : [],
      exportedCallNames: source.exportedCallers,
      exportedNamesCalledOutsideTests: source.exportedCallers.filter(name => calledIdentifiers.has(name)),
      importerCount: reverseModule.get(source.path)?.size ?? 0,
    });
  }
  const byReachability = (predicate: (call: ReachabilityCall) => boolean) => calls.filter(predicate);
  const moduleReachableCalls = byReachability(call => call.reachable);
  const unreachableCalls = byReachability(call => !call.reachable);
  const valueReachableCalls = byReachability(call => call.valueReachable);
  const valueUnreachableCalls = byReachability(call => !call.valueReachable);
  const typeOnlyOnlyCalls = byReachability(call => call.reachable && !call.valueReachable);
  const mutationReachableCalls = byReachability(call => call.mutationReachable);
  const notMutationReachableCalls = byReachability(call => !call.mutationReachable);
  const sum = (list: readonly ReachabilityCall[]) => list.reduce((value, call) => value + call.callSites, 0);
  const top = (list: readonly ReachabilityCall[], limit = 20) => [...list].sort((left, right) => right.callSites - left.callSites || comparePaths(left.path, right.path)).slice(0, limit).map(call => ({ path: call.path, callSites: call.callSites }));
  return {
    schema: 1,
    layout: "modules/*/server/src/**/*.ts; roots=production/mutation Next+jobs entries; tests excluded from roots; value edges exclude type-only bindings",
    scanned: {
      files: files.size,
      ts: [...files].filter(path => path.endsWith(".ts")).length,
      tsx: [...files].filter(path => path.endsWith(".tsx")).length,
      testFiles: [...files].filter(path => isTestSource(path)).length,
      packageManifests: packages.size,
    },
    roots: { count: rootList.length, byKind, samples: rootList.slice(0, 20) },
    mutationRoots: { count: mutationRootList.length, byKind: mutationByKind, samples: mutationRootList.slice(0, 20), topFanOut: mutationFanOut },
    edges: { count: edgeCount, filesWithEdges: moduleEdges.size, valueCount: valueEdgeCount, skippedTypeOnly, skippedTypesOnlyTarget },
    unresolved: {
      relative: unresolved.relative,
      workspace: unresolved.workspace,
      alias: unresolved.alias,
      skippedExternal: unresolved.skippedExternal,
      skippedAsset: unresolved.skippedAsset,
      samples: unresolved.samples,
    },
    calls,
    totals: {
      callFiles: calls.length,
      callSites: sum(calls),
      reachableCallFiles: moduleReachableCalls.length,
      reachableCallSites: sum(moduleReachableCalls),
      unreachableCallFiles: unreachableCalls.length,
      unreachableCallSites: sum(unreachableCalls),
      valueReachableCallFiles: valueReachableCalls.length,
      valueReachableCallSites: sum(valueReachableCalls),
      valueUnreachableCallFiles: valueUnreachableCalls.length,
      valueUnreachableCallSites: sum(valueUnreachableCalls),
      typeOnlyOnlyCallFiles: typeOnlyOnlyCalls.length,
      typeOnlyOnlyCallSites: sum(typeOnlyOnlyCalls),
      mutationReachableCallFiles: mutationReachableCalls.length,
      mutationReachableCallSites: sum(mutationReachableCalls),
      notMutationReachableCallFiles: notMutationReachableCalls.length,
      notMutationReachableCallSites: sum(notMutationReachableCalls),
    },
    topUnreachable: top(unreachableCalls),
    topValueUnreachable: top(valueUnreachableCalls),
    topMutationReachable: top(mutationReachableCalls, 25),
    reachableSources: [...reachable].filter(path => path.startsWith("modules/")).sort(comparePaths),
    mutationReachableSources: [...mutationReachableSet].filter(path => path.startsWith("modules/")).sort(comparePaths),
    typeOnlyOnly: typeOnlyOnlyCalls.map(call => call.path),
    notMutationReachable: notMutationReachableCalls.map(call => call.path),
    limitation: "Lexical analysis: exported-name and call-name attribution follows direct identifiers only; aliases, re-export chains beyond value edges, method/dynamic dispatch and control flow are not resolved.",
  };
}

export function formatJsonLine(report: ReachabilityReport): string {
  return `${reachabilityPrefix}${JSON.stringify(report)}`;
}

export function formatHuman(report: ReachabilityReport): string {
  const totals = report.totals;
  const header = `TS reachability: scanned=${report.scanned.files} roots=${report.roots.count} moduleEdges=${report.edges.count} valueEdges=${report.edges.valueCount} callFiles=${totals.callFiles} callSites=${totals.callSites}`;
  const moduleLine = `Module reachable=${totals.reachableCallFiles}/${totals.reachableCallSites} unreachable=${totals.unreachableCallFiles}/${totals.unreachableCallSites}`;
  const valueLine = `Value reachable=${totals.valueReachableCallFiles}/${totals.valueReachableCallSites} value unreachable=${totals.valueUnreachableCallFiles}/${totals.valueUnreachableCallSites} type-only-only=${totals.typeOnlyOnlyCallFiles}/${totals.typeOnlyOnlyCallSites}`;
  const mutationLine = `Mutation roots=${report.mutationRoots.count} mutation reachable=${totals.mutationReachableCallFiles}/${totals.mutationReachableCallSites} not mutation reachable=${totals.notMutationReachableCallFiles}/${totals.notMutationReachableCallSites}`;
  const unresolved = `Unresolved specifiers: relative=${report.unresolved.relative} workspace=${report.unresolved.workspace} alias=${report.unresolved.alias} skippedExternal=${report.unresolved.skippedExternal} skippedAsset=${report.unresolved.skippedAsset} skippedTypeOnly=${report.edges.skippedTypeOnly} skippedTypesOnlyTarget=${report.edges.skippedTypesOnlyTarget}`;
  const topModule = report.topUnreachable.map(call => `${call.callSites}\t${call.path}`);
  const topValue = report.topValueUnreachable.map(call => `${call.callSites}\t${call.path}`);
  const topMutation = report.topMutationReachable.map(call => `${call.callSites}\t${call.path}`);
  return [header, moduleLine, valueLine, mutationLine, unresolved, "TOP MODULE UNREACHABLE", ...topModule, "TOP VALUE UNREACHABLE", ...topValue, "TOP MUTATION REACHABLE", ...topMutation, "TOP MUTATION ROOT FAN-OUT", ...report.mutationRoots.topFanOut.map(root => `${root.edges}\t${root.path}`)].join("\n");
}

if (import.meta.main) {
  const report = scanRepository();
  console.error(formatHuman(report));
  if (report.unresolved.relative || report.unresolved.workspace || report.unresolved.alias) {
    console.error(`TS_REACHABILITY_UNRESOLVED:${report.unresolved.relative + report.unresolved.workspace + report.unresolved.alias}`);
  }
  console.log(formatJsonLine(report));
}
