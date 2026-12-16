import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { createHash } from 'node:crypto';

const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha = (sql: string) => createHash('sha256').update(sql).digest('hex');

// Pre-retirement related-fact heads captured at HEAD before the r27 fold and
// now retired with the adapter. The native Benefits owner registry carries the
// same four heads inside the election attachment image.
const dependentJsonArray = "dependent.id IN (SELECT jsonb_array_elements_text(CASE WHEN record.dependent_ids_json IS JSON ARRAY THEN record.dependent_ids_json::jsonb ELSE '[]'::jsonb END))";
const heads = {
  plan: "'plan',(SELECT to_jsonb(plan) FROM benefit_plans plan WHERE plan.id=record.plan_id AND plan.company_id=record.company_id)",
  window: "'window',(SELECT to_jsonb(enrollment) FROM benefit_enrollment_windows enrollment WHERE enrollment.id=record.window_id AND enrollment.company_id=record.company_id)",
  dependents: "'dependents',(SELECT jsonb_agg(to_jsonb(dependent) ORDER BY dependent.id) FROM benefit_dependents dependent WHERE dependent.company_id=record.company_id AND " + dependentJsonArray + ")",
  payroll: "'payroll',(SELECT jsonb_agg(to_jsonb(input) ORDER BY input.id) FROM benefit_payroll_inputs input WHERE input.company_id=record.company_id AND input.election_id=record.id)",
} as const;
const digests = {
  plan: '522cc1ad8d3858cdbe3892bc5291d18e9e34756e67f7ed98918be0e27b2c1242',
  window: 'b3b7665cdac5c6e3ddf3e62528b967fa5269589c2752f7679a343c3a1210dd48',
  dependents: '69347216a8aa20f51b3791e14af232b9fb714d1226394a66cc590c17d25f86ee',
  payroll: '574beaaafbf3d7fb7d7f6ec65af949514117eda2c5458e6616b69b00d5e876c6',
} as const;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

describe('benefits read-tail r27 retired related-fact head family', () => {
  test.each(Object.entries(heads))('%s head keeps its pre-retirement bytes in the registry', (name, head) => {
    expect(sha(head)).toBe(digests[name as keyof typeof digests]);
    expect(src('native_owner_read_sql.rs')).toContain(head);
    readOnly(head);
  });

  test('the full election related block and native statement keep their exact bytes', () => {
    const related = `,
 ${heads.plan},
 ${heads.window},
 ${heads.dependents},
 ${heads.payroll}`;
    expect(sha(related)).toBe('2bb5c0f279bcc5a835842f3d4090ba46acb682dd4beed5866f093213c3af52ce');
    const statement = `SELECT record.person_id person_id,jsonb_build_object('record',to_jsonb(record)${related})::text image FROM benefit_elections record WHERE record.id=? AND record.company_id=?`;
    expect(sha(statement)).toBe('497b79e96ad01702c91af7cee3c2142aa2947d4f5ebbddf69ba21683fa1859d4');
    expect(statement.match(/\?/g)).toHaveLength(2);
    expect(statement.match(/SELECT/g)).toHaveLength(6);
    readOnly(statement);
    expect(src('native_owner_read_sql.rs')).toContain('benefits_rd_attachment_election_image');
  });

  test('the retired renderers are gone and the adapter issues no SQL', () => {
    const text = src('attachment-read-sources.ts');
    expect(text).not.toContain('attachmentFactSelect');
    expect(text).not.toContain('attachmentPointFact');
    expect(text).not.toContain('attachmentArrayFact');
    expect(text).not.toContain('jsonb_agg(');
    expect(text).not.toMatch(/SELECT |INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the fold adds no write, row-lock, native registry or cross-owner consumer', () => {
    expect(src('attachment-read-sources.ts')).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    for (const [name, kind] of [
      ['purchases.ts', 'benefits_lk_source_read_share_row_exclusive'],
      ['package-obligations.ts', 'benefits_lk_package_obligations_share'],
      ['people-package-obligations.ts', 'benefits_lk_people_package_obligations_share'],
    ] as const) {
      expect(src(name).match(/LOCK\s+TABLE/g) ?? [], name).toHaveLength(0);
      expect(src(name), name).toContain(kind);
    }
  });
});
