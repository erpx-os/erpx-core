import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r11 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const preAssignmentTail = 'FROM learning_assignments a JOIN learning_courses c ON c.id=a.course_id WHERE a.id=? AND a.company_id=?';
const preRequiredFor = `SELECT c.required_for ${preAssignmentTail}`;
const witnessSha = '12f32dc891f535c0c5331e7496a89f5d3fa5fa5e45330c8567ef850f03ef8351';

describe('Learning read-tail r11 assignment x course read head (no company join key)', () => {
  test('the native witness pins the retired footprint bytes', () => {
    const witness = plan['learning_rd_assignment_command_witness'];
    expect(witness).toBeDefined();
    expect(witness.length).toBe(3097);
    expect(sha(witness!)).toBe(witnessSha);
    expect(witness).toContain('a.course_id,a.course_version,c.company_id course_company,c.required_for');
    expect(witness).toContain('CASE WHEN EXISTS(SELECT 1 FROM');
    expect(witness).toContain('learner_eligible');
    expect(witness.endsWith(preAssignmentTail)).toBe(true);
    readOnly(witness!);
  });

  test('the required-for read keeps its exact pre-dedupe bytes', () => {
    expect(plan['learning_rd_assignment_required_for']).toBe(preRequiredFor);
    readOnly(preRequiredFor);
  });

  test('both retired call sites select native kinds', () => {
    expect(src('learning-read-sql.ts')).not.toContain('export const assignmentCourseReadHead =');
    const learning = src('learning.ts');
    expect(learning).toContain('learning_rd_assignment_command_witness');
    expect(learning).toContain('learning_rd_assignment_required_for');
    expect(learning).not.toContain(preAssignmentTail);
    expect(learning).not.toContain(preRequiredFor);
  });
});

describe('Learning read-tail r11 invariants', () => {
  test('r1-r10 helpers, completion columns and every native lock kind stay defined', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of ['actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe', 'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe', 'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead']) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    expect(Object.keys(plan).filter(kind => kind.startsWith('learning_lock_'))).toHaveLength(7);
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

  test('retirement:ts-statements is strictly lower than the r11 BEFORE=66 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(66);
    // Owner SELECT space is 7 after the lane-235 census cut.
    expect(total).toBe(7);
  });
});
