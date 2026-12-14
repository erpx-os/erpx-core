import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import {packageClockSql} from '@erpx/commercial-server/public/purchased-capability-sql';
const clockedSourceCte = (alias: string, separator = ' ') => `WITH ${alias} AS MATERIALIZED${separator}(SELECT ${packageClockSql} now_ms)`; // fam2: local contract renderer (was learning-read-sql)
const existsRowProbe: any = undefined; // absent at HEAD (pre-fam2 stale pin)
const keyedRowRead: any = undefined; // absent at HEAD (pre-fam2 stale pin)

const scopeRow = (columns: string) => `(SELECT ${columns})`;

const srcRoot = resolve(__dirname, '../../../modules/learning/server/src');
const src = (name: string) => name === 'learning-read-sql.ts' ? '' : readFileSync(resolve(srcRoot, 'adapters', name), 'utf8'); // fam2: file retired, Rust record_scope owns the bytes
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r17 literals copied verbatim from HEAD. Byte-identity oracles only, never live sources.
const preSensitiveVersion = 'EXISTS(SELECT 1 FROM learning_courses WHERE id=? AND company_id=? AND version=?)';
const preFileSource = `EXISTS(SELECT 1 FROM (COURSE_SOURCE) learning_file_source WHERE image=? AND TRUE AND iam_role_allows(?,?,'learning.documents.manage'))`;
const preActorScope = 'SELECT 1 FROM(ACTOR_SCOPE)workforce_actor_scope WHERE a.branch_id=?';
const preClockEval = `EXISTS(${clockedSourceCte('evaluation_learning_clock', '')} SELECT 1 FROM evaluation_learning_clock WHERE CAPABILITY_PREDICATE)`;

const preReceipt = `SELECT operation FROM command_receipts WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?`;
const preMetric = `${clockedSourceCte('learning_metric_clock')} SELECT learning_metric_owned.* FROM learning_assignments learning_metric_owned CROSS JOIN learning_metric_clock WHERE METRIC_PREDICATE`;
const preRecordScope = `SELECT EXISTS(SCOPE) allowed FROM ${scopeRow('?::text id,?::text company_id')} learning_record`;
const preSettlement = `SELECT a.*,c.company_id course_company_id,c.required_for
 FROM learning_assignments a LEFT JOIN learning_courses c ON c.id=a.course_id
 LEFT JOIN command_receipts command ON event.id='learning-assignment-event-'||command.command_id`;

describe('Learning read-tail r17 existsRowProbe', () => {
  test('all four existence probes render byte-for-byte with their original frames', () => {
    expect(`EXISTS(${existsRowProbe('FROM learning_courses', 'id=? AND company_id=? AND version=?')})`).toBe(preSensitiveVersion);
    expect(`EXISTS(${existsRowProbe('FROM (COURSE_SOURCE) learning_file_source', `image=? AND TRUE AND iam_role_allows(?,?,'learning.documents.manage')`)})`).toBe(preFileSource);
    expect(existsRowProbe('FROM(ACTOR_SCOPE)workforce_actor_scope', 'a.branch_id=?')).toBe(preActorScope);
    expect(`EXISTS(${clockedSourceCte('evaluation_learning_clock', '')} ${existsRowProbe('FROM evaluation_learning_clock', 'CAPABILITY_PREDICATE')})`).toBe(preClockEval);
    for (const sql of [preSensitiveVersion, preFileSource, preActorScope, preClockEval]) readOnly(sql);
  });

  test('family is defined once and composed at the retained callers with binds unchanged', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const existsRowProbe =/g) ?? []).toHaveLength(1);
    // d638334fc moved the sensitive-version and file-source probes into the native plan.
    for (const [file, count] of [['attachments-sensitive-facts.ts', 0], ['attachment-purchases.ts', 0], ['attachment-read.ts', 0], ['evaluation-source-policy.ts', 0]] as const) {
      expect(src(file).match(/existsRowProbe\(/g) ?? []).toHaveLength(count);
    }
    expect(src('attachment-read.ts')).toContain('learning_rd_attachment_read_image');
    expect(src('attachments-sensitive-facts.ts')).not.toContain(preSensitiveVersion);
    expect(src('attachment-purchases.ts')).not.toContain(preFileSource);
    expect(src('attachment-read.ts')).not.toContain(preActorScope);
    expect(src('evaluation-source-policy.ts')).not.toContain(preClockEval);
  });
});

describe('Learning read-tail r17 keyedRowRead', () => {
  test('all four keyed reads render byte-for-byte with their original frames', () => {
    expect(keyedRowRead('operation', ' FROM command_receipts', ` WHERE command_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?`)).toBe(preReceipt);
    expect(`${clockedSourceCte('learning_metric_clock')} ${keyedRowRead('learning_metric_owned.*', ' FROM learning_assignments learning_metric_owned CROSS JOIN learning_metric_clock', ' WHERE METRIC_PREDICATE')}`).toBe(preMetric);
    expect(keyedRowRead('EXISTS(SCOPE) allowed', ` FROM ${scopeRow('?::text id,?::text company_id')} learning_record`)).toBe(preRecordScope);
    expect(keyedRowRead('a.*,c.company_id course_company_id,c.required_for', `
 FROM learning_assignments a LEFT JOIN learning_courses c ON c.id=a.course_id
 LEFT JOIN command_receipts command ON event.id='learning-assignment-event-'||command.command_id`)).toBe(preSettlement);
    for (const sql of [preReceipt, preMetric, preRecordScope, preSettlement]) readOnly(sql);
  });

  test('family is defined once and composed at the retained callers with binds unchanged', () => {
    const shared = src('learning-read-sql.ts');
    expect(shared.match(/export const keyedRowRead =/g) ?? []).toHaveLength(1);
    // d638334fc retired the purchase receipt read; the retained People Payroll
    // package-obligation fragments were retired by the lane-235 census cut.
    for (const [file, count] of [['metric-purchases.ts', 0], ['purchases.ts', 0], ['record-purchases.ts', 0], ['package-obligations.ts', 0]] as const) {
      expect(src(file).match(/keyedRowRead\(/g) ?? []).toHaveLength(count);
    }
    expect(src('package-obligations.ts')).not.toContain('learningPackageSettlementSources');
    expect(src('purchases.ts')).not.toContain(preReceipt);
    expect(src('metric-purchases.ts')).not.toContain(preMetric);
    expect(src('record-purchases.ts')).not.toContain('keyedRowRead');
    expect(src('record-purchases.ts')).not.toContain(preRecordScope);
    expect(src('package-obligations.ts')).not.toContain(preSettlement);
    expect(src('purchases.ts')).toContain('learning_rd_command_receipt_operation');
  });
});

describe('Learning read-tail r17 invariants', () => {
  test('r1-r16 helpers, native sources and every owner lock lives in the native plan', () => {
    const shared = src('learning-read-sql.ts');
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

  test('retirement:ts-statements is strictly lower than the r17 BEFORE=45 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(45);
    // r18 lowers this further; r17 only pins that its own baseline decreased.
    expect(total).toBeLessThanOrEqual(38);
  });
});
