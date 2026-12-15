import { describe, it, expect, vi } from 'vitest';

// The TS createInboxApplication.inboxOperationalMetrics scope threading
// (pendingMetrics + unresolvedMetrics + holding-scoped failedMetrics) is
// retired with the Patch B deletion of application/inbox.ts +
// adapters/inbox.ts: the function has zero production callers, and the
// surviving metrics are the system-scoped native statements below (no
// caller-company or holding scope is threaded).
const calls: Array<{ company: string; input: Record<string, unknown> }> = [];
const statement = { tag: 'native-statement' };
vi.mock('../../../modules/collaboration/server/src/adapters/native-system-notification', () => ({
  nativeSystemNotificationStatement: vi.fn(async (
    _db: { prepare(sql: string): { bind(): unknown } },
    company: string,
    input: Record<string, unknown>,
  ) => {
    calls.push({ company, input });
    return statement;
  }),
}));
import {
  nativeInboxStatements,
  SYSTEM_COMPANY,
} from '../../../modules/collaboration/server/src/adapters/native-inbox-statements';

const db = { prepare: (_sql: string) => ({ bind: () => statement }) } as never;

describe('inbox operational metrics are system-scoped native statements', () => {
  it('sends pending metrics on the system route with no binds regardless of caller company', async () => {
    calls.length = 0;
    const reads = nativeInboxStatements(db, 'company-1');
    expect(await reads.pendingMetrics()).toBe(statement);
    expect(calls.map(c => c.input.kind)).toEqual(['inbox_pending_metrics']);
    expect(calls.map(c => JSON.parse(c.input.values_json as string))).toEqual([[]]);
    expect(calls.map(c => c.company)).toEqual([SYSTEM_COMPANY]);
  });

  it('sends unresolved metrics with exactly the caller types on the system route', async () => {
    calls.length = 0;
    const reads = nativeInboxStatements(db, 'company-1');
    expect(await reads.unresolvedMetrics(['notice', 'task'])).toBe(statement);
    expect(calls.map(c => c.input.kind)).toEqual(['inbox_unresolved_metrics']);
    expect(calls.map(c => JSON.parse(c.input.values_json as string))).toEqual([['notice', 'task']]);
    expect(calls.map(c => c.company)).toEqual([SYSTEM_COMPANY]);
  });
});
