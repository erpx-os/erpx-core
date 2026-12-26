import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// The r27 EXISTS prefix head is deleted (its sole caller was the dead
// exported settlement sources); the r43 witness head itself is deleted.

// Exact pre-r43 emitted witness (BEFORE=12). Captured from the former inline
// attachment-read-source literal; the sole former call site now plans the
// byte-exact witness in the native registry
// (`talent_rd_attachment_read_offer`, bind 2: [id, companyId]).
const GOLDEN = 'EXISTS(SELECT 1 FROM talent_offers selected JOIN talent_applications a ON a.id=selected.application_id AND a.company_id=selected.company_id WHERE selected.id=? AND selected.company_id=c.company_id AND a.candidate_id=c.id)';
const LENGTH = 221;
const DIGEST = 'cda9e3291d5fbe1c6ff94287a9ca1113692fc6063eb331b6e88e760574de7731';

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Talent read-tail r43 EXISTS source-witness head family', () => {
  test('the native registry witness is byte-identical to the former TS emission', () => {
    expect(GOLDEN.length).toBe(LENGTH);
    expect(sha(GOLDEN)).toBe(DIGEST);
    readOnly(GOLDEN);
    expect(src('native_talent_read_sql.rs')).toContain(GOLDEN);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r27-sources.ts'))).toBe(false);
  });

  test('TS witness head deleted, call site retired to the native registry, no inline witness remains', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r43-sources.ts'))).toBe(false);

    // The former single call site (attachment-read-sources.ts) now plans the
    // byte-exact witness in the native registry instead of rendering it in TS.
    const callsite = src('attachment-read-sources.ts');
    expect(callsite.match(/existsSourceWitness\(/g) ?? []).toHaveLength(0);
    expect(callsite.match(/talent-read-tail-r43-sources/g) ?? []).toHaveLength(0);
    expect(callsite.match(/EXISTS\(SELECT 1 FROM talent_offers/g) ?? []).toHaveLength(0);
    expect(callsite).toContain("'talent_rd_attachment_read_offer'");
    expect(src('native_talent_read_sql.rs')).toContain(GOLDEN);
    expect(src('native_talent_read_sql.rs')).toContain('kind: RD_ATTACHMENT_READ_OFFER, sql: SQL_RD_ATTACHMENT_READ_OFFER, bind_count: 2');
    // The sibling branch and its binds stay local.
    expect(callsite).toContain("target==='talent_candidate'?'talent_rd_attachment_read_candidate':'talent_rd_attachment_read_offer'");
    expect(callsite).toContain('executeNativeFirst<{image:string}>(database,await nativeTalentPlan(kind,[id,companyId]))');
  });

  test('locks, native reads, prior families and cross-owner literals stay untouched', () => {
    expect(src('attachment-purchases.ts')).toContain('talent_rd_assignment_share_lock');
    expect(src('attachment-read-sources.ts')).toContain('talent_rd_attachment_source_locks');
    expect(readFileSync(resolve(__dirname, '../../../modules/people-payroll/server/src/adapters/people-handoffs.ts'), 'utf8')).toContain('talent_rd_consume_hire_candidate_lock');
    expect(src('native-talent-read.ts')).toContain('nativeTalentReadFirst');
    expect(existsSync(resolve(adapters, 'talent-read-tail-r27-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r36-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r37-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r41-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r42-sources.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'talent-read-tail-r43-sources.ts'))).toBe(false);
    expect(src('native_talent_read_sql.rs')).toContain("'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment");
    expect(src('product-entry.ts')).not.toContain('talent_rd_assignment_version');
  });

  test('keeps the talent owner SELECT KPI at 0 (r37 head deleted; r41 inlined; r36/r43/r27 TS heads deleted)', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    const contents = files.map((f) => readFileSync(f, 'utf8'));
    const matchCount = (re: RegExp) => contents.reduce((n, text) => n + (text.match(re) ?? []).length, 0);
    const splitCount = contents.reduce((n, text) => n + text.split('SELECT ').length - 1, 0);
    for (const count of [matchCount(/SELECT/g), matchCount(/\bSELECT\b/g), splitCount]) {
      expect(count).toBe(0);
      expect(count).toBeLessThan(12);
    }
  });
});
