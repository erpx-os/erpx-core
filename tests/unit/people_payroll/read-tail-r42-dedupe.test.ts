import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRd42FourColOwnerProjection,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r42-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

type Oracle = {
  file: string;
  call: string;
  literal: string;
  render?: (args: string[]) => string;
  binds: string;
};

// Each literal is copied verbatim from the pre-r42 inline call site. Bind arrays are unchanged.
const oracles: Oracle[] = [
  {
    file: 'executive-report-sources.ts',
    call: 'ppRd42ActivePersonPoint("legal_name","hr_people","company_id","user_id")',
    literal: "SELECT legal_name FROM hr_people WHERE company_id=? AND user_id=? AND status='active' AND merged_into_id IS NULL",
    binds: '.bind(companyId, recipientId)',
  },
  {
    file: 'beta-management-sources.ts',
    call: 'ppRd42FourColOwnerProjection("company_id,month,input_tokens,output_tokens","expense_ai_usage")',
    literal: 'SELECT company_id,month,input_tokens,output_tokens FROM expense_ai_usage',
    render: a => ppRd42FourColOwnerProjection(a[0], a[1]),
    binds: 'aiUsageSource:',
  },
  {
    file: 'people-purchases.ts',
    call: 'ppRd42FourColOwnerProjection("id,company_id,person_id,engagement_id","people_lifecycle_cases")',
    literal: 'SELECT id,company_id,person_id,engagement_id FROM people_lifecycle_cases',
    render: a => ppRd42FourColOwnerProjection(a[0], a[1]),
    binds: '.bind(target.id)',
  },
];

// people-payroll.ts moved both id/version literal guards onto native guard-plan kinds.
const migrated: Array<[string, string, string, string, string]> = [
  ['people-payroll.ts', 'ppRd42IdVersionLiteralGuard("hr_engagements","currency")', 'EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND version=? AND currency=?)', 'pp_guard_engagement_version_currency', '[engagementId, version, currency]'],
  ['people-payroll.ts', 'ppRd42IdVersionLiteralGuard("hr_compensation_revisions","status")', 'EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status=?)', 'pp_guard_compensation_revision_version', '[compensationId, expectedVersion, value2]'],
];

const argsOf = (call: string) => JSON.parse('[' + call.slice(call.indexOf('(') + 1, -1) + ']') as string[];

describe('People Payroll read-tail r42 three-family dedupe', () => {
  test('the shared builders own byte-identical, read-only literals', () => {
    expect(ppRd42FourColOwnerProjection('a,b,c,d', 't')).toBe('SELECT a,b,c,d FROM t');
    for (const o of oracles) {
      if (o.render) expect(o.render(argsOf(o.call)), o.file + ' ' + o.call).toBe(o.literal);
      else expect(src('native_read_sql.rs'), o.file + ' ' + o.call).toContain(JSON.stringify(o.literal));
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(3);
  });

  test('each caller uses its builder, keeps no inline copy and keeps its binds', () => {
    const shared = src('pp-read-tail-r42-sources.ts');
    expect((shared.match(/export const ppRd42/g) ?? []).length).toBe(1);
    for (const o of oracles) {
      const text = src(o.file);
      if (o.file === 'beta-management-sources.ts') {
        expect(text, o.file + ' builder call').toContain(o.call);
        expect(text, o.file + ' binds unchanged').toContain(o.binds);
      } else {
        expect(text, o.file + ' builder call removed').not.toContain(o.call);
      }
      expect(text, o.file + ' inline copy removed').not.toContain(o.literal);
    }
    expect(uses('executive-report-sources.ts', 'ppRd42ActivePersonPoint')).toBe(0);
    expect(uses('organization-authority-people.ts', 'ppRd42ActivePersonPoint')).toBe(0);
    expect(uses('beta-management-sources.ts', 'ppRd42FourColOwnerProjection')).toBe(1);
    expect(uses('people-purchases.ts', 'ppRd42FourColOwnerProjection')).toBe(0);
    expect(uses('people-payroll.ts', 'ppRd42IdVersionLiteralGuard')).toBe(0);
  });

  test('the migrated guards name native guard-plan kinds instead of the builder', () => {
    // native_guard_sql.rs owns each retired literal; callers name the kind and keep the binds.
    const guards = src('native_guard_sql.rs');
    for (const [file, call, literal, kind, binds] of migrated) {
      const text = src(file);
      expect(text, file + ' builder call removed').not.toContain(call);
      expect(text, file + ' inline copy removed').not.toContain(literal);
      expect(guards).toContain(`condition: "${literal}"`);
      expect(text, file + ' native guard kind').toContain(`nativePpGuard("${kind}"`);
      expect(text, file + ' binds unchanged').toContain(binds);
    }
    const text = src('people-payroll.ts');
    expect((text.match(/nativePpGuard\("pp_guard_engagement_version_currency"/g) ?? []).length).toBe(1);
    expect((text.match(/nativePpGuard\("pp_guard_compensation_revision_version"/g) ?? []).length).toBe(1);
  });

  test('the migrated selector read names a native read-plan kind instead of the builder', () => {
    const text = src('organization-authority-people.ts');
    expect(text).not.toContain('ppRd42ActivePersonPoint("user_id","hr_people","id","company_id")');
    expect(text).not.toContain("SELECT user_id FROM hr_people WHERE id=? AND company_id=? AND status='active' AND merged_into_id IS NULL");
    expect(text).toContain('people_payroll_rd_organization_authority_selector_person');
    expect(text).toContain('[personId,companyId]');
    expect(src('native_read_sql.rs')).toContain("SELECT user_id FROM hr_people WHERE id=? AND company_id=? AND status='active' AND merged_into_id IS NULL");
    expect(src('native-people-payroll-read.ts')).not.toContain("export const PEOPLE_PAYROLL_RD_ORGANIZATION_AUTHORITY_SELECTOR_PERSON = '");
  });

  test('locks, native kinds and r1-r41 builders stay untouched', () => {
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('payroll-purchases.ts')).not.toContain('FOR SHARE');
    expect(src('payroll-purchases.ts')).toContain('PP_LOCK_PAYROLL_BATCH_SHARE');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('organization-authority-people.ts')).toContain("nativePpStatement('pp_organization_self_ceo')");
    expect(src('pp-read-tail-r36-sources.ts')).not.toContain('ppRd36TwoPredTail');
    expect(src('pp-read-tail-r32-sources.ts')).toContain('export const ppRd32TwoColProjection');
    expect(src('pp-read-tail-r37-sources.ts')).not.toContain('ppRd37IdVersionInGuard');
    expect(src('pp-read-tail-r33-sources.ts')).toContain('export const ppRd33FourColByIdCompany');
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1306', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1306);
    expect(total).toBe(14);
  });
});
