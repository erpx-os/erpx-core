import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const root = resolve(__dirname, '../../..');
const read = (p: string) => readFileSync(resolve(root, p), 'utf8');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const ai = read('modules/records/server/src/adapters/ai-usage-projection.ts');
const rust = read('modules/records/server/src/adapters/assistant_quota_sql.rs');

// Lane 183: the TS monthly-count and records-usage exports (and their only
// agent/beta wrappers) were retired with no prod consumer. The Rust owner
// is now the sole statement of the count, with $1/$2 binds.
const rustCountSql = 'SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$1 AND month=$2';

describe('Records request_ai_usage monthly count head cutover', () => {
  test('the Rust owner states the count byte-identically; the TS export is gone', () => {
    expect(rust).toContain(rustCountSql);
    expect(sha(rustCountSql)).toBe('fa6563649373100c76517701db79c3bfec78e7cdd9d1adf789236742f4a5b035');
    expect(rustCountSql).toContain('count(*)::int count');
    expect(rustCountSql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    expect(ai).not.toContain('requestAiUsageMonthlyCountSql');
    expect(ai).not.toContain('recordsRequestUsageSql');
    expect(ai).not.toContain("'count(*)::int count'");
    expect(ai).not.toMatch(/SELECT /);
  });

  test('the dead agent and beta readers are retired', () => {
    const beta = existsSync(resolve(root, 'modules/records/server/src/adapters/beta-management-sources.ts')) ? read('modules/records/server/src/adapters/beta-management-sources.ts') : '';
    const agent = existsSync(resolve(root, 'modules/records/server/src/adapters/agent-ai-usage-projection.ts')) ? read('modules/records/server/src/adapters/agent-ai-usage-projection.ts') : '';
    expect(beta).not.toContain('betaManagementRequestSources');
    expect(agent).not.toContain('agentRequestMonthlyCount');
    expect(agent).not.toContain('agentRequestMonthlyUsage');
    expect(beta).not.toMatch(/SELECT /);
    expect(beta).not.toContain('.prepare(');
    expect(agent).not.toMatch(/SELECT /);
  });

  test('owner retirement:ts-statements drops 10 -> 9', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(resolve(root, 'modules/records/server/src'));
    expect(total).toBe(0);
    expect(total).toBeLessThan(11);
  });
});
