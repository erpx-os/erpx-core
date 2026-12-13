import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

export const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const sql = /\b(?:SELECT|INSERT\s+INTO|UPDATE\s+[^\s]+\s+SET|DELETE\s+FROM|TRUNCATE|LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory_xact_lock|BEGIN|COMMIT|ROLLBACK|SAVEPOINT|RELEASE\s+SAVEPOINT|SET\s+(?:LOCAL\s+)?)\b/i;

/** Text matches SQL either literally or after decoding numeric
 *  `String.fromCharCode(...)` sequences, which assemble SQL heads
 *  (e.g. 83, 69, 76, 69, 67, 84 = SELECT) with no literal keyword. */
function matchesSql(text: string): boolean {
  if (sql.test(text)) return true;
  let decoded = "";
  for (const match of text.matchAll(/String\.fromCharCode\(([\d\s,]+)\)/g)) {
    decoded += match[1].split(",").map(part => String.fromCharCode(Number(part.trim()))).join("");
  }
  return decoded.length > 0 && sql.test(decoded);
}
type Import = { specifier: string; imported: string };
type Source = {
  path: string;
  text: string;
  tree: ts.SourceFile;
  exports: Set<string>;
  exportNodes: Map<string, ts.Node>;
  imports: Map<string, Import>;
  reexports: Map<string, Import>;
  starReexports: string[];
  jsonImports: Set<string>;
};
type Finding = { path: string; line: number; kind: "json-renderer" | "literal" | "sql-value"; snippet: string };

function sources(root: string): Source[] {
  const rows: Source[] = [];
  const visit = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) visit(full);
      else if (entry.isFile() && entry.name.endsWith(".ts") && !/\.(?:test|spec)\.ts$/.test(entry.name)) {
        const path = relative(root, full).replaceAll("\\", "/");
        if (!/^modules\/[^/]+\/server\/src\//.test(path)) continue;
        const text = readFileSync(full, "utf8");
        const tree = ts.createSourceFile(path, text, ts.ScriptTarget.Latest, true);
        const exports = new Set<string>();
        const exportNodes = new Map<string, ts.Node>();
        const imports = new Map<string, Import>();
        const reexports = new Map<string, Import>();
        const starReexports: string[] = [];
        const jsonImports = new Set<string>();
        for (const statement of tree.statements) {
          if (ts.isImportDeclaration(statement) && ts.isStringLiteral(statement.moduleSpecifier)) {
            const specifier = statement.moduleSpecifier.text;
            const clause = statement.importClause;
            const names: Array<[string, string]> = [];
            if (clause?.name) names.push([clause.name.text, "default"]);
            const named = clause?.namedBindings;
            if (named && ts.isNamespaceImport(named)) names.push([named.name.text, "*"]);
            if (named && ts.isNamedImports(named)) {
              for (const element of named.elements) names.push([element.name.text, element.propertyName?.text ?? element.name.text]);
            }
            if (specifier.endsWith(".json")) {
              const file = resolve(dirname(full), specifier);
              if (existsSync(file) && sql.test(readFileSync(file, "utf8"))) for (const [local] of names) jsonImports.add(local);
            }
            if (specifier.startsWith(".") || specifier.startsWith("@erpx/")) for (const [local, imported] of names) imports.set(local, { specifier, imported });
          }
          if (ts.isExportDeclaration(statement)) {
            // `export * from "..."` carries no exportClause; record it as a star re-export.
            if (!statement.exportClause) {
              if (statement.moduleSpecifier && ts.isStringLiteral(statement.moduleSpecifier)) starReexports.push(statement.moduleSpecifier.text);
              continue;
            }
            if (ts.isNamespaceExport(statement.exportClause)) {
              if (statement.moduleSpecifier && ts.isStringLiteral(statement.moduleSpecifier)) starReexports.push(statement.moduleSpecifier.text);
              continue;
            }
            if (!ts.isNamedExports(statement.exportClause)) continue;
            for (const element of statement.exportClause.elements) {
              const name = element.name.text;
              exports.add(name);
              exportNodes.set(name, statement);
              if (statement.moduleSpecifier && ts.isStringLiteral(statement.moduleSpecifier)) {
                reexports.set(name, { specifier: statement.moduleSpecifier.text, imported: element.propertyName?.text ?? name });
              }
            }
          }
          if (ts.canHaveModifiers(statement) && ts.getModifiers(statement)?.some(modifier => modifier.kind === ts.SyntaxKind.ExportKeyword)) {
            if ((ts.isFunctionDeclaration(statement) || ts.isClassDeclaration(statement)) && statement.name) {
              exports.add(statement.name.text);
              exportNodes.set(statement.name.text, statement);
            }
            if (ts.isVariableStatement(statement)) {
              for (const declaration of statement.declarationList.declarations) {
                if (ts.isIdentifier(declaration.name)) {
                  exports.add(declaration.name.text);
                  exportNodes.set(declaration.name.text, declaration);
                }
              }
            }
          }
        }
        rows.push({ path, text, tree, exports, exportNodes, imports, reexports, starReexports, jsonImports });
      }
    }
  };
  visit(join(root, "modules"));
  return rows;
}

function resolveModule(root: string, from: string, specifier: string): string | undefined {
  // Owner packages import each other by workspace alias
  // (`@erpx/<owner>-server/<subpath>` -> `modules/<owner>/server/src/<subpath>`);
  // ignoring aliases blinded cross-file taint and collapsed the count to zero.
  const alias = /^@erpx\/([^/]+?)(?:-server)?(?:\/(.+))?$/.exec(specifier);
  const base = alias
    ? join(root, "modules", alias[1], "server", "src", ...(alias[2] ? alias[2].split("/") : []))
    : resolve(dirname(join(root, from)), specifier);
  for (const candidate of [base, `${base}.ts`, join(base, "index.ts")]) {
    const path = relative(root, candidate).replaceAll("\\", "/");
    if (existsSync(candidate) && candidate.endsWith(".ts")) return path;
  }
  return undefined;
}

/** True only when `node` actually references one of `names` as an identifier.
 *  Raw-text matching taints unrelated string literals and comments that happen
 *  to contain a renderer's name, producing false execution findings. */
function mentions(node: ts.Node, names: Set<string>): boolean {
  if (!names.size) return false;
  let found = false;
  const visit = (current: ts.Node): void => {
    if (found) return;
    if (ts.isIdentifier(current) && names.has(current.text)) { found = true; return; }
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
}

/** Bare `one`/`all`/`run(db, sql, ...binds)` from the platform runtime SQL
 *  module execute via `db.prepare(sql)` internally, so the imported binding
 *  (or its namespace property) is an execution callee. Local closures named
 *  `one`/`all`/`run` never count: the import specifier must name runtime/sql. */
function bareHelper(row: Source, expression: ts.Node): boolean {
  const names = ["one", "all", "run"];
  if (ts.isIdentifier(expression)) {
    const imported = row.imports.get(expression.text);
    return !!imported && names.includes(imported.imported) && /(?:^|\/)runtime\/sql$/.test(imported.specifier);
  }
  if (ts.isPropertyAccessExpression(expression) && ts.isIdentifier(expression.expression)) {
    const imported = row.imports.get(expression.expression.text);
    return !!imported && imported.imported === "*" && names.includes(expression.name.text)
      && /(?:^|\/)runtime\/sql$/.test(imported.specifier);
  }
  return false;
}

/** Every identifier bound by a variable name, including nested destructuring. */
function boundNames(name: ts.BindingName): string[] {
  if (ts.isIdentifier(name)) return [name.text];
  if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) {
    return name.elements.flatMap(element => ts.isBindingElement(element) ? boundNames(element.name) : []);
  }
  return [];
}

export function audit(root = repositoryRoot): Finding[] {
  const rows = sources(root);
  const byPath = new Map(rows.map(row => [row.path, row]));
  const taintedExports = new Map(rows.map(row => [row.path, new Set<string>()]));
  const taintedLocals = new Map(rows.map(row => [row.path, new Set(row.jsonImports)]));
  let changed = true;
  while (changed) {
    changed = false;
    for (const row of rows) {
      const locals = taintedLocals.get(row.path)!;
      const exported = taintedExports.get(row.path)!;
      for (const [local, imported] of row.imports) {
        const target = resolveModule(root, row.path, imported.specifier);
        const source = target ? taintedExports.get(target) : undefined;
        if (source && (imported.imported === "*" ? source.size : source.has(imported.imported)) && !locals.has(local)) {
          locals.add(local);
          changed = true;
        }
      }
      for (const [name, imported] of row.reexports) {
        const target = resolveModule(root, row.path, imported.specifier);
        if (target && taintedExports.get(target)?.has(imported.imported) && !exported.has(name)) {
          exported.add(name);
          changed = true;
        }
      }
      for (const specifier of row.starReexports) {
        const target = resolveModule(root, row.path, specifier);
        for (const name of target ? taintedExports.get(target) ?? [] : []) {
          if (!exported.has(name)) { exported.add(name); changed = true; }
        }
      }
      for (const [name, node] of row.exportNodes) {
        if (!exported.has(name) && mentions(node, locals)) {
          exported.add(name);
          changed = true;
        }
      }
      const visit = (node: ts.Node): void => {
        if (ts.isVariableDeclaration(node) && node.initializer) {
          const text = node.initializer.getText(row.tree);
          if (matchesSql(text) || mentions(node.initializer, locals)) {
            for (const name of boundNames(node.name)) {
              if (!locals.has(name)) { locals.add(name); changed = true; }
            }
          }
        }
        if ((ts.isForOfStatement(node) || ts.isForInStatement(node)) && mentions(node.expression, locals)) {
          // Loop variables over a tainted collection (e.g. literal SQL
          // checks) carry the taint into `prepare(check.query)` call sites.
          const names = ts.isVariableDeclarationList(node.initializer)
            ? node.initializer.declarations.flatMap(declaration => boundNames(declaration.name))
            : ts.isIdentifier(node.initializer) ? [node.initializer.text] : [];
          for (const name of names) {
            if (!locals.has(name)) { locals.add(name); changed = true; }
          }
        }
        if ((ts.isFunctionDeclaration(node) || ts.isFunctionExpression(node)) && node.name && !locals.has(node.name.text)) {
          const text = node.getText(row.tree);
          if (matchesSql(text) || mentions(node, locals)) { locals.add(node.name.text); changed = true; }
        }
        ts.forEachChild(node, visit);
      };
      visit(row.tree);
    }
  }
  const findings: Finding[] = [];
  for (const row of rows) {
    const localTainted = taintedLocals.get(row.path)!;
    const visit = (node: ts.Node): void => {
      if (ts.isCallExpression(node)) {
        const expression = node.expression;
        const prepare = ts.isPropertyAccessExpression(expression) && ["prepare", "query", "execute"].includes(expression.name.text);
        const assertion = ts.isIdentifier(expression) && expression.text === "assertion";
        const bare = bareHelper(row, expression);
        if (prepare || assertion || bare) {
          const argument = node.arguments[assertion ? 3 : bare ? 1 : 0];
          if (argument) {
            const text = argument.getText(row.tree);
            const rendered = mentions(argument, localTainted);
            // Native plan/read facades hand SQL back as a `.sql`/`.query`/`sql`/`query`
            // value and run it on the caller's open unit; the value name is the only
            // static SQL evidence at this call site.
            let value = argument;
            while (ts.isNonNullExpression(value)) value = value.expression;
            const sqlValue = (ts.isPropertyAccessExpression(value) && ["sql", "query"].includes(value.name.text))
              || (ts.isIdentifier(value) && ["sql", "query"].includes(value.text));
            if (rendered || sqlValue || matchesSql(text)) {
              const line = row.tree.getLineAndCharacterOfPosition(node.getStart(row.tree)).line + 1;
              findings.push({
                path: row.path,
                line,
                kind: sqlValue ? "sql-value" : rendered ? "json-renderer" : "literal",
                snippet: text.slice(0, 160),
              });
            }
          }
        }
      }
      ts.forEachChild(node, visit);
    };
    visit(row.tree);
  }
  return findings.sort((left, right) => left.path.localeCompare(right.path) || left.line - right.line);
}

if (import.meta.main) {
  const findings = audit();
  for (const finding of findings) console.log(`${finding.path}:${finding.line}:${finding.kind}:${finding.snippet}`);
  console.log(`TS_SQL_EXECUTION_AUDIT:${findings.length} (static call-site inventory; reachability requires entrypoint analysis)`);
  if (process.argv.includes("--check") && findings.length) process.exitCode = 1;
}
