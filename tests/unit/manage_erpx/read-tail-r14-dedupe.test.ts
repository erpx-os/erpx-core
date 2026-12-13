import { describe, it, expect, vi } from 'vitest';
import { access, readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';

vi.mock('server-only', () => ({}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const srcDir = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);
const sha256 = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

async function tsSources(dir: URL): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const url = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
    if (entry.isDirectory()) out.push(...(await tsSources(url)));
    else if (entry.name.endsWith('.ts')) out.push(await readFile(url, 'utf8'));
  }
  return out;
}

/** Parse the TS closed kind-to-bind-count map, resolving its local aliases. */
async function tsBindCounts(): Promise<Map<string, number>> {
  const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
  const aliases = new Map<string, string>();
  for (const m of client.matchAll(/const (ME_[A-Z_]+) =\s*'([^']+)'/g)) aliases.set(m[1], m[2]);
  const counts = new Map<string, number>();
  for (const m of client.matchAll(/\['([a-z_]+)',\s*(\d+)\]/g)) counts.set(m[1], Number(m[2]));
  for (const m of client.matchAll(/\[(ME_[A-Z_]+),\s*(\d+)\]/g)) {
    const kind = aliases.get(m[1]);
    expect(kind, m[1]).toBeTruthy();
    counts.set(kind!, Number(m[2]));
  }
  return counts;
}

/** Parse kind -> bind_count from every Rust owner registry block. */
async function rustBindCounts(): Promise<Map<string, number>> {
  const counts = new Map<string, number>();
  for (const file of ['native_owner_read_sql.rs', 'native_owner_guard_sql.rs', 'native_owner_lock_sql.rs']) {
    const rust = await readFile(adapter(file), 'utf8');
    for (const block of rust.split(/pub const ME_/).slice(1)) {
      const kind = block.match(/=\s*\n?\s*"([a-z_]+)"/)?.[1];
      if (!kind || !kind.startsWith('manage_')) continue;
      const binds = block.match(/bind_count:\s*(\d+)/)?.[1];
      // The first `bind_count:` after a kind constant belongs to that kind's
      // statement struct; test-only assertions further down carry no kind.
      if (binds !== undefined && !counts.has(kind)) counts.set(kind, Number(binds));
    }
  }
  return counts;
}

/** Byte-identical retired Company provisioning attachment-owner row. */
const ATTACH_OWNER =
  'SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM company_provisioning WHERE company_id=? AND company_id=?';

describe('manage_erpx Company provisioning attachment-owner read (r14)', () => {
  it('owns the byte-identical two-bind statement in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${ATTACH_OWNER}"`);
    expect(rust).toContain('ME_RD_COMPANY_PROVISIONING_ATTACHMENT_OWNER');
    expect(ATTACH_OWNER).toHaveLength(133);
    expect(sha256(ATTACH_OWNER)).toBe('d2bc44b047d326062376af03242d8842d219ce6797514c4cfc204eacfe786961');
    expect(ATTACH_OWNER.match(/\?/g)).toHaveLength(2);
  });

  it('cuts the finance attachment fact to the native kind with no emitted SQL', async () => {
    const facts = await readFile(adapter('attachments-finance-facts.ts'), 'utf8');
    expect(facts).toContain(
      "nativeManageOwnerReadFirst<Row>('manage_rd_company_provisioning_attachment_owner',[facts.targetId,facts.companyId],db)",
    );
    expect(facts).not.toContain('SELECT ');
    expect(facts).not.toContain('FROM company_provisioning');
    expect((await tsBindCounts()).get('manage_rd_company_provisioning_attachment_owner')).toBe(2);
  });
});

/** Byte-identical retired current-assignment probes (plain/hr/authority). */
const CURRENT = [
  ['manage_rd_attachment_current_plain', 'SQL_ATTACHMENT_CURRENT_PLAIN', 19, 1154, '16f054a1c0db37ea50c4c715ba46a251787b26e2117013213363c2b56bb3fedb'],
  ['manage_rd_attachment_current_hr', 'SQL_ATTACHMENT_CURRENT_HR', 23, 2233, '0c383ccf8c99b7d313f8d825d52b1e3eadf52122ead5f488a7cabd366a03dfb8'],
  ['manage_rd_attachment_current_authority', 'SQL_ATTACHMENT_CURRENT_AUTHORITY', 25, 1400, '044ee8ff82d257d4f002404f5109ea827d842747a4b5b41dcee1d14423097291'],
  ['manage_rd_attachment_current_authority_hr', 'SQL_ATTACHMENT_CURRENT_AUTHORITY_HR', 29, 2479, '5eb5a14399822e0f2639ff17ed809b9265852538abc01d3dd9dc2dc0ec478149'],
] as const;

describe('manage_erpx attachment current-assignment probe family (r14)', () => {
  it('owns all four byte-pinned probe literals in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const [kind, name, binds, length, sha] of CURRENT) {
      const sql = rust.match(new RegExp(`const ${name}: &str = r#"([\\s\\S]*?)"#;`))?.[1];
      expect(sql, name).toBeTruthy();
      expect(sql).toHaveLength(length);
      expect(sha256(sql!)).toBe(sha);
      expect(sql!.match(/\?/g)).toHaveLength(binds);
      expect(sql!.startsWith('SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE ')).toBe(true);
      expect(rust).toContain(`"${kind}"`);
      expect(rust).toContain(`bind_count: ${binds}`);
      expect((await tsBindCounts()).get(kind)).toBe(binds);
    }
  });

  it('keeps the caller kind selection and bind prefix on the native client', async () => {
    const reader = await readFile(adapter('company-provisioning-attachment-read.ts'), 'utf8');
    for (const [kind] of CURRENT) expect(reader).toContain(`'${kind}'`);
    expect(reader).toContain('[actor.companyId,actor.branchId,actor.departmentId,...currentScope.args]');
    expect(reader).not.toContain('workforce_actor_scope WHERE');
    expect(reader).not.toContain('iam_assignment_active(');
    expect(reader).not.toMatch(/\.prepare\(/);
  });
});

/** Byte-identical retired open-invitation guard predicate. */
const INVITATION_OPEN =
  'EXISTS(SELECT 1 FROM beta_team_invitations WHERE id=? AND email=? AND accepted_user_id IS NULL AND revoked_at IS NULL AND expires_at>?)';

describe('manage_erpx open-invitation guard (r14)', () => {
  it('owns the byte-identical predicate in the Rust guard registry only', async () => {
    const rust = await readFile(adapter('native_owner_guard_sql.rs'), 'utf8');
    expect(rust).toContain(`"${INVITATION_OPEN}"`);
    expect(rust).toContain('ME_GD_INVITATION_OPEN');
    expect(INVITATION_OPEN).toHaveLength(135);
    expect(sha256(INVITATION_OPEN)).toBe('93c0baecde8ddb2d5140308a2077a8b2536233b73137e6139d57090d81cf081f');
    expect(INVITATION_OPEN.match(/\?/g)).toHaveLength(3);
  });

  it('cuts the beta-team guard caller to the native kind with the same bind order', async () => {
    const team = await readFile(adapter('beta-team.ts'), 'utf8');
    expect(team).toContain("'manage_guard_invitation_open'");
    expect(team).toContain('[id, value2, now]');
    expect(team).not.toContain('EXISTS(SELECT 1 FROM beta_team_invitations');
    expect(team).not.toContain('betaTeamInvitations');
    expect((await tsBindCounts()).get('manage_guard_invitation_open')).toBe(3);
  });
});

describe('manage_erpx beta_policy share lock composition cutover (r14)', () => {
  it('keeps the lock Rust-owned and publicly re-exported, never in the TS client map', async () => {
    const lock = await readFile(adapter('native_owner_lock_sql.rs'), 'utf8');
    expect(lock).toContain('"LOCK TABLE beta_policy IN SHARE MODE"');
    expect(lock).toContain('ME_LK_BETA_POLICY_SHARE');
    const pubMod = await readFile(new URL('../../../modules/manage-erpx/server/src/public/mod.rs', import.meta.url), 'utf8');
    expect(pubMod).toContain('ME_LK_BETA_POLICY_SHARE');
    expect(pubMod).toContain('owner_lock_statement');
    const http = await readFile(adapter('owner_write_http.rs'), 'utf8');
    expect(http).toContain('"manage_lock_beta_policy_share"');
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    expect(client).not.toContain('manage_lock_beta_policy_share');
    expect((await tsBindCounts()).has('manage_lock_beta_policy_share')).toBe(false);
  });
});

describe('manage_erpx owner bind-count parity and SQL-free TypeScript (r14)', () => {
  it('keeps every TS-planned kind registered in Rust with the same bind count', async () => {
    const ts = await tsBindCounts();
    const rust = await rustBindCounts();
    expect(ts.size).toBeGreaterThan(0);
    for (const [kind, binds] of ts) {
      expect(rust.get(kind), kind).toBe(binds);
      expect(binds).toBeGreaterThanOrEqual(0);
    }
    // The Rust read registry stays closed at 18 kinds; the beta_policy lock
    // is composition-direct and intentionally absent from the TS map.
    const reads = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(reads.match(/pub const ME_RD_/g)).toHaveLength(18);
    expect(rust.get('manage_lock_beta_policy_share')).toBe(0);
  });

  it('leaves zero literal SELECT and zero statement preparation in the owner', async () => {
    // The full AST execution audit for this owner is covered by
    // read-tail-r7-retirement.test.ts; this owner-local scan stays fast.
    const sources = (await tsSources(srcDir)).join('\n');
    expect(sources.match(/SELECT /g)?.length ?? 0).toBe(0);
    expect(sources).not.toMatch(/\.prepare\(/);
    await expect(access(adapter('beta-policy-limit-sql.ts'))).rejects.toThrow();
  });
});
