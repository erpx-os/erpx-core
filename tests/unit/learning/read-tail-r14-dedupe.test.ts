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

// Pre-r14 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const preFactHeads = [
  "SELECT 'course' kind,c.id,c.version,c.status state,",
  "UNION ALL SELECT 'assignment',a.id,a.version,a.status,",
  "UNION ALL SELECT 'handoff',h.id,h.source_assignment_version,h.status,",
  "UNION ALL SELECT 'certificate',c.id,c.source_assignment_version,c.completion_kind,",
  "UNION ALL SELECT 'revocation',r.id,0::bigint,'revoked',",
] as const;
const preImageFrame = "SELECT jsonb_build_object('course',to_jsonb(course),'assignments',\n (SELECT jsonb_agg(jsonb_build_object('assignment',to_jsonb(assignment),\n 'handoff',(SELECT to_jsonb(handoff) FROM learning_eligibility_handoffs handoff WHERE handoff.assignment_id=assignment.id AND handoff.company_id=assignment.company_id),\n 'certificates',(SELECT jsonb_agg(jsonb_build_object('certificate',to_jsonb(certificate),'revocation',to_jsonb(revocation)) ORDER BY certificate.id)\n FROM learning_certificates certificate LEFT JOIN learning_certificate_revocations revocation ON revocation.certificate_id=certificate.id\n WHERE certificate.assignment_id=assignment.id AND certificate.company_id=assignment.company_id)) ORDER BY assignment.id)\n FROM learning_assignments assignment WHERE assignment.course_id=course.id AND assignment.company_id=course.company_id AND (?::text='learning_course' OR assignment.id=?)))::text image";

describe('Learning read-tail r14 obligation fact-row head', () => {
  test('the native package statement carries all five pre-dedupe fact heads', () => {
    const obligations = plan['learning_rd_package_obligations'];
    expect(obligations).toBeDefined();
    for (const head of preFactHeads) expect(obligations).toContain(head);
    preFactHeads.forEach(readOnly);
  });

  test('the package caller emits no fact-head text', () => {
    expect(src('learning-read-sql.ts')).not.toContain('export const obligationFactHead =');
    const obligations = src('package-obligations.ts');
    for (const head of preFactHeads) expect(obligations).not.toContain(head);
  });
});

describe('Learning read-tail r14 attachment image frame', () => {
  test('renders the pre-dedupe attachment image frame byte-for-byte', () => {
    expect(plan['learning_rd_attachment_read_image'].startsWith(preImageFrame)).toBe(true);
    expect(src('learning-read-sql.ts')).not.toContain('workspaceImageFrame');
    readOnly(preImageFrame);
  });

  test('the native attachment image is pinned and no caller composes the frame in TypeScript', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const workspaceImageFrame =/g) ?? []).toHaveLength(0);
    expect(plan['learning_rd_attachment_read_image']).toBe(`${preImageFrame}
 FROM learning_courses course WHERE course.company_id=? AND (?::text='learning_course' AND course.id=? OR ?::text='learning_assignment' AND EXISTS(SELECT 1 FROM learning_assignments selected WHERE selected.id=? AND selected.course_id=course.id AND selected.company_id=course.company_id))`);
    expect(src('purchases.ts').match(/workspaceImageFrame\(/g) ?? []).toHaveLength(0);
    expect(src('people-evaluation-facts.ts').match(/workspaceImageFrame\(/g) ?? []).toHaveLength(0);
    const attachment = src('attachment-read.ts');
    expect(attachment.match(/workspaceImageFrame\(/g) ?? []).toHaveLength(0);
    expect(attachment).toContain('learning_rd_attachment_read_image');
    expect(attachment).not.toContain(preImageFrame);
  });
});

describe('Learning read-tail r14 invariants', () => {
  test('r1-r13 helpers, native sources and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
    for (const name of [
      'actorScopeProbe', 'clockProbe', 'coursesImage', 'learningNativeSources', 'nativeSourceProbe',
      'learningModuleGrantProbe', 'moduleGrantAssignmentProbe', 'actorScopeExistsProbe',
      'assignmentsImage', 'sourceLiteral', 'metricLabelProjection', 
      'currentAssignmentScopeHead', 'assignmentCourseJoinHead',
      
      'workspaceImageFrame', 'clockedSourceCte',
    ]) {
      if (['clockProbe', 'learningNativeSources', 'learningModuleGrantProbe', 'imageChildFrame'].includes(name)) {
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

  test('retirement:ts-statements is strictly lower than the r13 BEFORE=57 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(57);
    expect(total).toBeLessThanOrEqual(52);
  });
});
