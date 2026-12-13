import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { assignmentsProjectionSql, assignmentsProjectionSourceSql } from '../../../modules/identity-access/server/src/adapters/read-tail-family-r48';
import { commercialOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/commercial-owner-projection-sources';
import { finalRootOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/final-root-owner-projection-sources';
import { hospitalityOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/hospitality-owner-projection-sources';
import { peoplePayrollFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/people-payroll-final-owner-projections';
import { platformOwnerProjectionSources } from '../../../modules/identity-access/server/src/adapters/platform-owner-projection-sources';
import { workflowFinalOwnerProjections } from '../../../modules/identity-access/server/src/adapters/workflow-final-owner-projections';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');

// Verbatim pre-r48 literals. Each rendered value must stay byte-identical.
const BARE = 'SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments';
const sub = (keyword: 'FROM' | 'JOIN', alias: string) => `${keyword} (${BARE}) ${alias}`;

const FAMILY_FILES = [
  'adapters/people-payroll-final-owner-projections.ts',
  'adapters/platform-owner-projection-sources.ts',
  'adapters/workflow-final-owner-projections.ts',
  'adapters/commercial-owner-projection-sources.ts',
  'adapters/final-root-owner-projection-sources.ts',
  'adapters/hospitality-owner-projection-sources.ts',
] as const;

describe('Identity access read-tail r48 assignments projection family', () => {
  test('renders byte-identical bare and subquery fragments', () => {
    expect(assignmentsProjectionSql).toBe(BARE);
    expect(assignmentsProjectionSourceSql('FROM', 'a')).toBe(sub('FROM', 'a'));
    expect(assignmentsProjectionSourceSql('JOIN', 'a')).toBe(sub('JOIN', 'a'));
    expect(platformOwnerProjectionSources.assignments).toBe(BARE);
    expect(commercialOwnerProjectionSources.assignments).toBe(BARE);
    expect(finalRootOwnerProjectionSources.assignments).toBe(BARE);
    expect(hospitalityOwnerProjectionSources.assignments).toBe(BARE);
    const pp = peoplePayrollFinalOwnerProjections();
    expect(pp.executive_report_sources_assignments_a_from).toBe(sub('FROM', 'a'));
    expect(pp.executive_report_sources_assignments_r_from).toBe(sub('FROM', 'r'));
    expect(pp.executive_report_sources_assignments_from).toBe(sub('FROM', 'assignments'));
    expect(pp.executive_report_sources_assignments_a_join).toBe(sub('JOIN', 'a'));
    const wf = workflowFinalOwnerProjections();
    expect(wf.approval_participant_projection_assignments_aa_from).toBe(sub('FROM', 'aa'));
    expect(wf.work_role_audit_assignments_from).toBe(sub('FROM', 'assignments'));
  });

  test('the six family files hold no projection literal; the helper owns the single token', () => {
    for (const rel of FAMILY_FILES) expect(read(rel), rel).not.toContain(BARE);
    const helper = read('adapters/read-tail-family-r48.ts');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(1);
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    let tokens = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) tokens += (readFileSync(p, 'utf8').match(/SELECT "id","user_id","role","modules_json"/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(tokens).toBe(1);
  });

  test('the native registry pins the same inner projection byte-identically', () => {
    expect(read('adapters/control_read_plan.rs')).toContain(`(${BARE}) a`);
  });

  test('retirement:ts-statements stays strictly below the r48 BEFORE=47 and r16 BEFORE=534 baselines', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) {
          total += (readFileSync(p, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(47);
    expect(total).toBeLessThan(534);
  });
});
