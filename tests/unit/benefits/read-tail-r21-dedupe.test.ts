import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// benefitAttachmentSourceSelect retired: attachment source reads are owned
// by the native RD_ATTACHMENT_*_SOURCE kinds (native_owner_read_sql.rs)
// via nativeBenefitReadFirst in attachment-purchases.ts; no TS SQL remains.
describe('Benefits read-tail r21 retired attachment source projection', () => {
  test('generator is absent from both former owner and caller', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    const purchases = src('attachment-purchases.ts');
    expect(purchases).not.toContain('SELECT r.company_id,NULL::text branch_id');
    expect(purchases).not.toContain('SELECT r.company_id,e.branch_id,e.department_id');
    expect(purchases.match(/benefitAttachmentSourceSelect\(/g) ?? []).toHaveLength(0);
  });

  test('the retired generator family adds no write or lock statement', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'benefits-read-sql.ts'))).toBe(false);
    for (const name of ['attachment-purchases.ts']) {
      expect(src(name), name).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });
});

describe('Benefits read-tail r21 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r21 BEFORE=43 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(43);
  });
});
