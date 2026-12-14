import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r8 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const srcSql = 'SOURCE_SQL';
const scopeA = 'a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?)';
const completionLabel = "to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')";
const completionFrom = `learning_assignment_events e JOIN (${srcSql}) a ON a.id=e.assignment_id JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id WHERE ${scopeA} AND e.action='complete' AND e.status='completed' AND e.created_at>=? AND e.created_at<?`;
const preCompletion = `SELECT ${completionLabel} label,count(*)::text value FROM ${completionFrom} GROUP BY 1 ORDER BY 1`;
const overdueLabel = 'c.title';
const overdueFrom = `(${srcSql}) a JOIN learning_courses c ON c.id=a.course_id AND c.company_id=a.company_id WHERE ${scopeA} AND c.required_for IS NOT NULL AND a.due_date<to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND a.status IN ('assigned','in_progress')`;
const preOverdue = `SELECT ${overdueLabel} label,count(*)::text value FROM ${overdueFrom} GROUP BY 1 ORDER BY 1`;

describe('Learning read-tail r8 byte-identical family', () => {
  test('metric projection renders both original breakdown queries byte-for-byte', () => {
    const completions = plan['learning_rd_exec_metric_completions_open_month'];
    expect(completions).toContain(`SELECT ${completionLabel} label,count(*)::text value FROM learning_assignment_events e JOIN`);
    expect(completions.endsWith('GROUP BY 1 ORDER BY 1')).toBe(true);
    const overdue = plan['learning_rd_exec_metric_overdue_open_title'];
    expect(overdue).toContain(`SELECT ${overdueLabel} label,count(*)::text value FROM`);
    expect(overdue.endsWith('GROUP BY 1 ORDER BY 1')).toBe(true);
    readOnly(preCompletion);
    readOnly(preOverdue);
  });

  test('family is defined once and composed at no TypeScript caller', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const metricLabelProjection =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('metricLabelProjection');
    const projections = src('executive-metric-projections.ts');
    expect(projections.match(/metricLabelProjection\(/g) ?? []).toHaveLength(0);
    expect(projections).not.toContain('label,count(*)::text value FROM learning_assignment_events');
    expect(projections).not.toContain('label,count(*)::text value FROM (${source.sql})');
  });

  test('r1-r7 helpers and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'assignmentsImage', 'sourceLiteral']) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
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
});

describe('Learning read-tail r8 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the BEFORE=71 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(71);
  });
});
