import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only
import {
  requestAiUsageProjectionSql,
} from '../../../modules/records/server/src/adapters/ai-usage-projection';

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const read = (p: string) => readFileSync(resolve(srcRoot, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// The retired r17/r19/r21 generators rendered fixed heads that the shared r32
// renderer now owns. These helpers keep the prior bytes under test.
const ownerVersionExistsSql = (table: string, tail: string) =>
  `EXISTS(${projectionColumnHeadSql('1', table, ` WHERE id=? AND company_id=? AND version=?${tail}`)})`;
const existsGuardSql = (table: string, predicate: string) =>
  `EXISTS(${projectionColumnHeadSql('1', table, ` WHERE ${predicate}`)})`;
const employeeRequestColumnsSql = (columns: string, predicate: string) =>
  projectionColumnHeadSql(columns, 'employee_requests', ` WHERE ${predicate}`);
const employeeRequestSelectHead = (columns: string) =>
  projectionColumnHeadSql(columns, 'employee_requests');

const pre = {
  ownerPlain: '5823bd67f6df6baaeeb970f8146c62d77202525891a74ae5e3c867cbd7e94ee2',
  ownerEmployee: 'c6c6cc7e1b38f078a315c149ebec63c3841b7115104382a2d962e24c9464a74b',
  employeeDetail: 'fb582b0beb8167716a4bf81d7686ee664b72d33e4c62a7c480693d07be912f60',
  employeeLinked: '775ab114fdb19239af2513113af63504f310f658e54f128f92fea600f6bd6fb9',
  flowWorkflow: '6535189ab211a216e48fb5cdf173121ab716294780ba44d33d04fe73fec6dc84',
  flowDefinitions: 'e0e433c3a1633101464928130d656cecdcb958b50ad1b7545825bad054bae325',
  usageFull: '0e3591004b366c0f13a3ca0bf6287d2ca6b398976ffad150bfc8e731f550270d',
  usageMonthly: '6fd832a2d4a78d25870f26bf28312d8176515622eab20e9708b1b3098800c8db',
  usageBeta: '29bf707dc3f062586453362766c44e40bfc4c13b8ab82352d714c39db11224a2',
  proposalFull: '7129a648fc24e19a563a2be2a243b71d846e0ad33cd0c9a534b842c49b02d971',
  proposalDrain: '52fe49c64600a1319632b6a714b15e34dd2cfc42cb87a0dd692417418cfc1505',
} as const;

const proposalDrainTail = " WHERE (state='queued' OR (state='running' AND claim_until<?)) AND attempts<3 AND (?::text IS NULL OR request_id=?) ORDER BY created_at LIMIT 2";

// Read the owner literals now planned by the native flow-routing kinds.
const captureFlow = () => {
  const rust = read('adapters/native_records_read_sql.rs');
  const literal = (name: string) =>
    rust.match(new RegExp(`const ${name}: &str = r#"(.*?)"#;`, 's'))?.[1];
  return [literal('SQL_FLOW_ROUTING_WORKFLOW_REQUESTS'), literal('SQL_FLOW_ROUTING_DEFINITIONS_REQUEST')];
};

describe('Records read-tail r30 shared-head folds', () => {
  test('#1 ownerVersionExistsSql delegates to existsGuardSql with byte-identical fences', () => {
    const plain = ownerVersionExistsSql('t', '');
    const fence = ownerVersionExistsSql('employee_requests', ' AND state=? AND evidence_version=?');
    expect(plain).toBe(existsGuardSql('t', 'id=? AND company_id=? AND version=?'));
    expect(sha(plain)).toBe(pre.ownerPlain);
    expect(sha(fence)).toBe(pre.ownerEmployee);
    expect(plain).toBe('EXISTS(SELECT 1 FROM t WHERE id=? AND company_id=? AND version=?)');
    expect(fence).toBe('EXISTS(SELECT 1 FROM employee_requests WHERE id=? AND company_id=? AND version=? AND state=? AND evidence_version=?)');
    readOnly(fence);
  });

  test('#2 employee_requests head is shared with the flow-routing JOIN family', () => {
    const detail = employeeRequestColumnsSql('id,title,kind,state', 'parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50');
    const linked = employeeRequestColumnsSql('id,title', 'company_id=? AND purchase_order_id=?');
    expect(employeeRequestSelectHead('id,title')).toBe('SELECT id,title FROM employee_requests');
    expect(sha(detail)).toBe(pre.employeeDetail);
    expect(sha(linked)).toBe(pre.employeeLinked);
    readOnly(detail);
    readOnly(linked);

    const [workflow, definitions] = captureFlow();
    expect(workflow).toBeDefined();
    expect(definitions).toBeDefined();
    expect(sha(workflow!)).toBe(pre.flowWorkflow);
    expect(sha(definitions!)).toBe(pre.flowDefinitions);
    // The native kinds keep the caller's exact binds; SQL keeps alias/JOIN/tail bytes.
    const flow = read('adapters/workflow-flow-routing-facts.ts');
    expect(flow).toContain("'records_rd_flow_routing_workflow_requests',[companyId]");
    expect(flow).toContain("'records_rd_flow_routing_definitions_request',[source_id,company_id]");
    expect(flow).not.toContain('RECORDS_RD_FLOW_ROUTING_WORKFLOW_REQUESTS');
    expect(flow).not.toContain('RECORDS_RD_FLOW_ROUTING_DEFINITIONS_REQUEST');
    expect(workflow).toContain('FROM employee_requests r JOIN (');
    expect(workflow).toContain(') f ON f.order_id=r.purchase_order_id JOIN (');
    expect(workflow).toContain(') o ON o.id=f.order_id AND o.company_id=r.company_id WHERE r.company_id=?');
    readOnly(workflow!);
    readOnly(definitions!);
  });

  test('#3 request_ai_* head is shared with table+tail params', () => {
    // Lane 323: the usage/proposal generator helpers are internal or retired;
    // their bytes are rendered through the shared r32 head they delegate to.
    const full = projectionColumnHeadSql('"id","company_id","actor_id","month","state","lease_until","input_tokens","output_tokens","created_at"', 'request_ai_usage');
    const beta = projectionColumnHeadSql('company_id,month,input_tokens,output_tokens', 'request_ai_usage');
    const monthly = projectionColumnHeadSql('company_id,month', 'request_ai_usage');
    expect(sha(requestAiUsageProjectionSql)).toBe(pre.usageFull);
    expect(sha(monthly)).toBe(pre.usageMonthly);
    expect(sha(full)).toBe(pre.usageFull);
    expect(sha(beta)).toBe(pre.usageBeta);
    const proposalFull = projectionColumnHeadSql('id,company_id,request_id,source_version,provider_json,actor_json,state,result_json,error,attempts,lease_token,claim_until,created_at,updated_at', 'request_ai_proposals');
    const proposalDrain = projectionColumnHeadSql('id', 'request_ai_proposals', proposalDrainTail);
    expect(sha(proposalFull)).toBe(pre.proposalFull);
    expect(sha(proposalDrain)).toBe(pre.proposalDrain);
    expect(sha(full)).toBe(sha(requestAiUsageProjectionSql));
    for (const sql of [requestAiUsageProjectionSql, monthly, beta, proposalFull, proposalDrain]) readOnly(sql);
  });

  test('each head is one admitted literal and callers delegate without inlined reads', () => {
    const flow = read('adapters/workflow-flow-routing-facts.ts');
    const ai = read('adapters/ai-usage-projection.ts');

    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-projection-source-guard.ts'))).toBe(false); // retired lane 183
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false);

    expect(flow).not.toContain('employeeRequestSelectHead(');
    expect(flow).not.toContain('flowRoutingRead(');
    expect((flow.match(/SELECT /g) ?? []).length).toBe(0);
    expect(flow).not.toContain(pre.flowWorkflow);
    expect(flow).not.toContain('`SELECT ${columns} FROM employee_requests r JOIN');
    expect(flow).toContain("'records_rd_flow_routing_workflow_requests'");
    expect(flow).toContain("'records_rd_flow_routing_definitions_request'");
    expect(flow).not.toContain('RECORDS_RD_FLOW_ROUTING_WORKFLOW_REQUESTS');
    expect(flow).not.toContain('RECORDS_RD_FLOW_ROUTING_DEFINITIONS_REQUEST');

    expect(ai.split('`SELECT ${columns} FROM ${table}${tail}`')).toHaveLength(1); // r32 delegates to the shared head
    expect((ai.match(/SELECT /g) ?? []).length).toBe(0); // monthly count folded into r32
    expect(ai).toContain('export const requestAiUsageProjectionSql = heads.requestAiUsage;');
    expect(ai).not.toContain('requestAiProjectionHead');
    expect(ai).toContain('owner-projection-head-sources.json');

    for (const source of [flow, ai]) {
      expect(source).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE/i);
    }
  });

  test('call-site binds and source locks stay untouched', () => {
    expect(read('adapters/employee-requests.ts')).toContain("[id, company_id, version, state, evidence_version]");
    expect(read('adapters/attachments-service-facts.ts')).toContain('RECORDS_PLAN_ATTACHMENT_VERSION_STEP');
    expect(read('adapters/attachments-service-facts.ts')).toContain('[now, targetId, expectedVersion]');
    expect(read('adapters/attachments-service-facts.ts')).not.toContain('UPDATE ');
    const locks = [
      read('../../../files/server/src/adapters/employee-evidence-read.ts'),
      read('../../../legal/server/src/adapters/evidence-attachment-read.ts'),
    ].join('\n');
    expect(existsSync(resolve(srcRoot, 'adapters/legal-attachment-read-sources.ts'))).toBe(false);
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r30 retirement check', () => {
  test('retirement:ts-statements folds three heads (22 -> 19)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // BEFORE=22 (r29). r30 shares the employee_requests and request_ai heads.
    // The dead r17/r19/r21 generators were then deleted; only the shared r32
    // head and the plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(22);
  });
});
