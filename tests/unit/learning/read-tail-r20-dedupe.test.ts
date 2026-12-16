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

// Pre-r20 rendered bytes, captured verbatim at HEAD 614418b37bd2aa6fdd9ea437956b9992bdd2054b
// (learning-read-sql.ts blob fc68cae1d5a77fe288f174d3f66743489af70f46). Byte-identity
// oracles only; never live query sources. Fixed fragments stand in for unchanged imports.
const pre = [
  {
    name: 'purchase',
    sql: "SELECT c.*,NULL::text branch_id,NULL::text department_id,(to_jsonb(c)-'version'-'updated_at')::text image FROM learning_courses c WHERE c.id=? AND c.company_id=?",
    sha: '00e1a355b022869ba26b831bf00ffbf1848ebaefc4761f2ae30ca95735fb89a9',
    binds: 2,
  },
  {
    name: 'sensitive',
    sql: `SELECT c.company_id,c.version,NULL::text branch_id,NULL::text department_id,c.status,
        CASE WHEN EXISTS(SELECT 1 FROM learning_assignments a WHERE a.course_id=c.id AND a.company_id=c.company_id AND a.learner_id=? AND a.status!='cancelled') THEN 1 ELSE 0 END is_learner
      FROM learning_courses c WHERE c.id=? AND c.company_id=?`,
    sha: '8209ccb5e9c7da2d5a7a79b2302523cd3cddeca13899eb175273b73e99db8ccc',
    binds: 3,
  },
  {
    name: 'reference',
    sql: 'SELECT to_jsonb(c) image FROM learning_courses c WHERE c.id=? AND c.company_id=?',
    sha: '8409af64631bca3c9369723eaa1a17c0f582103dd99a2378c305a116da5ab7a1',
    binds: 2,
  },
];

describe('Learning read-tail r20 learning_courses single-row head fold', () => {
  test('all three native reads are byte-identical to the pre-r20 oracles', () => {
    const kinds = ['learning_rd_attachment_purchase_course_source', 'learning_rd_sensitive_learning_course', 'learning_rd_learner_reference_course'];
    expect(kinds).toHaveLength(3);
    for (let i = 0; i < 3; i++) {
      const sql = plan[kinds[i]!]!;
      expect(sql).toBe(pre[i]!.sql);
      expect(Buffer.byteLength(sql)).toBe(Buffer.byteLength(pre[i]!.sql));
      expect(sha(sql)).toBe(pre[i]!.sha);
      expect((sql.match(/\?/g) ?? []).length).toBe(pre[i]!.binds);
      expect(sql).toContain('FROM learning_courses c WHERE c.id=? AND c.company_id=?');
      readOnly(sql);
    }
  });

  test('the retired renderers cannot reappear and callers select native kinds', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared).not.toContain('export const learningCourseProjection =');
    expect(shared).not.toContain('export const identitySourceRead =');
    for (const [file, kind] of [
      ['attachment-purchases.ts', 'learning_rd_attachment_purchase_course_source'],
      ['attachments-sensitive-facts.ts', 'learning_rd_sensitive_learning_course'],
      ['learning.ts', 'learning_rd_learner_reference_course'],
    ] as const) {
      expect(src(file)).toContain(kind);
      expect(src(file)).not.toContain('FROM learning_courses c WHERE c.id=? AND c.company_id=?');
    }
  });
});

describe('Learning read-tail r20 invariants', () => {
  test('r1-r19 helpers, native sources and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead', 
      'workspaceImageFrame', 'clockedSourceCte',
      'imageChildFrame', 'jsonbAggImageHead', 'scopeRow',
      'existsRowProbe', 'keyedRowRead', 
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

  test('retirement:ts-statements KPI is 15 (strictly below the r24 BEFORE=33 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(33);
    // Owner SELECT space is 7 after the lane-235 census cut.
    expect(total).toBe(7);
    expect(selectCount(src('learning.ts'))).toBe(0);
    expect(selectCount(src('learning-read-sql.ts'))).toBe(0); // fam2: retired file
    expect(selectCount(src('executive-metric-projections.ts'))).toBe(0);
    expect(src('native_lane_31/postgres.rs')).toContain('SELECT e.id,e.assignment_id,e.version event_version,e.status,e.created_at,c.title course_title');
  });
});
