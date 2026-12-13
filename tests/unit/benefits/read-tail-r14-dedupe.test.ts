import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { benefitAttachmentPeopleSources as people } from '@erpx/people-payroll-server/public/benefits-owner-facts';
import { benefitSourceProbe } from '../../../modules/benefits/server/src/adapters/benefits-read-sql';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/record-purchases.ts'), 'utf8');

// Pre-dedupe literals, copied from HEAD, used only as the byte-identity oracle.
const activeEngagementScope = `EXISTS(SELECT 1 FROM (${people.engagements}) e WHERE e.person_id=p.id AND e.company_id=p.company_id AND e.status='active')`;
const arm = (kind: string) => {
  const old = {
    plan: `SELECT r.id,r.company_id,'plan' kind,NULL::text person_user_id,TRUE current_person FROM benefit_plans r`,
    window: `SELECT r.id,r.company_id,'window',NULL::text,TRUE FROM benefit_enrollment_windows r`,
    dependent: `SELECT r.id,r.company_id,'dependent',p.user_id,p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope} FROM benefit_dependents r JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`,
    election: `SELECT r.id,r.company_id,'election',p.user_id,p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope} FROM benefit_elections r JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`,
  } as const;
  return old[kind as keyof typeof old];
};
const preDedupeSql = [arm('plan'), arm('window'), arm('dependent'), arm('election')].join('\n UNION ALL ');

// nativeSourceArm/nativeSourcesProbe are owner-local (no external consumers);
// the generator template lines and the four caller lines below are their byte
// pin, and the kept live benefitSourceProbe renders the probe wrapper over the
// pre-dedupe UNION oracle.
const callerLine = {
  plan: "nativeSourceArm('plan','benefit_plans',true)",
  window: "nativeSourceArm('window','benefit_enrollment_windows')",
  dependent: "nativeSourceArm('dependent','benefit_dependents',false,true)",
  election: "nativeSourceArm('election','benefit_elections',false,true,' JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id')",
} as const;

const rust = readFileSync(resolve(srcRoot, 'adapters/native_owner_read_sql.rs'), 'utf8');

// r33: the TS generator family retired from record-purchases.ts to the native
// Rust kinds (probe + scope fragments). The pre-dedupe UNION oracle above now
// pins the Rust registry text; fragment-level byte parity is proven in the
// r33 oracle suite.
describe('Benefits read-tail r14 nativeSources probe family', () => {
  test.each([
    ['plan', 'benefit_plans', true, false, ''],
    ['window', 'benefit_enrollment_windows', false, false, ''],
    ['dependent', 'benefit_dependents', false, true, ''],
    ['election', 'benefit_elections', false, true, ' JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id'],
  ] as const)('%s arm stays byte-identical in the native registry', (kind, _table, _first, _person, _join) => {
    expect(rust).toContain(arm(kind));
    expect(src).not.toContain(callerLine[kind as keyof typeof callerLine]);
    expect(arm(kind)).toContain('SELECT ');
    expect(arm(kind)).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the TS generator family is retired from record-purchases', () => {
    expect(src).not.toContain('const activeEngagementScope=');
    expect(src).not.toContain('const nativeSourceArm=');
    expect(src).not.toContain('const nativeSourcesProbe=');
    expect(src).not.toContain('benefitSourceProbe(');
    expect(src).not.toMatch(/SELECT r\.id,r\.company_id,'(plan|window|dependent|election)'/);
  });

  test('the full nativeSources UNION lives byte-identical in the native probe kind', () => {
    expect(rust).toContain(`SELECT 1 FROM (${preDedupeSql}) benefit_actual WHERE id=?`);
    for (const alias of ['benefit_actual', 'benefit_source']) {
      expect(benefitSourceProbe(preDedupeSql, alias)).toBe(`SELECT 1 FROM (${preDedupeSql}) ${alias}`);
      expect(benefitSourceProbe(preDedupeSql, alias)).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    expect(benefitSourceProbe(preDedupeSql, 'benefit_actual')).toContain('SELECT ');
  });

  test('the adapter adds no write or lock statement', () => {
    expect(src).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });
});

describe('Benefits read-tail r14 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r14 BEFORE=54 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(54);
  });
});
