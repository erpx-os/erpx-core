import { describe, expect, it } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { nativeAgentGuard } from '../../../modules/agent/server/src/adapters/native-agent-read';
import { collaborationAgentSources } from '@erpx/agent-server/adapters/collaboration-agent-sources';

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

const oracle = {
  f3Rate: '(SELECT count(*) FROM ai_workspace_turns WHERE company_id=? AND created_at>?)<20',
};


describe('Agent read-tail r24 dedupe (BEFORE=53)', () => {
  it('f1: the retired assistant quota SQL module is gone; guards delegate to native kinds', async () => {
    await expect(src('adapters/assistant-quota-sql.ts')).rejects.toThrow();
  });

  it('f1: workspace quota guards delegate to native kinds with 9 binds in order; guided-intake quota adapter is retired', async () => {
    const assistant = await src('adapters/workspace-assistant.ts');
    await expect(src('adapters/collaboration-guided-intake-quota.ts')).rejects.toThrow();
    expect(assistant).toContain("'ag_guard_workspace_assistant_quota'");
    expect(assistant).toContain('[companyId,value,companyId,value2,companyId,value2,companyId,value2,companyId]');
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain('[companyId,value,companyId,month,companyId,month,companyId,month,companyId]');
    expect(assistant).not.toContain('assistantQuotaSql');
  });

  it('f2: the records quota adapter is retired; the collaboration guard delegates to native kinds', async () => {
    await expect(src('adapters/records-ai-quota.ts')).rejects.toThrow();
    const db = {} as never;
    expect((collaborationAgentSources(db).guardQuota('u', 'quota', 'c', 'm', 'c2', 'm2', 'c3', 'm3', 'c4', 'c5', 1, 'u2', 2, 3, 4) as unknown as { __nativeWrite: boolean }).__nativeWrite).toBe(true);
    const helper = await src('adapters/collaboration-agent-sources.ts');
    expect(helper).toContain("'ag_guard_collaboration_agent_quota'");
    expect(helper).not.toContain('recordsQuotaCountSql');
  });

  it('f3: the retired turn-count guard SQL is gone; guards delegate to native kinds', async () => {
    await expect(src('adapters/executive-generation-quota.ts')).rejects.toThrow();
    const db = {} as never;
    const guard = nativeAgentGuard('ag_guard_assistant_rate', 'id', 'assistant-rate', ['c', 42], db, 'c') as unknown as { __nativeWrite: boolean; values?: unknown[] };
    expect(guard.__nativeWrite).toBe(true);
    expect(guard.values).toBeUndefined();
    await expect(src('adapters/operations-guided-intake-facts.ts')).rejects.toThrow();
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('ag_guard_assistant_rate');
    expect(registry).toContain('ag_guard_executive_generation_quota');
    expect(registry).toContain(oracle.f3Rate);
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 53 to 1', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(1);
  });
});
