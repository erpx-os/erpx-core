import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');

// The TS source-row head is deleted: both gates execute in the Rust registry
// successors (`talent_rd_product_hire_entry` bind 7,
// `talent_rd_product_candidate_privacy` bind 16), pinned below.

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

describe('Talent read-tail r42 source-row select head family', () => {
  test('both product-entry gates are retired to the native registry kinds', () => {
    const callsite = src('product-entry.ts');
    // Both former inline `database.prepare` literals now plan owner-side and
    // execute directly on the caller unit; the TS keeps only the exact
    // positional binds (hire 7, candidate privacy 2 + 4 permissions x 3 + 2
    // assignment = 16).
    expect(callsite).toContain('executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_hire_entry",[scope.companyId,id,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.assignmentVersion]))');
    expect(callsite).toContain('executeNativeFirst(database,await nativeTalentPlan("talent_rd_product_candidate_privacy",[scope.companyId,id,...permissions.flatMap(()=>[scope.assignmentId,scope.userId,scope.role]),scope.assignmentId,scope.assignmentVersion]))');
    expect(callsite).not.toContain('database.prepare(');

    // The Rust successors keep the former read gates: same source-row heads,
    // people.manage for hire, the four privacy permissions for candidates,
    // and bind counts matching the TS call sites above (7 and 16).
    const rust = src('native_talent_read_sql.rs');
    expect(rust).toContain('SELECT h.id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id AND o.company_id=h.company_id');
    expect(rust).toContain('JOIN talent_candidates c ON c.id=h.candidate_id AND c.id=a.candidate_id AND c.company_id=h.company_id');
    expect(rust).toContain("iam_role_allows(g.role,g.company_id,'people.manage')");
    expect(rust).toContain('sql: SQL_RD_PRODUCT_HIRE_ENTRY, bind_count: 7');
    expect(rust).toContain('SELECT c.id FROM talent_candidates c CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) candidate_privacy_entry');
    for (const permission of ['legal.hold', 'legal.hold.release', 'legal.destroy', 'people.manage'])
      expect(rust).toContain(`iam_role_allows(g.role,g.company_id,'${permission}')`);
    expect(rust).toContain('sql: SQL_RD_PRODUCT_CANDIDATE_PRIVACY, bind_count: 16');
    readOnly('SELECT h.id FROM talent_hire_handoffs h');
    readOnly('SELECT c.id FROM talent_candidates c');
  });

  test('TS source-row head deleted, both call sites routed to the native registry, no inline source-row literal remains', () => {
    expect(existsSync(resolve(adapters, 'talent-read-tail-r42-sources.ts'))).toBe(false);

    const callsite = src('product-entry.ts');
    expect(callsite.match(/selectSourceRow\(/g) ?? []).toHaveLength(0);
    expect(callsite.match(/talent-read-tail-r42-sources/g) ?? []).toHaveLength(0);
    expect(callsite.match(/\bSELECT (h|c)\.id FROM\b/g) ?? []).toHaveLength(0);
    expect(callsite.match(/executeNativeFirst\(database,await nativeTalentPlan\("talent_rd_product_(hire_entry|candidate_privacy)"/g) ?? []).toHaveLength(2);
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
    expect(src('native_talent_read_sql.rs')).toContain("'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment");
  });

  test('duplicate domain path-parser barrel retired from public/product-entry; rules and domain paths stay live', () => {
    const barrel = readFileSync(resolve(__dirname, '../../../modules/talent/server/src/public/product-entry.ts'), 'utf8');
    expect(barrel).not.toMatch(/\btalentHireSourceEntry\b/);
    expect(barrel).not.toMatch(/\btalentCandidatePrivacySourceEntry\b/);
    expect(barrel).toContain('talentHireProductSourceEntry');
    expect(barrel).toContain('talentCandidatePrivacyProductSourceEntry');
    expect(barrel).not.toContain('beginTalentProductSourceRead');
    expect(barrel).toContain('TalentProductPresentationOptions');
    const rules = readFileSync(resolve(__dirname, '../../../modules/talent/server/src/public/rules/product-entry.ts'), 'utf8');
    expect(rules).toMatch(/\btalentHireSourceEntry\b/);
    expect(rules).toMatch(/\btalentCandidatePrivacySourceEntry\b/);
    const domain = readFileSync(resolve(__dirname, '../../../modules/talent/server/src/domain/product-entry.ts'), 'utf8');
    expect(domain).toContain('export function talentHireSourceEntry');
    expect(domain).toContain('export function talentCandidatePrivacySourceEntry');
  });

  test('keeps the talent owner SELECT KPI at 0 (r37 head deleted; r41 inlined; r42/r36/r27 TS heads deleted)', () => {
    const files: string[] = [];
    const walk = (d: string) => {
      for (const e of readdirSync(d, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(d, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(resolve(__dirname, '../../../modules/talent/server/src'));
    for (const re of [/SELECT/g, /\bSELECT\b/g]) {
      let count = 0;
      for (const f of files) count += (readFileSync(f, 'utf8').match(re) ?? []).length;
      expect(count).toBe(0);
      expect(count).toBeLessThan(13);
    }
  });
});
