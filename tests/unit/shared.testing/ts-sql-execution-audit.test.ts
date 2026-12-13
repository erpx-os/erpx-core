import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, test } from 'vitest';
import { audit } from '../../../scripts/testing/ts-sql-execution-audit';

const roots: string[] = [];
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

function fixture(extended = false) {
  const root = mkdtempSync(join(tmpdir(), 'erpx-ts-sql-audit-'));
  roots.push(root);
  const src = join(root, 'modules/demo/server/src');
  mkdirSync(src, { recursive: true });
  const write = (name: string, text: string) => writeFileSync(join(src, name), text);
  write('contract.json', JSON.stringify({ head: 'SELECT id FROM demo WHERE company_id=?' }));
  write('renderer.ts', "import contract from './contract.json' with { type: 'json' };\nexport const head = () => contract.head;\n");
  write('caller.ts', "import { head } from './renderer';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(head());\n");
  write('literal.ts', "export const lock = (db: { prepare(sql: string): unknown }) => db.prepare('LOCK TABLE demo IN SHARE MODE');\n");
  write('native.ts', "export const read = async () => (await fetch('/native')).json();\n");
  if (extended) {
    write('builder.ts', "export const head = `SELECT id FROM demo WHERE id=?`;\n");
    write('builder-caller.ts', "import { head } from './builder';\nexport const read = (db: { query(sql: string): unknown }) => db.query(head);\n");
    write('assertion.ts', "export const guard = (db: unknown, key: string, step: string, id: string) => assertion(db, key, step, `EXISTS(SELECT 1 FROM demo WHERE id=?)`, [id]);\n");
    write('execute.ts', "export const write = (db: { execute(sql: string): unknown }) => db.execute('UPDATE demo SET name=? WHERE id=?');\n");
    write('query.ts', "export const read = (db: { query(sql: string): unknown }) => db.query('SELECT id FROM demo');\n");
  }
  return root;
}

describe('TypeScript SQL execution audit', () => {
  test('flags rendered prepare/query calls, literal execute/query calls and assertion SQL', () => {
    const findings = audit(fixture(true));
    expect(findings.map(row => [row.path, row.kind])).toEqual([
      ['modules/demo/server/src/assertion.ts', 'literal'],
      ['modules/demo/server/src/builder-caller.ts', 'json-renderer'],
      ['modules/demo/server/src/caller.ts', 'json-renderer'],
      ['modules/demo/server/src/execute.ts', 'literal'],
      ['modules/demo/server/src/literal.ts', 'literal'],
      ['modules/demo/server/src/query.ts', 'literal'],
    ]);
    expect(findings[0].line).toBe(1);
  });

  test('comments and unrelated JSON imports do not become execution findings', () => {
    const root = fixture();
    writeFileSync(join(root, 'modules/demo/server/src/caller.ts'), "import { head } from './renderer';\n// db.prepare(head())\nexport const label = 'SELECT id FROM demo';\n");
    writeFileSync(join(root, 'modules/demo/server/src/literal.ts'), "import config from './config.json';\nexport const value = config.label;\n");
    writeFileSync(join(root, 'modules/demo/server/src/config.json'), JSON.stringify({ label: 'SELECT id FROM demo' }));
    writeFileSync(join(root, 'modules/demo/server/src/mixed.ts'), "import contract from './contract.json';\nexport const label = 'demo';\n");
    writeFileSync(join(root, 'modules/demo/server/src/mixed-caller.ts'), "import { label } from './mixed';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(label);\n");
    expect(audit(root)).toEqual([]);
  });

  test('resolves @erpx owner aliases for imports, named re-exports and star re-exports', () => {
    const root = fixture();
    const src = join(root, 'modules/demo/server/src');
    writeFileSync(join(src, 'alias-caller.ts'), "import { head } from '@erpx/demo-server/renderer';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(head());\n");
    writeFileSync(join(src, 'public.ts'), "export { head } from '@erpx/demo-server/renderer';\n");
    writeFileSync(join(src, 'public-caller.ts'), "import { head } from '@erpx/demo-server/public';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(head());\n");
    writeFileSync(join(src, 'star.ts'), "export * from '@erpx/demo-server/renderer';\n");
    writeFileSync(join(src, 'star-caller.ts'), "import { head } from '@erpx/demo-server/star';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(head());\n");
    writeFileSync(join(src, 'clean.ts'), "export const label = 'demo';\n");
    writeFileSync(join(src, 'clean-caller.ts'), "import { label } from '@erpx/demo-server/clean';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(label);\n");
    expect(audit(root).map(row => [row.path.split('/').pop(), row.kind])).toEqual([
      ['alias-caller.ts', 'json-renderer'],
      ['caller.ts', 'json-renderer'],
      ['literal.ts', 'literal'],
      ['public-caller.ts', 'json-renderer'],
      ['star-caller.ts', 'json-renderer'],
    ]);
  });

  test('flags native plan/value SQL and destructured renderer bindings, but not name collisions inside strings', () => {
    const root = fixture();
    const src = join(root, 'modules/demo/server/src');
    writeFileSync(join(src, 'plan.ts'), "export const read = (db: { prepare(sql: string): unknown }, plan: { sql: string }) => db.prepare(plan.sql);\n");
    writeFileSync(join(src, 'value.ts'), "export const read = (db: { query(sql: string): unknown }, sql: string) => db.query(sql);\n");
    writeFileSync(join(src, 'assertion-value.ts'), "export const guard = (db: unknown, key: string, step: string, sql: string) => assertion(db, key, step, sql);\n");
    writeFileSync(join(src, 'destructured.ts'), "import cfg from './contract.json';\nexport const read = (db: { prepare(sql: string): unknown }) => { const { head: q } = cfg; return db.prepare(q); };\n");
    writeFileSync(join(src, 'collision.ts'), "import { head } from './renderer';\nconst label = 'head is not SQL';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(label);\n");
    expect(audit(root).map(row => [row.path.split('/').pop(), row.kind])).toEqual([
      ['assertion-value.ts', 'sql-value'],
      ['caller.ts', 'json-renderer'],
      ['destructured.ts', 'json-renderer'],
      ['literal.ts', 'literal'],
      ['plan.ts', 'sql-value'],
      ['value.ts', 'sql-value'],
    ]);
  });

  test('flags bare platform one/all/run(db, sql) helpers but not local one/all/run closures', () => {
    const root = fixture();
    const src = join(root, 'modules/demo/server/src');
    writeFileSync(join(src, 'builder.ts'), "export const head = `SELECT id FROM demo WHERE id=?`;\n");
    writeFileSync(join(src, 'bare.ts'), "import { one, all, run } from '@erpx/platform-runtime-server/public/runtime/sql';\nexport const read = (db: unknown) => one(db, 'SELECT id FROM demo');\nexport const list = (db: unknown) => all(db, `SELECT id FROM demo WHERE id=?`);\nexport const write = (db: unknown) => run(db, 'UPDATE demo SET name=?');\n");
    writeFileSync(join(src, 'bare-renderer.ts'), "import { one } from '@erpx/platform-runtime-server/public/runtime/sql';\nimport { head } from './builder';\nexport const read = (db: unknown) => one(db, head);\n");
    writeFileSync(join(src, 'namespace.ts'), "import * as runtimeSql from '@erpx/platform-runtime-server/public/runtime/sql';\nexport const read = (db: unknown) => runtimeSql.one(db, 'SELECT id FROM demo');\n");
    writeFileSync(join(src, 'local.ts'), "const run = (db: unknown) => db;\nconst one = (db: unknown, sql: string) => sql;\nexport const local = (db: unknown) => run(db);\nexport const other = (db: unknown) => one(db, 'SELECT id FROM demo');\n");
    expect(audit(root).map(row => [row.path.split('/').pop(), row.kind])).toEqual([
      ['bare-renderer.ts', 'json-renderer'],
      ['bare.ts', 'literal'],
      ['bare.ts', 'literal'],
      ['bare.ts', 'literal'],
      ['caller.ts', 'json-renderer'],
      ['literal.ts', 'literal'],
      ['namespace.ts', 'literal'],
    ]);
  });

  test('flags char-code SQL heads, interpolated UPDATE targets, loop-carried and planned query values', () => {
    const root = fixture();
    const src = join(root, 'modules/demo/server/src');
    writeFileSync(join(src, 'head.ts'), "const HEAD = String.fromCharCode(83, 69, 76, 69, 67, 84) + ' ';\nexport const probe = (where: string) => `${HEAD}1 FROM demo WHERE ${where}`;\n");
    writeFileSync(join(src, 'head-caller.ts'), "import { probe } from './head';\nexport const read = (db: { prepare(sql: string): unknown }) => db.prepare(probe('id=?'));\n");
    writeFileSync(join(src, 'update.ts'), "export const bump = (db: { prepare(sql: string): unknown }, table: string) => db.prepare(`UPDATE ${table} SET version=version+1 WHERE id=?`);\n");
    writeFileSync(join(src, 'loop.ts'), "export const reads = (db: { prepare(sql: string): unknown }) => { const checks = [{ query: 'SELECT count(*) n FROM demo' }]; const out = []; for (const check of checks) { out.push(db.prepare(check.query!)); } return out; };\n");
    writeFileSync(join(src, 'planned.ts'), "export const read = (db: { prepare(sql: string): unknown }, plan: { query: string }) => db.prepare(plan.query);\n");
    writeFileSync(join(src, 'assertion-query.ts'), "export const guard = (db: unknown, key: string, step: string, query: string) => assertion(db, key, step, query);\n");
    expect(audit(root).map(row => [row.path.split('/').pop(), row.kind])).toEqual([
      ['assertion-query.ts', 'sql-value'],
      ['caller.ts', 'json-renderer'],
      ['head-caller.ts', 'json-renderer'],
      ['literal.ts', 'literal'],
      ['loop.ts', 'sql-value'],
      ['planned.ts', 'sql-value'],
      ['update.ts', 'literal'],
    ]);
  });
});
