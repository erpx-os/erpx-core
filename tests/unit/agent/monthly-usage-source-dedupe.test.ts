import { describe, expect, it } from 'vitest';
import { readFile } from 'node:fs/promises';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');

/** Verbatim pre-dedupe monthly-usage column projection (records ↔ finance). */
const monthlyUsageCols = "SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')";

describe('Agent read-tail r8 monthly-usage source dedupe', () => {
  it('retires the TS monthly-usage helper; the projection is authored once in Rust', async () => {
    await expect(src('adapters/agent-monthly-usage-source.ts')).rejects.toThrow();
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(monthlyUsageCols);
  });

  it('retires the records and finance agent-usage adapters; the shared core stays authored once', async () => {
    await expect(src('adapters/records-ai-quota.ts')).rejects.toThrow();
    await expect(src('adapters/finance-ai-quota-sources.ts')).rejects.toThrow();
    await expect(src('public/finance-ai-quota-sources.ts')).rejects.toThrow();
  });

  it('renders the exact pre-dedupe statement text for every caller in the Rust registry', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(`${monthlyUsageCols} AS month FROM ai_workspace_turns`);
    expect(registry).toContain(`${monthlyUsageCols} AS month FROM (SELECT`);
  });

  it('leaves the distinct translation guard untouched', async () => {
    const assistant = await src('adapters/workspace-assistant.ts');
    // The translation guard delegates with the closed `calls` alias.
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
  });
});
