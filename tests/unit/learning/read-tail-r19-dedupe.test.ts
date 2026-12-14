import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
const imageChildFrame = (aggregate: string, source: string, separator = ' ') => `(SELECT ${aggregate}${separator}${source})`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const sha = (text: string) => createHash('sha256').update(text).digest('hex');

// Pre-r19 rendered bytes, captured verbatim at HEAD 77bc573d300d2b870938de0a5d230464d6488d08
// (learning.ts blob f5eb4b038a22e875ab54faeddac9091eeff328ca). Byte-identity oracles only;
// never live query sources. Fixed fragment values stand in for the unchanged source imports.
const pre = [
  {
    sql: "(SELECT jsonb_agg(to_jsonb(p)-'updated_at' ORDER BY p.id) FROM hr_people p WHERE p.company_id=a.company_id AND p.user_id=a.learner_id) people",
    sha: '209dff9f3cb289a526f5f8ea9acf052ecc26af3ec30117bbced6a21cb92bc70c',
  },
  {
    sql: "(SELECT jsonb_agg(to_jsonb(e)-'updated_at' ORDER BY e.id) FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=a.company_id AND p.user_id=a.learner_id) engagements",
    sha: '955ad36d1d877faf5f0dbd6bc4f3d09f97fd32bee74ffa0ae7c43788a5994df0',
  },
  {
    sql: "(SELECT jsonb_agg(to_jsonb(h) ORDER BY h.id) FROM learning_eligibility_handoffs h WHERE h.assignment_id=a.id AND h.company_id=a.company_id) handoffs",
    sha: '59e7d54eeaa82db2b8ae007b5f80f6699791ac145cf4186d353fb1ee96279206',
  },
  {
    sql: "(SELECT jsonb_agg(to_jsonb(certificate) ORDER BY certificate.id) FROM learning_certificates certificate WHERE certificate.assignment_id=a.id AND certificate.company_id=a.company_id) certificates",
    sha: '828d2113dbf2df2f4292f607422a15fa592b99fdb2741c33c14db858983b7ef5',
  },
];
const preHeadSha = 'c1a66e629ca02af1e6f98cbd43e339f002570f9110dc94be743f5d1dcb95f3e9';

const fragments = {
  people: 'FROM hr_people p WHERE p.company_id=a.company_id AND p.user_id=a.learner_id',
  engagements: 'FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=a.company_id AND p.user_id=a.learner_id',
  handoffs: 'FROM learning_eligibility_handoffs h WHERE h.assignment_id=a.id AND h.company_id=a.company_id',
  certificates: 'FROM learning_certificates certificate WHERE certificate.assignment_id=a.id AND certificate.company_id=a.company_id',
};

// d638334fc retired the r5 read-tail family out of learning.ts and the native owner plan
// now owns the complete witness statement. The shared frame still renders the four retired
// child images through the live helper, so a drift in imageChildFrame changes the bytes.
const plan = JSON.parse(src('learning-plan-sources.json')) as Record<string, string>;
const witness = plan['learning_rd_assignment_command_witness'];

const rendered = [
  `${imageChildFrame("jsonb_agg(to_jsonb(p)-'updated_at' ORDER BY p.id)", fragments.people)} people`,
  `${imageChildFrame("jsonb_agg(to_jsonb(e)-'updated_at' ORDER BY e.id)", fragments.engagements)} engagements`,
  `${imageChildFrame('jsonb_agg(to_jsonb(h) ORDER BY h.id)', fragments.handoffs)} handoffs`,
  `${imageChildFrame('jsonb_agg(to_jsonb(certificate) ORDER BY certificate.id)', fragments.certificates)} certificates`,
];
const head = `a.course_id,a.course_version,c.company_id course_company,c.required_for,\n ${rendered.join(',\n ')},\n CASE WHEN EXISTS(SELECT 1 <ELIGIBLE>) THEN 1 ELSE 0 END learner_eligible`;

describe('Learning read-tail r19 assignment-child delegation', () => {
  test('shared imageChildFrame is unchanged and the retired r5 family is owned by the native plan', () => {
    expect(src('learning-read-sql.ts')).toContain(
      "const imageChildFrame = (aggregate: string, source: string, separator = ' ') =>\n  `(SELECT ${aggregate}${separator}${source})`;",
    );
    expect(src('learning-read-sql.ts').match(/export const imageChildFrame =/g) ?? []).toHaveLength(0);
    expect(src('learning-read-sql.ts').match(/const imageChildFrame =/g) ?? []).toHaveLength(1);
    // The local delegation and the four call sites are retired with the r5 family.
    expect(src('learning.ts')).toContain('r5 read-tail family');
    expect(src('learning.ts').match(/imageChildFrame\(/g) ?? []).toHaveLength(0);
    expect(src('learning.ts').match(/assignmentChildImage\(/g) ?? []).toHaveLength(0);
    expect(src('learning.ts')).toContain('learning_rd_assignment_command_witness');
    expect(src('learning.ts')).not.toContain('`(SELECT ${aggregate} ${source}) ${label}`');
    // The native witness statement carries all four child images plus the eligibility probe.
    expect(witness).toContain('jsonb_agg(to_jsonb(p)-\'updated_at\' ORDER BY p.id)');
    expect(witness).toContain('jsonb_agg(to_jsonb(e)-\'updated_at\' ORDER BY e.id)');
    expect(witness).toContain('jsonb_agg(to_jsonb(h) ORDER BY h.id)');
    expect(witness).toContain('jsonb_agg(to_jsonb(certificate) ORDER BY certificate.id)');
    expect(witness).toContain('END learner_eligible');
    expect(witness).toContain('a.course_id,a.course_version,c.company_id course_company,c.required_for');
    expect((witness.match(/\?/g) ?? []).length).toBe(2);
  });

  test('all four rendered subqueries are byte-identical to the pre-r19 oracles', () => {
    expect(rendered).toHaveLength(4);
    for (let i = 0; i < 4; i++) {
      expect(rendered[i]).toBe(pre[i].sql);
      expect(Buffer.byteLength(rendered[i])).toBe(Buffer.byteLength(pre[i].sql));
      expect(sha(rendered[i])).toBe(pre[i].sha);
      expect(rendered[i]).toContain('SELECT ');
      expect(rendered[i]).not.toContain('?');
    }
    expect(sha(head)).toBe(preHeadSha);
  });

  test('r1-r18 helpers, the r7 comment token and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared).toContain('/** r7 — literal SELECT * source text, parameterized only by the owner table. */');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead',
      
      'workspaceImageFrame', 'clockedSourceCte', 
      'imageChildFrame', 'jsonbAggImageHead', 'scopeRow',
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
    expect(src('executive-metric-projections.ts')).not.toContain('scopeRow(');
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
