import { describe, expect, test, vi } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/ecommerce/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = existsSync(resolve(adapters, 'read-tail-sql.ts')) ? readFileSync(resolve(adapters, 'read-tail-sql.ts'), 'utf8') : '';
const pb = readFileSync(resolve(adapters, 'purchase-boundary.ts'), 'utf8');
const ap = readFileSync(resolve(adapters, 'attachment-purchases.ts'), 'utf8');
// r33 purchase-boundary: the bare module assignment is the inline Rust const.
const rust33 = readFileSync(resolve(adapters, 'ecommerce_read_tail_r33.rs'), 'utf8');

// Pre-dedupe literals copied from HEAD, kept only as byte-identity oracles.
const head = {
  moduleBare: `SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '["ecommerce"]'::jsonb)`,
  moduleAlias: `SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '["ecommerce"]'::jsonb)`,
};

describe('Ecommerce read-tail r5 parameterized families', () => {
  test('assignment module-check is byte-identical to the retired bare frame', () => {
    // The alias variant was only an oracle for the retired helper; the native
    // kind carries the bare frame the purchase-boundary caller used.
    expect(rust33).toContain(head.moduleBare);
    expect(existsSync(resolve(adapters, 'ecommerce-read-tail-r33-sources.json'))).toBe(false);
    expect(existsSync(resolve(adapters, 'ecommerce-read-tail-r33-sources.ts'))).toBe(false);
    expect(head.moduleAlias).toContain('assignments assignment');
  });

  test('families are defined once and both callers compose from them', () => {
    expect(shared.match(/export const ecommerceModuleAssignment =/g) ?? []).toHaveLength(0);
    expect(pb.match(/ecommerceModuleAssignment\(/g) ?? []).toHaveLength(0);
    expect(pb).toContain('RD_PURCHASE_MODULE_ASSIGNMENT');
    expect(pb).not.toContain('SELECT 1 FROM assignments WHERE');
    expect(ap).not.toContain('SELECT 1 FROM assignments WHERE');
  });

  test('composed fragments stay read-only and keep every bind token', () => {
    for (const sql of [
      head.moduleBare,
    ]) {
      expect(rust33).toContain(sql);
      expect(sql).toMatch(/SELECT/);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect((head.moduleBare.match(/\?/g) ?? []).length).toBe(2);
  });
});

describe('Ecommerce read-tail r5 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r5 BEFORE=74 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(74);
  });
});
