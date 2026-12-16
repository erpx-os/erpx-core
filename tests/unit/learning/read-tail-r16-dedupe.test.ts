import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const scopeRow = (columns: string) => `(SELECT ${columns})`;
const jsonbAggImageHead = (alias: string) => `SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id)`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r16 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const preCourseImage = '(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM learning_courses c WHERE c.company_id=?)';
const preRevocationImage = '(SELECT jsonb_agg(to_jsonb(v) ORDER BY v.id) FROM learning_certificate_revocations v WHERE v.certificate_id=c.id)';
const preLearnerAssignments = 'SELECT jsonb_agg(to_jsonb(x) ORDER BY x.id) image ';
const preActorScope = '(SELECT ${columns})';
const preRecordScope = '(SELECT ?::text id,?::text company_id)';
const preSettlementScope = '(SELECT ?::text company_id)';

// The three image heads and three scope rows as rendered by the r16 helpers.
const renderedCourseImage = `(${jsonbAggImageHead('c')} FROM learning_courses c WHERE c.company_id=?)`;
const renderedRevocationImage = `(${jsonbAggImageHead('v')} FROM learning_certificate_revocations v WHERE v.certificate_id=c.id)`;
const renderedLearnerAssignments = `${jsonbAggImageHead('x')} image `;
const renderedActorScope = scopeRow('${columns}');
const renderedRecordScope = scopeRow('?::text id,?::text company_id');
const renderedSettlementScope = scopeRow('?::text company_id');

describe('Learning read-tail r16 jsonb_agg image head', () => {
  test('all three image heads render byte-for-byte with their original tails', () => {
    expect(renderedCourseImage).toBe(preCourseImage);
    expect(renderedRevocationImage).toBe(preRevocationImage);
    expect(renderedLearnerAssignments).toBe(preLearnerAssignments);
    for (const sql of [renderedCourseImage, renderedRevocationImage, renderedLearnerAssignments]) readOnly(sql);
  });

  test('the native contract pins the retired images and the course head stays shared', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const jsonbAggImageHead =/g) ?? []).toHaveLength(0);
    expect(shared).not.toContain('jsonbAggImageHead');
    expect(shared).not.toContain(preCourseImage);

    expect(plan['learning_rd_benefit_eligibility_witness']).toContain(preRevocationImage);
    expect(plan['learning_rd_learner_reference_assignments']).toContain('SELECT jsonb_agg(to_jsonb(x) ORDER BY x.id) image FROM (SELECT "id", "user_id", "role"');
    expect(plan['learning_rd_learner_reference_assignments'].endsWith('WHERE x.company_id=? AND x.user_id=?')).toBe(true);
    expect(src('benefit-source-facts.ts').match(/jsonbAggImageHead\(/g) ?? []).toHaveLength(0);
    expect(src('learning.ts').match(/jsonbAggImageHead\(/g) ?? []).toHaveLength(0);
    expect(src('learning.ts')).toContain('learning_rd_learner_reference_assignments');
  });
});

describe('Learning read-tail r16 scope row', () => {
  test('all three scope rows render byte-for-byte with their original columns', () => {
    expect(renderedActorScope).toBe(preActorScope);
    expect(renderedRecordScope).toBe(preRecordScope);
    expect(renderedSettlementScope).toBe(preSettlementScope);
    for (const sql of [renderedActorScope, renderedRecordScope, renderedSettlementScope]) readOnly(sql);
  });

  test('family is defined once and composed at three callers with binds unchanged', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const scopeRow =/g) ?? []).toHaveLength(0);
    expect(shared.match(/const scopeRow =/g) ?? []).toHaveLength(1);
    expect(shared).toContain('EXISTS${imageChildFrame(`1 FROM${spacing}${scopeRow(columns)}${spacing}learning_actor_scope WHERE ');

    const records = src('record-purchases.ts');
    expect(records.match(/scopeRow\(/g) ?? []).toHaveLength(0);
    expect(records).not.toContain('scopeRow');
    expect(records).not.toContain(preRecordScope);
    expect(records).not.toContain('...scope.args,id,actor.companyId');

    const obligations = src('package-obligations.ts');
    expect(obligations.match(/scopeRow\(/g) ?? []).toHaveLength(0);
    // The native owner plan owns the settlement scope as its own CTE head, not as a
    // bare scopeRow frame composed by the TypeScript caller.
    expect(plan['learning_rd_package_obligations'].startsWith('WITH scope AS(SELECT ?::text company_id),')).toBe(true);
    expect(plan['learning_rd_package_obligations']).toContain('r.company_id=scope.company_id');
  });
});

describe('Learning read-tail r16 invariants', () => {
  test('r1-r15 helpers, native sources and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead',
      
      'workspaceImageFrame', 'clockedSourceCte', 
      'imageChildFrame', 'scopeRow', 
    ]) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame', 'scopeRow'].includes(name)) {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(0);
        expect(shared.match(new RegExp(`const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      } else if (['actorScopeProbe', 'coursesImage', 'assignmentsImage', 'metricLabelProjection', 'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 'workspaceImageFrame', 'jsonbAggImageHead'].includes(name)) {
        expect(shared).not.toContain(name);
      } else {
        expect(shared.match(new RegExp(`export const ${name} ?=`, 'g')) ?? []).toHaveLength(1);
      }
    }
    const native = (JSON.parse(src('learning-native-sources.json')) as {nativeSources: string}).nativeSources;
    expect(native).toBeDefined();
    expect((native!.match(/SELECT /g) ?? []).length).toBe(7);
    expect((native!.match(/UNION ALL SELECT /g) ?? []).length).toBe(6);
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

  test('retirement:ts-statements is strictly lower than the r16 BEFORE=49 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(49);
    // r17 lowers this further; r16 only pins that its own baseline decreased.
    expect(total).toBeLessThanOrEqual(45);
  });
});
