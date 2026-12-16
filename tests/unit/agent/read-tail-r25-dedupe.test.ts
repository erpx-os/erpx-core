import { describe, expect, it } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { collaborationAiSources } from '@erpx/agent-server/adapters/collaboration-ai-sources';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');

async function agentSelectCount(dir: URL): Promise<number> {
  let total = 0;
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const child = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
    if (entry.isDirectory()) total += await agentSelectCount(child);
    else if (entry.name.endsWith('.ts')) {
      total += ((await readFile(child, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  }
  return total;
}

/** Byte oracles captured from the pre-dedupe (BEFORE=49) code at runtime. */
const collabOracle =
  '(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?) + (SELECT count(*) FROM (SELECT company_id,month FROM expense_ai_usage UNION ALL SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE \'UTC\',\'YYYY-MM\') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE \'UTC\',\'YYYY-MM\') AS month FROM (SELECT "company_id","created_at" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=? AND month=?) < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100) AND (SELECT count(*) FROM social_ai_usage WHERE company_id=? AND state=\'reserved\' AND lease_until>?)<? AND (SELECT count(*) FROM social_ai_usage WHERE actor_id=? AND created_at>?)<?';
const execOracle =
  '(SELECT count(*) FROM executive_generation_jobs WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM ai_workspace_turns WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage) calls WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)';


describe('Agent read-tail r25 dedupe (BEFORE=49)', () => {
  it('the retired monthly-union count modules are gone; guards delegate to native kinds', async () => {
    await expect(src('adapters/read-tail-r25-source-sql.ts')).rejects.toThrow();
    await expect(src('adapters/read-tail-r19-source-sql.ts')).rejects.toThrow();
  });

  it('collaboration AI sources delegates the fixed guard to the native registry', async () => {
    const adapter = await src('adapters/collaboration-ai-sources.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(adapter).not.toMatch(/SELECT /);
    expect(adapter).toContain("'ag_guard_collaboration_ai_quota'");
    expect(registry.replaceAll('\\"', '"')).toContain(collabOracle);
    const db = {} as never;
    expect((collaborationAiSources(db).guardQuota('id', 'quota', 'c', 'm', 'c2', 'm2', 'c3', 'c4', 1, 'u', 2, 3, 4) as unknown as { __nativeWrite: boolean }).__nativeWrite).toBe(true);
  });

  it('executive generation quota TS adapter is retired; the native registry owns the fixed guard', async () => {
    await expect(src('adapters/executive-generation-quota.ts')).rejects.toThrow();
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('ag_guard_executive_generation_quota');
    expect(registry).toContain(execOracle);
  });

  it('pool-member pair is derived from the one authored head, preserving the p.id witness bytes', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const registry = await src('adapters/native_read_sql.rs');
    const authored = 'EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL)';
    const preDedupeById = 'EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=p.id AND m.user_id=? AND m.revoked_at IS NULL)';
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toMatch(/SELECT 1 FROM agent_pool_members m WHERE m\.pool_id=/);
    expect(registry).toContain(authored);
    expect(registry).toContain(preDedupeById);
    expect(gov).toContain("'ag_guard_default_policy'");
    expect(gov).toContain("'ag_guard_approved_policy'");
  });

  it('read planning is owned by the one canonical native-read-plan helper', async () => {
    const helper = await src('adapters/native-read-plan.ts');
    const readBridge = await src('adapters/native-agent-read.ts');
    const writeBridge = await src('adapters/native-owner-write.ts');
    expect(helper).toContain('planNativeAgentRead');
    expect(helper).toContain('/agent/read-plan');
    expect(readBridge).toContain('planNativeAgentRead');
    expect(writeBridge).toContain('planNativeAgentRead');
    expect(readBridge).not.toContain('/agent/read-plan');
    expect(writeBridge).not.toContain('/agent/read-plan');
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 49 to 0', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(0);
  });
});
