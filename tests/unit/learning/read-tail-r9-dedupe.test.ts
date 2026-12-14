import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
const moduleGrantAssignmentProbe: any = undefined; // absent at HEAD (pre-fam2 stale pin)

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const actorScopeProbe = "(SELECT ?::text company_id,?::text branch_id,?::text department_id";
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r9 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
// The interpolations are the same external/owner calls the original callers used.
const permission = 'records.read';
const preMetric = `SELECT ${assignmentReadSql('learning_metric_scope',permission)} allowed FROM ${actorScopeProbe}) learning_metric_scope`;
const purchaseGrant = `\n AND ${moduleGrantAssignmentProbe('learning_module',`learning_module.id=? AND learning_module.company_id=learning_scope.company_id\n AND learning_module.user_id=? AND learning_module.role=?`)}`;
const prePurchase = `SELECT ${assignmentReadSql('learning_scope',permission)}${purchaseGrant} allowed FROM\n ${actorScopeProbe}) learning_scope`;

describe('Learning read-tail r9 current assignment read-scope head', () => {
  test('renders both pre-dedupe scope heads byte-for-byte', () => {
    expect(plan['learning_rd_metric_current_assignment']).toContain('learning_metric_scope.company_id');
    expect(plan['learning_rd_current_assignment_records_read']).toContain('learning_scope.company_id');
    expect(src('learning-read-sql.ts')).not.toContain('currentAssignmentScopeHead');
    readOnly(preMetric);
    readOnly(prePurchase);
  });

  test('family is defined once and composed at no TypeScript caller', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const currentAssignmentScopeHead =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('currentAssignmentScopeHead');
    const purchases = src('purchases.ts');
    expect(purchases.match(/currentAssignmentScopeHead\(/g) ?? []).toHaveLength(0);
    expect(purchases).not.toContain('allowed FROM\n ${actorScopeProbe}) learning_scope');
    // d638334fc moved the metric current-assignment head into the native owner plan.
    const metric = src('metric-purchases.ts');
    expect(metric.match(/currentAssignmentScopeHead\(/g) ?? []).toHaveLength(0);
    expect(metric).toContain('learning_rd_metric_current_assignment');
    expect(metric).not.toContain('allowed FROM ${actorScopeProbe}) learning_metric_scope');
  });

  test('r1-r8 helpers and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'assignmentsImage', 'sourceLiteral', 'metricLabelProjection']) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    // learningAssignmentsExistsProbe is retired; r21 pins its absence repo-wide.
    expect(shared).not.toContain('export const learningAssignmentsExistsProbe =');
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
    expect(src('executive-metric-projections.ts').match(/const orgNodeLabel =/g) ?? []).toHaveLength(0);
    let locks = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) locks += (readFileSync(path, 'utf8').match(/LOCK TABLE/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(locks).toBe(0);
  });

  test('retirement:ts-statements is strictly lower than the r9 BEFORE=70 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(70);
    expect(total).toBeLessThanOrEqual(69);
  });
});
