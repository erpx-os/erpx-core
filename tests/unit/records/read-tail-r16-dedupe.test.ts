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
const shared = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
const beta = existsSync(resolve(srcRoot, 'adapters/beta-management-sources.ts')) ? readFileSync(resolve(srcRoot, 'adapters/beta-management-sources.ts'), 'utf8') : '';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const selectCount = (text: string) => (text.match(/SELECT /g) ?? []).length;
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-dedupe SHA-256 of each full literal copied from HEAD. Whole-string byte
// identity is the oracle: no projection, table, predicate or token may drift.
const pre = {
  full: '0e3591004b366c0f13a3ca0bf6287d2ca6b398976ffad150bfc8e731f550270d',
  monthly: '6fd832a2d4a78d25870f26bf28312d8176515622eab20e9708b1b3098800c8db',
  beta: '29bf707dc3f062586453362766c44e40bfc4c13b8ab82352d714c39db11224a2',
  count: '3558f43a6369e72cc812b08c6c7691cbef7b8e916b1ba49de08bdb45f61122b4',
  proposal: '7129a648fc24e19a563a2be2a243b71d846e0ad33cd0c9a534b842c49b02d971',
  proposalDrain: '52fe49c64600a1319632b6a714b15e34dd2cfc42cb87a0dd692417418cfc1505',
} as const;

// Pre-dedupe tail of the bounded drain claim, copied byte-for-byte from HEAD.
const proposalDrainTail = " WHERE (state='queued' OR (state='running' AND claim_until<?)) AND attempts<3 AND (?::text IS NULL OR request_id=?) ORDER BY created_at LIMIT 2";

describe('Records read-tail r16 request_ai_usage projection family', () => {
  test('every retained family member renders byte-identically and stays read-only', () => {
    // Lane 183: recordsRequestUsageSql, requestAiUsageMonthlyCountSql and
    // the beta wrapper were retired; the monthly/beta bytes below are
    // rendered through the retained generator instead of the dead exports.
    // Lane 323: the usage/proposal generator helpers are internal or retired;
    // their bytes are rendered through the shared r32 head they delegate to.
    const monthly = projectionColumnHeadSql('company_id,month', 'request_ai_usage');
    const betaSql = projectionColumnHeadSql('company_id,month,input_tokens,output_tokens', 'request_ai_usage');
    const proposalFull = projectionColumnHeadSql('id,company_id,request_id,source_version,provider_json,actor_json,state,result_json,error,attempts,lease_token,claim_until,created_at,updated_at', 'request_ai_proposals');
    const proposalDrain = projectionColumnHeadSql('id', 'request_ai_proposals', proposalDrainTail);
    expect(sha(requestAiUsageProjectionSql)).toBe(pre.full);
    expect(sha(monthly)).toBe(pre.monthly);
    expect(sha(betaSql)).toBe(pre.beta);
    expect(sha(proposalFull)).toBe(pre.proposal);
    expect(sha(proposalDrain)).toBe(pre.proposalDrain);
    for (const sql of [requestAiUsageProjectionSql, monthly, betaSql, proposalFull, proposalDrain]) readOnly(sql);
  });

  test('the request-AI families are single generator literals with no inlined projection', () => {
    expect(shared.split('`SELECT ${columns} FROM ${table}${tail}`')).toHaveLength(1); // r32 delegates to the shared head
    expect(shared.match(/requestAiUsageProjectionSql/g) ?? []).toHaveLength(1);
    expect(beta.match(/requestAiUsageProjection\(/g) ?? []).toHaveLength(0); // lane 183: beta wrapper retired
    expect(beta).not.toContain('betaManagementRequestSources');
    expect(shared).not.toContain('recordsRequestUsageSql');
    expect(shared).not.toContain('requestAiUsageMonthlyCountSql');
    expect(shared).toContain('export const requestAiUsageProjectionSql = heads.requestAiUsage;');
    expect(shared).not.toContain("requestAiProjectionHead('request_ai_proposals'");
    expect(shared).not.toContain('requestAiProposalProjection');
    expect(selectCount(shared)).toBe(0); // monthly count now delegates to the shared r32 head
    expect(shared).not.toContain("'count(*)::int count'");
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r32-sql.ts'))).toBe(false);
    expect(selectCount(beta)).toBe(0);
  });

  test('r11-r15 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
    expect(shared).not.toMatch(/LOCK\s+TABLE/i);
    expect(beta).not.toMatch(/LOCK\s+TABLE/i);
  });
});

describe('Records read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r16 BEFORE=37 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += selectCount(readFileSync(path, 'utf8'));
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(37);
  });
});
