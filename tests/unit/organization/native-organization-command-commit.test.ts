import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, it, expect } from 'vitest';

const src = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');

const adapter = (name: string): string =>
  src(`../../../modules/organization/server/src/adapters/${name}.ts`);

const commit = src('../../../modules/organization/server/src/adapters/native-organization-command.ts');
const route = src('../../../modules/organization/server/src/adapters/organization_owner_write_http.rs');
const ledger = src('../../../modules/organization/server/src/adapters/organization_owner_write.rs');

/** The five reachable owner adapters that previously invoked executeCommand. */
const sites = [
  'organization',
  'department-authority',
  'staff-defaults',
  'organization-drafts',
  'company-business-acceptance',
];

const index = (source: string, pattern: RegExp | string): number => {
  const at = typeof pattern === 'string' ? source.indexOf(pattern) : source.search(pattern);
  if (at < 0) throw new Error(`missing ${pattern}`);
  return at;
};

describe('native Organization caller ledger', () => {
  it('removes every reachable TypeScript executeCommand writer', () => {
    for (const name of sites) {
      const source = adapter(name);
      expect(source, name).not.toMatch(/\bexecuteCommand\s*\(/);
      expect(source, name).toContain('nativeOrganizationCommandCommit(');
      expect(source, name).toContain("from './native-organization-command'");
    }
    expect(commit).not.toMatch(/\bexecuteCommand\s*\(/);
    expect(commit).toMatch(/import \{ replayCommand \} from ['"]@erpx\/workflow-server\/public\/commands['"]/);
  });

  it('keeps replay, purchase guards and effect order ahead of the native receipt', () => {
    expect(commit).toMatch(/replayCommand<Result>\(db, actor, key, operation, recordId, input\)/);
    for (const field of [
      'actor: actor.userId',
      'assignment: actor.assignmentId',
      'role: actor.role',
      'authority: actor.authority',
      'company: actor.companyId',
      'operation,',
      'recordId,',
      'input,',
    ]) expect(commit).toContain(field);

    const guards = index(commit, /workContextGuards\(db, actor, key\)/);
    const iam = index(commit, /iamMutationGuards\(db, actor, key\)/);
    const assignment = index(commit, /workflowAssignmentGuard\(db, actor, key\)/);
    const effects = index(commit, /\.\.\.effects/);
    const boundary = index(commit, /\.\.\.\(boundary\?\.after \?\? \[\]\)/);
    const receipt = index(commit, /nativeOrganizationCommandReceipt\(actor, key, Date\.now\(\), \{/);
    const clear = index(commit, /clearWorkflowCommandAssertions\(db, key\)\.run\(\)/);
    expect(guards).toBeLessThan(iam);
    expect(iam).toBeLessThan(assignment);
    expect(assignment).toBeLessThan(effects);
    expect(effects).toBeLessThan(boundary);
    expect(boundary).toBeLessThan(receipt);
    expect(receipt).toBeLessThan(clear);
    expect(commit).toContain('boundary?.observe?.(results)');
    expect(commit).toMatch(/typeof candidate\.run === 'function'/);
    expect(commit).toMatch(/await db\.batch\(sql\)/);
  });

  it('posts only the bounded caller envelope with the owner context headers', () => {
    expect(commit).toContain('nativeOrganizationCommandReceipt');
    expect(commit).toContain("kind: 'command.receipt'");
    for (const header of [
      "'x-erpx-context-company': actor.companyId",
      "'x-erpx-context-user': actor.userId",
      "'x-erpx-context-assignment': actor.assignmentId",
      "'idempotency-key': key",
    ]) expect(commit).toContain(header);
    for (const field of [
      'operation: receipt.operation',
      'recordId: receipt.recordId',
      'requestHash: receipt.requestHash',
      'result: receipt.result',
      'authority: receipt.authority',
    ]) expect(commit).toContain(field);
    expect(commit).toContain('/organization/owner-write');
    expect(commit).toMatch(/64 \* 1024/);
    expect(commit).toMatch(/16 \* 1024/);
    expect(commit).toMatch(/> 256 \* 1024/);
    expect(commit).toMatch(/\^\[0-9a-f\]\{64\}\$/);
    expect(commit).toMatch(/ERPX_NATIVE_ORGANIZATION_CONFIG/);
    expect(commit).toMatch(/NATIVE_ORGANIZATION_COMMAND_UNAVAILABLE/);
    expect(commit).toMatch(/NATIVE_ORGANIZATION_COMMAND_CONFIGURATION_INVALID/);
  });

  it('admits one all-or-none bounded envelope before any owner I/O', () => {
    expect(ledger).toMatch(/pub struct CallerReceiptEnvelope/);
    expect(ledger).toMatch(/#\[serde\(rename_all = "camelCase", deny_unknown_fields\)\]/);
    expect(ledger).toMatch(/pub fn admit_caller_receipt/);
    expect(ledger).toMatch(/> 64 \* 1024/);
    expect(ledger).toMatch(/> 16 \* 1024/);
    expect(route).toMatch(/pub envelope: Option<CallerReceiptEnvelope>/);
    expect(route).toMatch(/const BODY_LIMIT: usize = 256 \* 1024/);
    expect(route).toMatch(/admit_caller_receipt\(&envelope\)/);
    expect(route).toMatch(/command\.envelope\.take\(\)\.ok_or_else\(malformed\)\?/);
    expect(route).toMatch(/COMMAND_RECEIPT/);
    expect(route).toMatch(/command\.envelope\.is_some\(\)/);
    expect(route).toMatch(/statement_supported\(&command\.kind\)/);
    expect(route).toMatch(/command\.statement_mode\(\)/);
    expect(index(route, /command\.statement_mode\(\)/)).toBeLessThan(index(route, /envelope\.take\(\)/));
  });

  it('writes only the caller ledger in one serializable native unit', () => {
    for (const table of ['command_receipts', 'audit_events', 'outbox_events'])
      expect(ledger).toContain(`INSERT INTO ${table}`);
    expect(ledger).toMatch(/ON CONFLICT\(command_id\) DO UPDATE SET command_id=excluded\.command_id/);
    expect(ledger).toMatch(/RETURNING request_hash/);
    expect(ledger).toMatch(/stored != request_hash/);
    expect(ledger).toMatch(/IDEMPOTENCY_CONFLICT/);
    expect(ledger).toMatch(/if kind == COMMAND_RECEIPT/);
    expect(ledger).toMatch(/rows: 0/);
    expect(ledger).toMatch(/sql\(COMMAND_RECEIPT\)\.is_none\(\)/);
    expect(ledger).toMatch(/SHOW transaction_isolation/);
    expect(ledger).toMatch(/serializable/);
    const callerLedger = ledger.slice(
      index(ledger, 'async fn ledger_caller'),
      index(ledger, '/// Execute one allow-listed owner write'),
    );
    expect(callerLedger.match(/INSERT INTO/g)?.length).toBe(3);
    for (const forbidden of ['organization_nodes', 'organization_drafts', 'authority_seats'])
      expect(callerLedger).not.toContain(forbidden);
  });
});
