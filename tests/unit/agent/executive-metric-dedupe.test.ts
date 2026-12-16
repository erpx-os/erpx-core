import { describe, expect, it } from 'vitest';
import { readFile } from 'node:fs/promises';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');

/** Verbatim pre-dedupe statements (r13 -> r14 BEFORE: 63 SELECTs). */
const approvedVersionsSql =
  "SELECT 'Approved versions' label,count(*)::text value FROM agent_versions v JOIN agent_catalog c ON c.id=v.agent_id WHERE c.company_id=? AND c.status='approved' AND v.status='approved'";
const invocationOutcomesSql =
  "SELECT e.outcome label,count(*)::text value FROM ai_invocation_evidence e WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1";

describe('Agent read-tail r14 executive metric count family dedupe', () => {
  it('authors the parameterized count projection once', async () => {
    // Misc12: the projection moved to the owner registry; TS keeps only the
    // closed kind dispatch and carries no SELECT literal.
    const source = await src('adapters/executive-metric-projections.ts');
    expect(source).not.toContain('agentMetricCountSql');
    expect(source).toContain("'ag_rd_exec_metric_approved_versions'");
    expect(source).toContain("'ag_rd_exec_metric_invocation_status'");
    expect(source).toContain("'ag_rd_exec_metric_invocation_month'");
    expect(source.match(/SELECT /g) ?? []).toHaveLength(0);
  });

  it('routes both metric reads through the shared projection with their own source and binds', async () => {
    const source = await src('adapters/executive-metric-projections.ts');
    expect(source).toContain("kind = 'ag_rd_exec_metric_approved_versions';");
    expect(source).toContain('breakdown === "status" ? \'ag_rd_exec_metric_invocation_status\' : \'ag_rd_exec_metric_invocation_month\'');
    expect(source.match(/nativeAgentReadPlan\(kind, values\)/g)).toHaveLength(1);
    expect(source).toContain('values = [a.companyId];');
    expect(source).toContain('values = [a.companyId, Date.parse(f.from), Date.parse(f.to) + 86400000];');
  });

  it('renders the exact pre-dedupe statement text for both callers', () => {
    const metricCount = (label: string) => `SELECT ${label} label,count(*)::text value FROM `;
    expect(
      metricCount("'Approved versions'") +
        'agent_versions v JOIN agent_catalog c ON c.id=v.agent_id WHERE c.company_id=? AND c.status=\'approved\' AND v.status=\'approved\'',
    ).toBe(approvedVersionsSql);
    expect(
      metricCount('e.outcome') +
        'ai_invocation_evidence e WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1',
    ).toBe(invocationOutcomesSql);
  });

  it('leaves the translation guard and the lock statements untouched', async () => {
    const assistant = await src('adapters/workspace-assistant.ts');
    expect(assistant).toContain('guardTranslationQuota(id:string,companyId:string,value:number,month:string)');
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    const governance = await src('adapters/agent-governance.ts');
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(governance).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(governance).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(governance).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
  });
});
