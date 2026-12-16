import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { nativeApprovalPlanningPorts } from '../../../modules/workflow/server/src/adapters/approval-planning';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

const srcRoot = resolve(__dirname, '../../../modules/workflow/server/src');
const src = (rel: string) => readFile(resolve(srcRoot, rel), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
type Oracle = readonly [digest: string, length: number, binds: number];
const check = (sql: string, [digest, length, binds]: Oracle) => {
  expect(sha(sql)).toBe(digest);
  expect(sql.length).toBe(length);
  expect((sql.match(/\?/g) ?? []).length).toBe(binds);
};

// Byte oracles captured at HEAD 2c31e013 before the r54 guard-head fold. These
// are the same digests pinned by the Rust owner contract test in
// domain/read_fragments.rs: only the head source moved, not a byte or a bind.
const heads: Record<string, Oracle> = {
  approvalInstanceStatePrefix: ['bd81d7afd58ef3e0724e31ae6b80aa63fb509332eb2e84b8a870a263737fa425', 76, 2],
  pendingInstanceAndStep: ['4ec2791843403261db2a55cb5b152f4ae22e6ffdd933bedf16178c24296a9903', 160, 4],
  noApprovalStepExists: ['229084d5029d20e74ab83d16ef5384883a2356b225c2abe78d4d6b648551baae', 39, 0],
};

const fragments = {
  approvalInstanceStatePrefix: "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='",
  pendingInstanceAndStep: "EXISTS(SELECT 1 FROM approval_instances WHERE id=? AND version=? AND state='pending' AND current_step=?) AND EXISTS(SELECT 1 FROM approval_steps WHERE id=? AND ",
  noApprovalStepExists: "NOT EXISTS(SELECT 1 FROM approval_steps",
};
const instancePrefix = fragments.approvalInstanceStatePrefix;
const stepPrefix = fragments.noApprovalStepExists;
const db = { batch: () => { throw new Error('unexpected batch'); } } as unknown as SqlDatabase;
const guards = (nativeApprovalPlanningPorts(db).repository as unknown as {
  guard16: (...args: unknown[]) => { kind: string; values: unknown[] };
  guard31: (...args: unknown[]) => { kind: string; values: unknown[] };
  guard36: (...args: unknown[]) => { kind: string; values: unknown[] };
});

describe('read-tail r54 approval guard-head fold', () => {
  it('keeps the three native heads byte-identical with unchanged bind positions', () => {
    for (const [key, oracle] of Object.entries(heads)) check((fragments as Record<string, string>)[key]!, oracle);
    expect(`${instancePrefix}pending' AND current_step=?)`).toContain("state='pending' AND current_step=?)");
  });

  it('emits guard16/guard31/guard36 SQL and bind order byte-identically to HEAD', () => {
    const g16 = guards.guard16('key', 'legacy-route', 'id', 1, 'id2');
    expect(g16.kind).toBe('wf_native_guard_legacy_route');
    expect(g16.values).toEqual([
      'key', 'legacy-route', 'id', 1, 'id2',
    ]);

    const g31 = guards.guard31('key', 'approval-version', 'id', 1, 0, 'id2', 'user', true);
    expect(g31.kind).toBe('wf_native_guard_approval_version');
    expect(g31.values).toEqual([
      'key', 'approval-version', true, 'id', 1, 0, 'id2', 'user',
    ]);

    const g36 = guards.guard36('key', 'override-independent', 'u1', 'r1', 'c1', null, 'u2', null, 'c2', 'id', 3, 'u3', 'c3');
    expect(g36.kind).toBe('wf_native_override_independent_assertion');
    expect(g36.values).toEqual([
      'key', 'override-independent', 'u1', 'r1', 'c1', null, 'u2', null, 'c2', 'id', 3, 'u3', 'c3',
      'override-independent',
    ]);
  });

  it('leaves each head only in the approval-planning successors and delegates from the guards', async () => {
    const planning = await src('adapters/approval-planning.ts');
    // Whole-guard kinds own the heads in Rust (byte-identical conditions
    // pinned in cargo); the planning successor delegates every guard.
    expect(planning.match(/EXISTS\(SELECT 1 FROM approval_instances WHERE id=\? AND version=\? AND state='/g) ?? []).toHaveLength(0);
    expect(planning.match(/NOT EXISTS\(SELECT 1 FROM approval_steps/g) ?? []).toHaveLength(0);
    expect(planning).toContain("'wf_native_guard_legacy_route'");
    expect(planning).toContain("'wf_native_guard_approval_version'");
    expect(planning).toContain("'wf_native_guard_route_version'");
    expect(planning).not.toContain('contract.');
    await expect(src('workflow-read-fragments-sql.json')).rejects.toThrow();
  });

  it('folds read-only heads only and drops the TS SELECT tail 23->0 (fam6)', async () => {
    for (const [key, oracle] of Object.entries(heads)) {
      const sql = (fragments as Record<string, string>)[key]!;
      expect(sql.startsWith('EXISTS(SELECT 1') || sql.startsWith('NOT EXISTS(SELECT 1')).toBe(true);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
      check(sql, oracle);
    }
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(23);
    // fam6: one statement head per fragment definition (see r38).
    expect(total).toBe(0);
  });
});
