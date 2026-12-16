import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/attachment-read-sources.ts'), 'utf8');
const registry = readFileSync(resolve(srcRoot, 'adapters/native_owner_read_sql.rs'), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Pre-retirement literals, copied from HEAD, used only as the byte-identity
// oracle. The renderers and their callers are gone; the native Benefits owner
// registry now carries the exact election related-fact block.
const dependentJsonArray = "dependent.id IN (SELECT jsonb_array_elements_text(CASE WHEN record.dependent_ids_json IS JSON ARRAY THEN record.dependent_ids_json::jsonb ELSE '[]'::jsonb END))";
const old = {
  plan: "'plan',(SELECT to_jsonb(plan) FROM benefit_plans plan WHERE plan.id=record.plan_id AND plan.company_id=record.company_id)",
  window: "'window',(SELECT to_jsonb(enrollment) FROM benefit_enrollment_windows enrollment WHERE enrollment.id=record.window_id AND enrollment.company_id=record.company_id)",
  dependents: "'dependents',(SELECT jsonb_agg(to_jsonb(dependent) ORDER BY dependent.id) FROM benefit_dependents dependent WHERE dependent.company_id=record.company_id AND " + dependentJsonArray + ")",
  payroll: "'payroll',(SELECT jsonb_agg(to_jsonb(input) ORDER BY input.id) FROM benefit_payroll_inputs input WHERE input.company_id=record.company_id AND input.election_id=record.id)",
} as const;
const preRetirementRelated = `,
 ${old.plan},
 ${old.window},
 ${old.dependents},
 ${old.payroll}`;
const preRetirementElection = `SELECT record.person_id person_id,jsonb_build_object('record',to_jsonb(record)${preRetirementRelated})::text image FROM benefit_elections record WHERE record.id=? AND record.company_id=?`;

describe('Benefits read-tail r15 retired election related-fact family', () => {
  test('the native election image keeps the exact pre-retirement bytes', () => {
    expect(preRetirementElection).toContain('SELECT ');
    expect(preRetirementElection).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(sha(preRetirementElection)).toBe('497b79e96ad01702c91af7cee3c2142aa2947d4f5ebbddf69ba21683fa1859d4');
    expect(registry).toContain(preRetirementElection);
    expect(registry).toContain('benefits_rd_attachment_election_image');
  });

  test('the native point reads carry the same related heads', () => {
    for (const fact of Object.values(old)) expect(registry).toContain(fact);
    expect(registry).toContain(dependentJsonArray);
  });

  test('the adapter keeps no related-fact renderer or SQL', () => {
    expect(src).not.toContain('attachmentPointFact');
    expect(src).not.toContain('attachmentArrayFact');
    expect(src).not.toContain('attachmentFactSelect');
    expect(src).not.toContain("'plan',(SELECT to_jsonb(plan)");
    expect(src).not.toContain('jsonb_agg(to_jsonb(');
    expect(src).not.toMatch(/SELECT |INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('all three image reads delegate to owner-planned native kinds', () => {
    expect(src).toContain('nativeBenefitReadFirst<{person_id:string|null;image:string}>(images[type],[id,actor.companyId],database)');
    expect(src).toContain('benefits_rd_attachment_plan_image');
    expect(src).toContain('benefits_rd_attachment_dependent_image');
    expect(src).toContain('benefits_rd_attachment_election_image');
    expect(src).not.toContain('database.prepare');
  });
});

describe('Benefits read-tail r15 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r15 BEFORE=50 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(50);
  });
});
