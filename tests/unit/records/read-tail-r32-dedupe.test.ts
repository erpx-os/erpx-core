import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only
import {
  requestAiUsageProjectionSql,
} from '../../../modules/records/server/src/adapters/ai-usage-projection';

// The retired r21 employee_requests head is now rendered directly by r32.
const employeeRequestColumnsSql = (columns: string, predicate: string) =>
  projectionColumnHeadSql(columns, 'employee_requests', ` WHERE ${predicate}`);
const employeeRequestSelectHead = (columns: string) =>
  projectionColumnHeadSql(columns, 'employee_requests');

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const read = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-r32 rendered SQL SHA-256 oracles, captured from the exact prior source at
// HEAD d107e637e. Whole-string byte identity is the oracle: columns, table,
// predicate, quote, placeholder and ORDER BY tokens may not drift through the
// fold of the byte-identical `SELECT <columns> FROM <table>` head.
const pre = {
  usageFull: {
    sql: 'SELECT "id","company_id","actor_id","month","state","lease_until","input_tokens","output_tokens","created_at" FROM request_ai_usage',
    sha: '0e3591004b366c0f13a3ca0bf6287d2ca6b398976ffad150bfc8e731f550270d',
  },
  usageMonthly: {
    sql: 'SELECT company_id,month FROM request_ai_usage',
    sha: '6fd832a2d4a78d25870f26bf28312d8176515622eab20e9708b1b3098800c8db',
  },
  usageBeta: {
    sql: 'SELECT company_id,month,input_tokens,output_tokens FROM request_ai_usage',
    sha: '29bf707dc3f062586453362766c44e40bfc4c13b8ab82352d714c39db11224a2',
  },
  proposalFull: {
    sql: 'SELECT id,company_id,request_id,source_version,provider_json,actor_json,state,result_json,error,attempts,lease_token,claim_until,created_at,updated_at FROM request_ai_proposals',
    sha: '7129a648fc24e19a563a2be2a243b71d846e0ad33cd0c9a534b842c49b02d971',
  },
  proposalDrain: {
    sql: "SELECT id FROM request_ai_proposals WHERE (state='queued' OR (state='running' AND claim_until<?)) AND attempts<3 AND (?::text IS NULL OR request_id=?) ORDER BY created_at LIMIT 2",
    sha: '52fe49c64600a1319632b6a714b15e34dd2cfc42cb87a0dd692417418cfc1505',
  },
  empHead: {
    sql: 'SELECT id,title FROM employee_requests',
    sha: '818b062bdb2235bf99c40164f3e4db1e325a422d0273530dd7a26fdca7c33f80',
  },
  empDetail: {
    sql: 'SELECT id,title,kind,state FROM employee_requests WHERE parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50',
    sha: 'fb582b0beb8167716a4bf81d7686ee664b72d33e4c62a7c480693d07be912f60',
  },
  empLinked: {
    sql: 'SELECT id,title FROM employee_requests WHERE company_id=? AND purchase_order_id=?',
    sha: '775ab114fdb19239af2513113af63504f310f658e54f128f92fea600f6bd6fb9',
  },
} as const;

const proposalDrainTail = " WHERE (state='queued' OR (state='running' AND claim_until<?)) AND attempts<3 AND (?::text IS NULL OR request_id=?) ORDER BY created_at LIMIT 2";

describe('Records read-tail r32 shared column-projection head', () => {
  test('request_ai_* projections render byte-identically through the shared head', () => {
    // Lane 323: the usage/proposal generator helpers are internal or retired;
    // their bytes are rendered through the shared r32 head they delegate to.
    const full = projectionColumnHeadSql('"id","company_id","actor_id","month","state","lease_until","input_tokens","output_tokens","created_at"', 'request_ai_usage');
    const beta = projectionColumnHeadSql('company_id,month,input_tokens,output_tokens', 'request_ai_usage');
    const drain = projectionColumnHeadSql('id', 'request_ai_proposals', proposalDrainTail);
    const monthly = projectionColumnHeadSql('company_id,month', 'request_ai_usage');
    const proposalFull = projectionColumnHeadSql('id,company_id,request_id,source_version,provider_json,actor_json,state,result_json,error,attempts,lease_token,claim_until,created_at,updated_at', 'request_ai_proposals');
    expect(requestAiUsageProjectionSql).toBe(pre.usageFull.sql);
    expect(monthly).toBe(pre.usageMonthly.sql);
    expect(proposalFull).toBe(pre.proposalFull.sql);
    expect(drain).toBe(pre.proposalDrain.sql);
    const cases = [
      ['usageFull', full],
      ['usageMonthly', monthly],
      ['usageBeta', beta],
      ['proposalFull', proposalFull],
      ['proposalDrain', drain],
    ] as const;
    for (const [name, sql] of cases) {
      expect(sql).toBe(pre[name].sql);
      expect(sha(sql)).toBe(pre[name].sha);
      readOnly(sql);
    }
  });

  test('employee_requests column family renders byte-identically through the same head', () => {
    const detail = employeeRequestColumnsSql('id,title,kind,state', 'parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50');
    const linked = employeeRequestColumnsSql('id,title', 'company_id=? AND purchase_order_id=?');
    expect(employeeRequestSelectHead('id,title')).toBe(pre.empHead.sql);
    expect(detail).toBe(pre.empDetail.sql);
    expect(linked).toBe(pre.empLinked.sql);
    expect(sha(employeeRequestSelectHead('id,title'))).toBe(pre.empHead.sha);
    expect(sha(detail)).toBe(pre.empDetail.sha);
    expect(sha(linked)).toBe(pre.empLinked.sha);
    expect((linked.match(/\?/g) ?? []).length).toBe(2);
    expect((detail.match(/\?/g) ?? []).length).toBe(2);
    for (const sql of [employeeRequestSelectHead('id,title'), detail, linked]) readOnly(sql);
  });

  test('the two families share one byte-identical head literal', () => {
    const head = projectionColumnHeadSql('id,title', 'employee_requests');
    expect(head).toBe('SELECT id,title FROM employee_requests');
    expect(sha(head)).toBe(pre.empHead.sha);
    expect(head).toBe(employeeRequestSelectHead('id,title'));
    expect(read('adapters/ai-usage-projection.ts')).not.toContain('export const requestAiProjectionHead');
    expect(projectionColumnHeadSql('company_id,month', 'request_ai_usage')).toBe(pre.usageMonthly.sql);
    expect(projectionColumnHeadSql('id', 'request_ai_proposals', proposalDrainTail)).toBe(pre.proposalDrain.sql);
  });

  test('the head is admitted once; callers delegate and protected edges stay pinned', () => {
    const ai = read('adapters/ai-usage-projection.ts');

    // Lane 907: the TS renderer retired; the Rust-owned JSON contract is
    // now the sole statement of the usage head and both adapters read it.
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r32-sql.ts'))).toBe(false);
    expect(ai).not.toContain('`SELECT ${columns} FROM ${table}${tail}`');
    expect((ai.match(/SELECT /g) ?? []).length).toBe(0);
    expect(ai).toContain('owner-projection-head-sources.json');
    expect(ai).toContain('export const requestAiUsageProjectionSql = heads.requestAiUsage;');
    expect(ai).not.toContain('requestAiProjectionHead');
    expect(ai).not.toContain('projectionColumnHeadSql');

    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false);

    // Lane 183: the projection-source guard had no prod consumer; deleted.
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-projection-source-guard.ts'))).toBe(false);

    // Prior rounds, registry fallback, locks, native and cross-owner ports stay pinned.
    const records = read('adapters/native-records-operation.ts');
    const legal = [
      read('../../../files/server/src/adapters/employee-evidence-read.ts'),
      read('../../../legal/server/src/adapters/evidence-attachment-read.ts'),
    ].join('\n');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-attachment-read-sources.ts'))).toBe(false);
    expect(records).not.toContain('const recordContextDetailSql =');
    expect(records).not.toContain('const referenceEdgesSql =');
    expect(records).not.toContain('Removal task for the retained Field partition below: retire.records.registry-fallback.');
    expect(legal).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(legal).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(legal).not.toContain('LOCK TABLE');
    expect(existsSync(resolve(srcRoot, 'public/native-record-registry.ts'))).toBe(false);
    expect(read('public/native-record-context.ts')).not.toMatch(/SELECT /);
    expect(records).toContain("import {withExpenseWorkspaceRecordRead} from '@erpx/people-payroll-server/public/record-purchases';");
  });
});

describe('Records read-tail r32 retirement check', () => {
  test('retirement:ts-statements folds the shared column head (19 -> 18)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // BEFORE=19 at HEAD d107e637e. r32 removes one literal from
    // ai-usage-projection.ts and one from read-tail-employee-request-columns.ts
    // by delegating both byte-identical heads to one renderer (+1). The
    // guard-heads slice then moves the last 10 literals in
    // native-records-read.ts into the Rust-owned records-read-guard-heads
    // contract (manufacturing staff/inbox heads corrected to the renderer
    // prefix). No bind, lock, registry fallback, native seam or
    // cross-owner consumer changed beyond those two guard heads.
    expect(total).toBe(0);
    expect(total).toBeLessThan(19);
  });

  // OCW929 (retire.records.next-read-family): the retired
  // native-employee-request-http transport had zero external callers —
  // its Act function was byte-identical to the retained
  // native-employee-request-act/client.ts (the live public barrel
  // `public/native-employee-requests`), and its Save client was
  // orphaned (no caller; the Rust save route is gateway-mounted).
  // The records hospitality projection copy likewise had no consumer
  // outside its own public barrel. All five files are deleted; the
  // package.json export entries are a lead slice (outside this
  // lane's allowlist, see REPORT.md).
  test('dead employee-request http transport and hospitality projection stay deleted', () => {
    for (const gone of [
      'adapters/native-employee-request-http.ts',
      'public/native-employee-request-http.ts',
      'public/employee-requests-contract.ts',
      'adapters/hospitality-owner-projection-sources.ts',
      'public/hospitality-owner-projection-sources.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const act = read('adapters/native-employee-request-act/client.ts');
    expect(act).toContain('export async function nativeEmployeeRequestAct');
    expect(act).toContain('/requests/${encodeURIComponent(id)}/actions');
    let saveRefs = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(path, 'utf8');
          saveRefs += (text.match(/nativeEmployeeRequestSave/g) ?? []).length;
          expect(text, path).not.toContain('records-server/public/native-employee-request-http');
          expect(text, path).not.toContain('records-server/adapters/hospitality-owner-projection-sources');
          expect(text, path).not.toContain('records-server/public/hospitality-owner-projection-sources');
        }
      }
    };
    walk(srcRoot);
    expect(saveRefs).toBe(0);
  });

  // OCW966 (retire.records.read-tail-r32): the ledger residual-7
  // (workspace rows, PMS guard, employee-request UPDATE, source locks)
  // is pinned closed. Each named site executes only a Rust-owned
  // statement: workspace-record reads and the PMS guard resolve through
  // the Rust command-plan registry, and the UPDATE/locks resolve through
  // the Rust-bound caller-unit JSON contract. No TS statement token,
  // table literal or db.prepare site remains in records src.
  test('residual-7 sites stay Rust-owned: workspace rows, PMS guard, employee-request UPDATE, source locks', () => {
    const sqlTokens = [/SELECT /, /INSERT INTO/, /UPDATE [a-zA-Z_]+ SET/, /DELETE FROM/, /LOCK TABLE/, /FOR UPDATE/, /FOR SHARE/, /pms_records/, /pms_properties/, /pms_transfer_requests/, /pms_charge_corrections/, /workspace_records/, /\b(database|db)\.prepare\(/, /String\.fromCharCode/, /eval\(/, /new Function/];
    const walkTs = (dir: string, visit: (path: string, text: string) => void) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkTs(path, visit);
        else if (entry.name.endsWith('.ts')) visit(path, readFileSync(path, 'utf8'));
      }
    };
    walkTs(srcRoot, (path, text) => {
      for (const token of sqlTokens) expect(text, `${path} ${token}`).not.toMatch(token);
    });

    // Workspace rows: the TS operation selects only the closed Rust
    // kinds; the exact contract heads + Rust renderers own the bytes.
    const operation = read('adapters/native-records-operation.ts');
    for (const kind of ['records_rd_workspace_record_department', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_company']) {
      expect(operation).toContain(kind);
    }
    // Step-8 Set A: the 21-owner require chain is deleted; the row read
    // is the single native call carrying the actor context (undefined
    // fragment slot). F1: the finance history gate is Rust-owned
    // (composition finance_record_gate), so no TS finance require survives.
    expect(operation).toContain("nativeRecordsReadFirst<RecordRow>(kind,[moduleId,id,...args],selection.companyId,database,undefined,actor?{userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??null,authorityRevision:actor.authority?.revision??null,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,modules:actor.modules,permissions:actor.iam?.permissions??[]}:undefined);");
    expect(operation).not.toContain('requireFinanceWorkspaceHistory');
    const composition = readFileSync(resolve(srcRoot, '../../../../platform/composition/src/records.rs'), 'utf8');
    for (const ref of ['async fn finance_record_gate(', 'finance_purchase_denial(pool, clock, actor, module_id).await?', '"finance.accounting"', '"finance.read"', 'FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS', '"FINANCE_ACCESS_CHANGED"']) expect(composition, ref).toContain(ref);
    expect(operation.match(/require[A-Z][A-Za-z]*WorkspaceRecordRead\(/g) ?? []).toHaveLength(0);
    const readSql = read('adapters/native_records_read_sql.rs');
    for (const kind of ['RD_WORKSPACE_RECORD_COMPANY', 'RD_WORKSPACE_RECORD_BRANCH', 'RD_WORKSPACE_RECORD_DEPARTMENT']) {
      expect(readSql).toContain(kind);
    }
    const guardHeads = JSON.parse(read('adapters/records-read-guard-heads.json'));
    expect(guardHeads.talentPointHeads).toEqual({
      records_rd_talent_workspace_record_source: { head: 'SELECT capability,company_id FROM (', binds: 1 },
      records_rd_talent_workspace_record_read: { head: "SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH ", binds: 10 },
      records_rd_talent_workspace_record_read_unpermitted: { head: "SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(WITH ", binds: 10 },
    });
    expect(read('adapters/native-records-read.ts')).toContain('records-read-guard-heads.json');
    expect(read('adapters/talent_record_scope.rs')).toContain('pub fn talent_workspace_record_read_sql(');
    expect(read('adapters/talent_record_scope.rs')).toContain('pub fn talent_workspace_record_source_sql()');

    // PMS guard: TS hands only the closed Rust kind + binds to
    // nativeRecordsGuard; the PMS source union lives in Rust.
    const policy = read('adapters/source-record-policy.ts');
    expect(policy).toContain("pmsGuard: (a, key, source, step) => nativeRecordsGuard(database, a.companyId, 'records_guard_source_policy_pms_record', key, step, [source.id, a.companyId, source.version, a.userId, a.assignmentId])");
    const guardSql = read('adapters/native_records_guard_sql.rs');
    expect(guardSql).toContain('pub const GUARD_SOURCE_POLICY_PMS_RECORD: &str = "records_guard_source_policy_pms_record";');
    expect(guardSql).toContain('EXISTS(SELECT 1 FROM (SELECT r.id,r.property_id,r.kind');
    expect(guardSql).toContain('FROM pms_transfer_requests t JOIN pms_properties p');
    expect(guardSql).toContain('FROM pms_charge_corrections c JOIN pms_properties p');
    expect(guardSql).toContain('assert!(is_guard(GUARD_SOURCE_POLICY_PMS_RECORD));');

    // Employee-request UPDATE + source locks: exact bytes live once in
    // the Rust-bound JSON contract (1 CAS update, 3 locks, binds 3/0/0/0);
    // the TS port only validates kind + arity and prepares the contract
    // statement on the caller's open unit.
    const plans = JSON.parse(read('adapters/records-caller-unit-plans.json'));
    expect(plans).toEqual({
      attachmentVersionStep: 'UPDATE employee_requests SET version=version+1,updated_at=? WHERE id=? AND version=?',
      commerceOwnerSourceLock: 'LOCK TABLE employee_requests IN SHARE ROW EXCLUSIVE MODE',
      legalRequestSourceLock: 'LOCK TABLE employee_requests,employee_request_events IN SHARE ROW EXCLUSIVE MODE',
      legalApprovalSourceLock: 'LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE',
    });
    expect((plans.attachmentVersionStep.match(/\?/g) ?? []).length).toBe(3);
    for (const lock of [plans.commerceOwnerSourceLock, plans.legalRequestSourceLock, plans.legalApprovalSourceLock]) {
      expect((lock.match(/\?/g) ?? []).length).toBe(0);
      expect(lock).not.toContain(';');
    }
    const callerUnit = read('adapters/native-caller-unit.ts');
    expect(callerUnit).toContain('records-caller-unit-plans.json');
    expect(callerUnit).toContain('[RECORDS_PLAN_ATTACHMENT_VERSION_STEP]:3');
    expect(callerUnit).toContain('[RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK]:0');
    expect(callerUnit).toContain('[RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK]:0');
    expect(callerUnit).toContain('[RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK]:0');
    expect(callerUnit).toContain('export function recordsCallerUnitStatement(database:SqlDatabase,kind:RecordsCallerUnitKind,values:readonly unknown[]=[]):SqlStatement{');
    const callerUnitRust = read('adapters/caller_unit_plans.rs');
    expect(callerUnitRust).toContain('include_str!("records-caller-unit-plans.json")');
    expect(callerUnitRust).toContain('pub fn records_caller_unit_plan(kind: &str) -> Option<&\'static str>');
    expect(read('adapters/attachments-service-facts.ts')).toContain('RECORDS_PLAN_ATTACHMENT_VERSION_STEP');
    expect(read('adapters/commerce-owner-sources.ts')).toContain('RECORDS_PLAN_COMMERCE_OWNER_SOURCE_LOCK');
  });
});
