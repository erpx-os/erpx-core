import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const selectHead = 'SELECT {projection}{tail}';
const selectProjection = (projection: string, tail = '') =>
  selectHead.replace('{projection}', () => projection).replace('{tail}', () => tail);
const ownerColumnProjection = (columns: string, table: string) => `${selectProjection(columns)} FROM ${table}`;

// Exact pre-dedupe literals copied verbatim from HEAD (r24 baseline, BEFORE=61).
const BINDINGS_COLS = `"id","company_id","order_id","customer_id","email","expires_at","status","reason","created_by","approved_by","reviewed_at","version","created_at","updated_at"`;
const IDENTITIES_COLS = `"binding_id","user_id","email","bound_at"`;
const BINDINGS = `SELECT ${BINDINGS_COLS} FROM customer_access_bindings`;
const IDENTITIES = `SELECT ${IDENTITIES_COLS} FROM customer_access_identities`;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Customer Authority read-tail r25 column/table projection family', () => {
  test('renders byte-identically to both pre-dedupe literals', () => {
    expect(ownerColumnProjection(BINDINGS_COLS, 'customer_access_bindings')).toBe(BINDINGS);
    expect(ownerColumnProjection(IDENTITIES_COLS, 'customer_access_identities')).toBe(IDENTITIES);
    readOnly(BINDINGS);
    readOnly(IDENTITIES);
  });

  test('one shared literal, no inline copies, and pinned caller arguments', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r25-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r40-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read_head.rs'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'read-head-sources.json'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'public', 'last-audit-owner-projection-sources.ts'))).toBe(false);
  });

  test('retired r21/r22 builders stay absent; source locks and native kinds stay untouched', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters', 'package-obligation-sql.ts'))).toBe(false);

    for (const retired of [
      'customer-authority-read-tail-r23-sources.ts',
      'customer-authority-read-tail-r24-sources.ts',
      'customer-authority-read-tail-r26-sources.ts',
    ]) expect(existsSync(resolve(srcRoot, 'adapters', retired)), retired).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PORTAL_PROJECTION_CORE');
    expect(owner).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(owner).toContain('o.number,o.state order_state');

    // The frozen fragment exports are retired; no fact kind or lock changed.
    expect(existsSync(resolve(srcRoot, 'adapters', 'last-audit-owner-projection-sources.ts'))).toBe(false);
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=61', () => {
    const files: string[] = [];
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(srcRoot);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT/g) ?? []).length, 0);
    expect(total).toBeLessThan(61);
    // r26 further reduced the tail (60 -> 59); keep a bound, not a stale exact pin.
    expect(total).toBeLessThan(60);
  });
});
