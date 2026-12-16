import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const tail = (() => { try { return read('organization-read-tail-sources.ts'); } catch { return ''; } })();
const front = read('front-company-facts.ts');
const pms = read('pms-command-facts.ts');



describe('Organization read-tail r36 active-node-by-kind family', () => {
  test('retired: activeNodeByIdCompanyKind TS helper is absent; native Rust owner keeps the branch read', () => {
    expect(existsSync(resolve(adapters, 'organization-column-alias-families-r36.ts'))).toBe(false);
    expect(tail).not.toContain('activeNodeByIdCompanyKind');
  });

  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
      'adapters/organization-column-alias-families-r34.ts',
      'adapters/organization-column-alias-families-r36.ts',
      'adapters/commercial-owner-projection-sources.ts',
      'public/commercial-owner-projection-sources.ts',
      'adapters/organization-column-alias-families-r37.ts',
      'adapters/organization-read-tail-sources-r40.ts',
      'adapters/organization-read-tail-sources-r41.ts',
      'adapters/organization-read-tail-sources-r43.ts',
      'adapters/organization-read-tail-sources-r44.ts',
      'adapters/organization-read-tail-sources-r45.ts',
      'adapters/organization-read-tail-sources-r48.ts',
      'adapters/organization-read-tail-sources-r49.ts',
      'adapters/organization-read-tail-sources-r50.ts',
      'adapters/organization-read-tail-sources-r51.ts',
      'adapters/organization-read-tail-sources-r55.ts',
      'adapters/organization-read-tail-sources-r56.ts',
      'adapters/organization-read-tail-sources-r57.ts',
      'adapters/organization-read-tail-sources-r59.ts',
      'adapters/organization-read-tail-sources-r60.ts',
      'adapters/organization-read-tail-sources-r61.ts',
      'adapters/organization-read-tail-sources-r62.ts',
      'adapters/organization-read-tail-sources-r63.ts',
      'adapters/inventory-executive-owner-projections.ts',
      'adapters/learning-talent-snapshot-sources.ts',
      'adapters/production-read-projections.ts',
      'adapters/collaboration-messaging-projections.ts',
      'public/inventory-executive-owner-projections.ts',
      'public/learning-talent-snapshot-sources.ts',
      'public/production-read-projections.ts',
      'public/collaboration-messaging-projections.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, gone))).toBe(false);
    }
    let nativeRs = '';
    const walkRs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkRs(path);
        else if (entry.name.endsWith('.rs')) nativeRs += readFileSync(path, 'utf8');
      }
    };
    walkRs(srcRoot);
    for (const kind of ['display_name', 'parent_id', 'company_id', 'branch_id', 'hierarchy_revision', 'org_lock_pms_branch_active']) expect(nativeRs).toContain(kind);
  });


  test('spaced JOIN clause and native-read-tail guarantees are retained', async () => {
    const spaced = await import('../../../modules/organization/server/src/adapters/organization-nodes-spaced-projections');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'c')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'n')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n');
    expect(spaced.ORG_NODES_SPACED_CLAUSE('JOIN', 'b')).toBe('JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b');
    expect(pms).toContain("'org_lock_pms_branch_active'");
    expect(tail).not.toContain('UPDATE ');
    expect(front).not.toContain('UPDATE ');
  });
});

describe('Organization read-tail r36 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r36 BEFORE=265 baseline', () => {
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(space).toBeLessThanOrEqual(264);
    expect(space).toBeLessThan(265);
  });
});
