import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

export const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
export const kpiPrefix = "TS_EXECUTION_KPI_JSON:";
const targets = ["executeCommand", "nativeExecuteCommand"] as const;
type Target = (typeof targets)[number];
const layout = "modules/*/server/src/**/*.ts";
const testExclusion = "*.test.ts,*.spec.ts,**/testing/**,**/__tests__/**";

export type SourceAnalysis = { imports: Target[]; calls: Record<Target, number>; callSites: number };
export type OwnerKpi = {
  owner: string;
  tsFiles: number;
  importFiles: number;
  callFiles: number;
  callSites: number;
  calls: Record<Target, number>;
};
export type ExecutionKpi = {
  schema: 1;
  layout: string;
  testExclusion: string;
  owners: OwnerKpi[];
  totals: { owners: number; tsFiles: number; importFiles: number; callFiles: number; callSites: number; calls: Record<Target, number> };
};

const ownerPattern = /^modules\/([^/]+)\/server\/src\//;
const commandModule = /(?:^|\/)(?:commands|[^/]*-commands)$/;

/** Test sources and test-support trees never contribute to the execution KPI. */
export function isTestSource(path: string): boolean {
  const normalized = path.replaceAll("\\", "/");
  return /\.(?:test|spec)\.[cm]?tsx?$/.test(normalized) || /(?:^|\/)(?:testing|__tests__)\//.test(normalized);
}

function ownerOf(path: string): string | undefined {
  return ownerPattern.exec(path.replaceAll("\\", "/"))?.[1];
}

function bindings(tree: ts.SourceFile) {
  const locals = new Map<string, Target>();
  const namespaces = new Map<string, ReadonlySet<Target>>();
  for (const statement of tree.statements) {
    if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier)) continue;
    const clause = statement.importClause;
    if (!clause || clause.isTypeOnly) continue;
    const viaCommandsModule = commandModule.test(statement.moduleSpecifier.text);
    const named = clause.namedBindings;
    if (named && ts.isNamedImports(named)) for (const element of named.elements) {
      if (element.isTypeOnly) continue;
      const imported = element.propertyName?.text ?? element.name.text;
      const target = targets.find(candidate => candidate === imported);
      if (target) locals.set(element.name.text, target);
    }
    // Namespace/default imports count only when the specifier is a commands module;
    // an unrelated object with a method named executeCommand is not a TS execution.
    const namespaceTargets: ReadonlySet<Target> = new Set(targets);
    if (named && ts.isNamespaceImport(named) && viaCommandsModule) namespaces.set(named.name.text, namespaceTargets);
    if (clause.name && viaCommandsModule) namespaces.set(clause.name.text, namespaceTargets);
  }
  return { locals, namespaces };
}

function calledTarget(expression: ts.Expression, locals: Map<string, Target>, namespaces: Map<string, ReadonlySet<Target>>): Target | undefined {
  let expressionNode = expression;
  while (ts.isParenthesizedExpression(expressionNode) || ts.isAsExpression(expressionNode) || ts.isSatisfiesExpression(expressionNode) || ts.isNonNullExpression(expressionNode)) expressionNode = expressionNode.expression;
  if (ts.isIdentifier(expressionNode)) return locals.get(expressionNode.text);
  if (ts.isPropertyAccessExpression(expressionNode) && ts.isIdentifier(expressionNode.expression)) {
    const bound = namespaces.get(expressionNode.expression.text);
    const target = targets.find(candidate => candidate === expressionNode.name.text);
    if (bound && target && bound.has(target)) return target;
  }
  return undefined;
}

/** AST scan: imports and invocations are distinct nodes, so comments and string literals cannot become calls. */
export function analyzeSource(path: string, source: string): SourceAnalysis {
  const tree = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, false);
  const { locals, namespaces } = bindings(tree);
  const imports = new Set<Target>([...locals.values()]);
  for (const bound of namespaces.values()) for (const target of bound) imports.add(target);
  const calls: Record<Target, number> = { executeCommand: 0, nativeExecuteCommand: 0 };
  const visit = (node: ts.Node): void => {
    if (ts.isCallExpression(node)) {
      const target = calledTarget(node.expression, locals, namespaces);
      if (target) calls[target]++;
    }
    ts.forEachChild(node, visit);
  };
  visit(tree);
  return { imports: [...imports].sort((left, right) => targets.indexOf(left) - targets.indexOf(right)), calls, callSites: calls.executeCommand + calls.nativeExecuteCommand };
}

export function analyzeSources(sources: readonly { path: string; source: string }[]): ExecutionKpi {
  const byOwner = new Map<string, OwnerKpi>();
  for (const { path, source } of sources) {
    if (isTestSource(path)) continue;
    const owner = ownerOf(path);
    if (!owner) continue;
    let row = byOwner.get(owner);
    if (!row) {
      row = { owner, tsFiles: 0, importFiles: 0, callFiles: 0, callSites: 0, calls: { executeCommand: 0, nativeExecuteCommand: 0 } };
      byOwner.set(owner, row);
    }
    row.tsFiles++;
    const { imports, calls, callSites } = analyzeSource(path, source);
    if (imports.length) row.importFiles++;
    if (callSites) row.callFiles++;
    row.callSites += callSites;
    for (const target of targets) row.calls[target] += calls[target];
  }
  const owners = [...byOwner.values()].sort((left, right) => left.owner.localeCompare(right.owner));
  const totals: ExecutionKpi["totals"] = { owners: owners.length, tsFiles: 0, importFiles: 0, callFiles: 0, callSites: 0, calls: { executeCommand: 0, nativeExecuteCommand: 0 } };
  for (const row of owners) {
    totals.tsFiles += row.tsFiles;
    totals.importFiles += row.importFiles;
    totals.callFiles += row.callFiles;
    totals.callSites += row.callSites;
    for (const target of targets) totals.calls[target] += row.calls[target];
  }
  return { schema: 1, layout, testExclusion, owners, totals };
}

/** Read-only repository scan of the configured owner server TypeScript layout. */
export function scanRepository(root = repositoryRoot): ExecutionKpi {
  const sources: { path: string; source: string }[] = [];
  const visit = (directory: string): void => {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      const full = join(directory, entry.name);
      if (entry.isDirectory()) visit(full);
      else if (entry.isFile() && entry.name.endsWith(".ts")) sources.push({ path: relative(root, full).replaceAll("\\", "/"), source: readFileSync(full, "utf8") });
    }
  };
  for (const owner of readdirSync(join(root, "modules"), { withFileTypes: true })) {
    if (!owner.isDirectory()) continue;
    const src = join(root, "modules", owner.name, "server", "src");
    if (existsSync(src)) visit(src);
  }
  return analyzeSources(sources);
}

export function formatJsonLine(kpi: ExecutionKpi): string {
  return `${kpiPrefix}${JSON.stringify(kpi)}`;
}

export function formatHuman(kpi: ExecutionKpi): string {
  const row = (name: string, values: readonly (string | number)[]) => [name, ...values].join("\t");
  const header = row("owner", ["tsFiles", "importFiles", "callFiles", "callSites", "executeCommand", "nativeExecuteCommand"]);
  const lines = kpi.owners.map(owner => row(owner.owner, [owner.tsFiles, owner.importFiles, owner.callFiles, owner.callSites, owner.calls.executeCommand, owner.calls.nativeExecuteCommand]));
  const totals = kpi.totals;
  lines.push(row("TOTAL", [totals.tsFiles, totals.importFiles, totals.callFiles, totals.callSites, totals.calls.executeCommand, totals.calls.nativeExecuteCommand]));
  return [`TS execution KPI (${kpi.layout}; excluded tests: ${kpi.testExclusion})`, header, ...lines].join("\n");
}

if (import.meta.main) {
  const kpi = scanRepository();
  console.log(formatHuman(kpi));
  console.log(formatJsonLine(kpi));
}
