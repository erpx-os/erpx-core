import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { benefitAttachmentPeopleSources as people } from '@erpx/people-payroll-server/public/benefits-owner-facts';
import { benefitSourceProbe } from '../../../modules/benefits/server/src/adapters/benefits-read-sql';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Pre-dedupe literal, copied byte-for-byte from HEAD. The attachment file-source
// probe and the native-source probe each rendered this exact wrapper over a
// different source expression; one owner-local builder now renders both.
const preDedupe = (source: string, alias: string) => `SELECT 1 FROM (${source}) ${alias}`;

const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('Benefits read-tail r23 parameterized source-probe family', () => {
  test('builder reproduces both pre-dedupe probe SELECTs byte-for-byte', () => {
    for (const source of ['(native.sources)', '(people.engagements)', 'benefit_file_source']) {
      for (const alias of ['benefit_file_source', 'benefit_actual', 'benefit_source']) {
        expect(benefitSourceProbe(source, alias)).toBe(preDedupe(source, alias));
        readOnly(preDedupe(source, alias));
      }
    }
  });

  test('r14 native-source probe keeps the same unchanged bytes (owner-local)', () => {
    // Guard against regressing the earlier r14 contract when it became a caller.
    // nativeSourceArm/nativeSourcesProbe are owner-local; the generator template
    // and caller lines in record-purchases.ts are their byte pin (see r14), and
    // the kept live benefitSourceProbe renders the probe wrapper over the oracle.
    const activeEngagementScope = `EXISTS(SELECT 1 FROM (${people.engagements}) e WHERE e.person_id=p.id AND e.company_id=p.company_id AND e.status='active')`;
    const nativeSources = [
      `SELECT r.id,r.company_id,'plan' kind,NULL::text person_user_id,TRUE current_person FROM benefit_plans r`,
      `SELECT r.id,r.company_id,'window',NULL::text,TRUE FROM benefit_enrollment_windows r`,
      `SELECT r.id,r.company_id,'dependent',p.user_id,p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope} FROM benefit_dependents r JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`,
      `SELECT r.id,r.company_id,'election',p.user_id,p.status='active' AND p.merged_into_id IS NULL AND ${activeEngagementScope} FROM benefit_elections r JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`,
    ].join('\n UNION ALL ');
    for (const alias of ['benefit_actual', 'benefit_source']) {
      expect(benefitSourceProbe(nativeSources, alias)).toBe(preDedupe(nativeSources, alias));
    }
    const record = src('record-purchases.ts');
    expect(record.match(/export const nativeSourceArm=/g) ?? []).toHaveLength(0);
    expect(record.match(/const nativeSourceArm=/g) ?? []).toHaveLength(1);
    expect(record.match(/export const nativeSourcesProbe=/g) ?? []).toHaveLength(0);
    expect(record.match(/const nativeSourcesProbe=/g) ?? []).toHaveLength(1);
    expect(record).toContain("return `SELECT r.id,r.company_id,'${kind}'${first?' kind':''},${user}${first?' person_user_id':''},${current}${first?' current_person':''} FROM ${table} r${join}${person?` JOIN (${people.people}) p ON p.id=r.person_id AND p.company_id=r.company_id`:''}`;");
    expect(record).toContain('const nativeSourcesProbe=(alias:string)=>benefitSourceProbe(nativeSources,alias);');
    for (const caller of [
      "nativeSourceArm('plan','benefit_plans',true)",
      "nativeSourceArm('window','benefit_enrollment_windows')",
      "nativeSourceArm('dependent','benefit_dependents',false,true)",
      "nativeSourceArm('election','benefit_elections',false,true,' JOIN benefit_plans plan ON plan.id=r.plan_id AND plan.company_id=r.company_id')",
    ]) expect(record).toContain(caller);
  });

  test('one builder definition; record consumer keeps two callers, attachment dispatch renders none', () => {
    expect(src('benefits-read-sql.ts').match(/benefitSourceProbe\s*=/g) ?? []).toHaveLength(1);
    const attach = src('attachment-purchases.ts');
    expect(attach).not.toContain('`SELECT 1 FROM (${source(type)}) benefit_file_source WHERE`');
    // Attachment policy dispatch consumes only native kind + binds (r33
    // retirement); the probe has no remaining caller in this adapter.
    expect(attach.match(/benefitSourceProbe\(/g) ?? []).toHaveLength(0);
    const record = src('record-purchases.ts');
    expect(record).not.toContain('`SELECT 1 FROM (${nativeSources}) ${alias}`');
    expect(record.match(/benefitSourceProbe\(/g) ?? []).toHaveLength(2);
  });

  test('the new family adds no write or lock statement', () => {
    expect(src('benefits-read-sql.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // Pre-existing source locks in the consumers are untouched.
    expect(src('attachment-purchases.ts').match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
    expect(src('record-purchases.ts').match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
  });
});

describe('Benefits read-tail r23 UNION fact-arm family', () => {
  // Pre-dedupe literals, copied byte-for-byte from HEAD, used only as the oracle.
  const preDedupe = {
    election: "UNION ALL SELECT 'election',e.id,e.version,e.status,to_jsonb(e),e.status NOT IN ('released','cancelled') OR",
    window: "UNION ALL SELECT 'window',w.id,w.version,w.status,to_jsonb(w),",
    dependent: "UNION ALL SELECT 'dependent',d.id,d.version,d.status,to_jsonb(d),d.status='pending'",
  } as const;

  test('generator reproduces all three pre-dedupe UNION arms byte-for-byte', () => {
    const registry = src('native_owner_read_sql.rs');
    for (const arm of Object.values(preDedupe)) expect(registry).toContain(arm);
    for (const sql of Object.values(preDedupe)) readOnly(sql);
  });

  test('one owner generator and three composed callers; no raw arm literals remain', () => {
    const sql = src('benefits-read-sql.ts');
    expect(sql.match(/export const benefitLearningFactArm\s*=/g) ?? []).toHaveLength(0);
    expect(sql.match(/const benefitLearningFactArm\s*=/g) ?? []).toHaveLength(0);
    expect(sql.match(/benefitLearningFactArm\(/g) ?? []).toHaveLength(0);
    for (const literal of Object.values(preDedupe)) expect(sql).not.toContain(literal);
    const people = src('people-package-obligations.ts');
    expect(people.match(/benefitElectionFactPrefix|benefitWindowFactPrefix|benefitDependentFactPrefix/g) ?? []).toHaveLength(0);
    expect(people.match(/benefits_rd_people_package_obligations/g) ?? []).toHaveLength(1);
  });

  test('the new family adds no write or lock statement', () => {
    expect(src('benefits-read-sql.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(src('package-obligations.ts').match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
    expect(src('people-package-obligations.ts').match(/LOCK\s+TABLE/g) ?? []).toHaveLength(0);
    expect(src('package-obligations.ts')).toContain('benefits_lk_package_obligations_share');
    expect(src('people-package-obligations.ts')).toContain('benefits_lk_people_package_obligations_share');
  });
});

describe('Benefits read-tail r23 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r23 BEFORE=40 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(40);
  });
});
