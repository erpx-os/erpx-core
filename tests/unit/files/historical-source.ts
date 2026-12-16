import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import ts from 'typescript';

const rootDir = resolve(__dirname, '../../..');

/** Pre-reorg commits kept the Files owner under packages/server-files. */
const legacy = (path: string) => path.replace('modules/files/server/src/', 'packages/server-files/src/');

/** Resolve a historical Files path against the current and pre-reorg layouts. */
export function historicalPath(rev: string, path: string): string {
  for (const candidate of [path, legacy(path)]) {
    try {
      execFileSync('git', ['cat-file', '-e', `${rev}:${candidate}`], { cwd: rootDir, stdio: 'ignore' });
      return candidate;
    } catch {}
  }
  throw new Error(`HISTORICAL_PATH_MISSING:${rev}:${path}`);
}

/** File bytes at a historical Files commit, across the workspace reorg. */
export function historicalSource(rev: string, path: string): string {
  return execFileSync('git', ['show', `${rev}:${historicalPath(rev, path)}`], { cwd: rootDir, encoding: 'utf8' });
}

/** SQL-bearing literal extraction keeps the oracle on rendered statement bytes
 * while workspace package renames rewrite surrounding imports. */
const STATEMENT = /\b(SELECT|INSERT INTO|UPDATE |DELETE FROM|LOCK TABLE|FOR UPDATE|FOR SHARE|pg_advisory)\b/;

/** Every SQL-bearing literal in source order, with surrounding code ignored. */
export function sqlLiterals(text: string): string[] {
  const file = ts.createSourceFile('source.ts', text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const found: string[] = [];
  const visit = (node: ts.Node) => {
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateExpression(node)) {
      const source = node.getText(file);
      if (STATEMENT.test(source)) {
        found.push(source);
        return;
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
}
