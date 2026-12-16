import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';


const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const payroll = read('payroll-owner-facts.ts');
const directory = read('people-directory-facts.ts');

// Fixed value of platformOwnerProjectionSources.hr_engagements (the same source
// the call sites pass). Kept local so the helper stays free of server-only imports.
const HR_ENGAGEMENTS = 'SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements';

describe('Organization read-tail r30 active-level engagement guard family', () => {
  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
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
    for (const kind of ['org_read_']) expect(nativeRs).toContain(kind);
  });


  test('inline literals are gone and each guard runs the native People Payroll owner kind', () => {
    const inline = 'SELECT 1 FROM (${people_payrollPlatformSources.hr_engagements}) e LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id WHERE e.';
    expect(payroll).not.toContain(inline);
    expect(directory).not.toContain(inline);
    // r70 moved both guards into the People Payroll owner port: the call sites
    // no longer render the local r30 fragment, they plan the native guard kind.
    expect(payroll.split('activeLevelAbsent(').length - 1).toBe(0);
    expect(directory.split('activeLevelAbsent(').length - 1).toBe(0);
    expect(payroll).toContain('organizationActiveLevelEngagementGuard(key, engagementId)');
    expect(directory).toContain('organizationPersonActiveLevelGuard(commandId, personId)');
    expect(payroll).toContain("from '@erpx/people-payroll-server/public/organization-authority-people'");
    expect(directory).toContain("from '@erpx/people-payroll-server/public/organization-authority-people'");
    // The guard SQL lives in the owner Rust registry behind the published kinds.
    const owner = readFileSync(resolve(srcRoot, '../../../people-payroll/server/src/adapters/pp-read-tail-r70-org-native.ts'), 'utf8');
    expect(owner).toContain("PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT = 'pp_guard_org_active_level_engagement'");
    expect(owner).toContain("PP_GUARD_ORG_PERSON_ACTIVE_LEVEL = 'pp_guard_org_person_active_level'");
    expect(owner).toContain('nativePpGuard(PP_GUARD_ORG_ACTIVE_LEVEL_ENGAGEMENT');
    expect(owner).toContain('nativePpGuard(PP_GUARD_ORG_PERSON_ACTIVE_LEVEL');
  });
});

describe('Organization read-tail r30 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r30 BEFORE=282 baseline', () => {
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(space).toBeLessThanOrEqual(277);
    expect(space).toBeLessThan(282);
  });
});
