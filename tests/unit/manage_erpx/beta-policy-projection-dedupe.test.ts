import { describe, it, expect, vi } from 'vitest';
import { readFile } from 'node:fs/promises';
import { createHash } from 'node:crypto';

vi.mock('server-only', () => ({}));
const nativeRead = vi.hoisted(() => vi.fn());
vi.mock('../../../modules/manage-erpx/server/src/adapters/native-owner-read', async importOriginal => ({
  ...(await importOriginal<typeof import('../../../modules/manage-erpx/server/src/adapters/native-owner-read')>()),
  nativeManageOwnerReadFirst: nativeRead,
}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const sha256 = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

const OLD_IDENTITY_FROM =
  'FROM (SELECT "company_id", "member_limit", "branch_limit", "ai_monthly_limit", "storage_bytes", "created_at" FROM beta_policy) beta_policy';
const OLD_HOSPITALITY_SELECT =
  'SELECT "company_id","member_limit","branch_limit","ai_monthly_limit","storage_bytes","created_at" FROM beta_policy';
const OLD_INVITATIONS_FROM =
  'FROM (SELECT "id", "email", "branch_id", "invited_by", "token_hash", "expires_at", "accepted_user_id", "accepted_at", "revoked_at", "created_at", "role" FROM beta_team_invitations) i';

describe('manage_erpx beta_policy projection read family', () => {
  it('deletes the zero-consumer TypeScript snapshot and hospitality mirrors', async () => {
    // No production importer referenced manage-erpx-server/public or
    // /adapters for either surface; only this test and each other did.
    for (const removed of [
      'identity-snapshot-sources.ts',
      'hospitality-owner-projection-sources.ts',
    ])
      await expect(readFile(adapter(removed), 'utf8'), removed).rejects.toThrow();
    for (const removed of [
      '../../../modules/manage-erpx/server/src/public/identity-snapshot-sources',
      '../../../modules/manage-erpx/server/src/public/hospitality-owner-projection-sources',
    ]) {
      const url = new URL(`${removed}.ts`, import.meta.url);
      await expect(readFile(url, 'utf8'), removed).rejects.toThrow();
    }
  });

  it('owns the exact snapshot fragments in the Rust-bound contract only', async () => {
    const contractText = await readFile(adapter('identity-snapshot-sources.json'), 'utf8');
    const rust = await readFile(adapter('identity_snapshot_sources.rs'), 'utf8');
    const contract = JSON.parse(contractText) as {
      readonly betaPolicyProjection: string;
      readonly iamApiBetaTeamInvitationsFrom: string;
    };
    expect(contract.betaPolicyProjection).toBe(
      'SELECT "company_id", "member_limit", "branch_limit", "ai_monthly_limit", "storage_bytes", "created_at" FROM beta_policy',
    );
    expect(contract.betaPolicyProjection).toHaveLength(119);
    expect(sha256(contract.betaPolicyProjection)).toBe(
      'de44919b37985915cbf1258229cb913bab6f7a7de5ca0010a28d09f078c5e3e6',
    );
    expect(contract.iamApiBetaTeamInvitationsFrom).toBe(OLD_INVITATIONS_FROM);
    expect(contract.iamApiBetaTeamInvitationsFrom).toHaveLength(182);
    expect(sha256(contract.iamApiBetaTeamInvitationsFrom)).toBe(
      '955aa500771bff8ce13f6582bccd9bf615858d2dc32596f8b52b8d27a7576c35',
    );
    expect(rust).toContain('include_str!("identity-snapshot-sources.json")');
    expect(rust).toContain('pub fn beta_policy_projection');
    expect(rust).toContain('pub fn beta_team_invitations_from');
    expect(rust).not.toContain('include_str!("identity-snapshot-sources.ts")');
  });

  it('preserves the exact retired query text from the Rust contract alone', async () => {
    const contract = JSON.parse(
      await readFile(adapter('identity-snapshot-sources.json'), 'utf8'),
    ) as {
      readonly betaPolicyProjection: string;
      readonly iamApiBetaTeamInvitationsFrom: string;
    };
    expect(`FROM (${contract.betaPolicyProjection}) beta_policy`).toBe(OLD_IDENTITY_FROM);
    expect(contract.iamApiBetaTeamInvitationsFrom).toBe(OLD_INVITATIONS_FROM);
    expect(contract.betaPolicyProjection.replaceAll(', ', ',')).toBe(OLD_HOSPITALITY_SELECT);
  });
});

const OLD_BOOTSTRAP_SCOPE =
  'SELECT 1 FROM beta_bootstrap h WHERE h.singleton=1 AND h.holding_id=?';
const OLD_BOOTSTRAP_FENCE = `EXISTS(${OLD_BOOTSTRAP_SCOPE})`;

describe('manage_erpx ai-gateway beta_bootstrap scope read family', () => {
  it('retires the TypeScript parameterized head; the Rust registry owns the literal', async () => {
    const src = await readFile(adapter('ai-gateway-sources.ts'), 'utf8');
    // The TypeScript head is deleted; the byte-identical statement lives
    // only in the Rust owner registry behind the registered native kinds.
    await expect(readFile(adapter('beta-bootstrap-point-sql.ts'), 'utf8')).rejects.toThrow();
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${OLD_BOOTSTRAP_SCOPE}"`);
    expect(src).not.toMatch(/SELECT 1 FROM beta_bootstrap h WHERE h\.singleton=1 AND h\.holding_id=\?/);
    expect(src).not.toContain('betaBootstrapPointSql');
    expect(src).not.toContain('FROM beta_bootstrap');
  });

  it('delegates both existing callers to the native bootstrap kinds', async () => {
    const gateway = await import(
      '../../../modules/manage-erpx/server/src/adapters/ai-gateway-sources'
    );
    const { aiGatewayBootstrapSources } = gateway;
    expect('betaBootstrapScope' in gateway).toBe(false);
    nativeRead.mockReset();
    nativeRead.mockResolvedValueOnce({ holding_id: 'h001' }).mockResolvedValueOnce({ ok: 1 });
    const sources = aiGatewayBootstrapSources({} as never);
    expect('scopeFence' in sources).toBe(false);
    expect('statementSource' in sources).toBe(false);
    expect(await sources.binding()).toEqual({ holding_id: 'h001' });
    expect(await sources.scope('h001')).toBe(true);
    expect(nativeRead.mock.calls).toEqual([
      ['manage_rd_beta_bootstrap_binding', [], {}],
      ['manage_rd_beta_bootstrap_scope', ['h001'], {}],
    ]);
  });
});

const OLD_STORAGE_BYTES_SQL = 'SELECT storage_bytes FROM beta_policy WHERE company_id=?';

describe('manage_erpx beta_policy storage-bytes read pair', () => {
  it('retires the fixed-SQL storage-bytes head; both callers use the native kind', async () => {
    await expect(readFile(adapter('beta-policy-limit-sql.ts'), 'utf8')).rejects.toThrow();
    const attachments = await readFile(adapter('attachments-service-facts.ts'), 'utf8');
    const allowance = await readFile(adapter('legal-portal-storage-allowance.ts'), 'utf8');
    // The TypeScript head is deleted; both fixed readers resolve the
    // registered native kind and the document-page projection is Rust-owned.
    expect(attachments).not.toMatch(/SELECT storage_bytes FROM beta_policy WHERE company_id=\?/);
    expect(attachments).not.toContain('betaPolicyLimitSql');
    expect(attachments).not.toContain('betaPolicyStorageBytesSql');
    expect(allowance).not.toMatch(/SELECT storage_bytes FROM beta_policy WHERE company_id=\?/);
    expect(allowance).toContain("'manage_rd_beta_policy_point_storage'");
    expect(allowance).not.toContain('ME_RD_BETA_POLICY_POINT_STORAGE');
  });

  it('delegates both existing callers to the native storage-bytes kind', async () => {
    const ownerRead = await import(
      '../../../modules/manage-erpx/server/src/adapters/native-owner-read'
    );
    const { attachmentServiceManageErpxFacts } = await import(
      '../../../modules/manage-erpx/server/src/adapters/attachments-service-facts'
    );
    const { legalPortalStorageAllowance } = await import(
      '../../../modules/manage-erpx/server/src/adapters/legal-portal-storage-allowance'
    );
    expect('ME_RD_BETA_POLICY_POINT_STORAGE' in ownerRead).toBe(false);
    nativeRead.mockReset();
    nativeRead.mockResolvedValue({ storage_bytes: 1 });
    const db = {};
    await attachmentServiceManageErpxFacts(db as never).readBetaPolicy20({ companyId: 'c1' });
    await legalPortalStorageAllowance(db as never, 'c1');
    expect(nativeRead.mock.calls).toEqual([
      ['manage_rd_beta_policy_point_storage', ['c1'], db],
      ['manage_rd_beta_policy_point_storage', ['c1'], db],
    ]);
  });
});

describe('manage_erpx document page storage-limit projection dedupe', () => {
  it('owns the storage-bytes read in Rust only and keeps no TypeScript projection', async () => {
    await expect(readFile(adapter('document-page-storage-limit.ts'), 'utf8')).rejects.toThrow();
    const storage = await readFile(adapter('storage_quota.rs'), 'utf8');
    expect(storage).toContain('SELECT storage_bytes FROM beta_policy WHERE company_id=$1');
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain('"SELECT storage_bytes FROM beta_policy WHERE company_id=?"');
    expect(rust).toContain('ME_RD_BETA_POLICY_POINT_STORAGE');
  });
});

describe('manage_erpx beta_policy point-read native family', () => {
  it('keeps the retired point-read bytes in the Rust registry and only a closed kind map in TypeScript', async () => {
    const { betaPolicyPointKind } = await import(
      '../../../modules/manage-erpx/server/src/adapters/beta-policy-point-sql'
    );
    expect(betaPolicyPointKind).toEqual({
      '*': 'manage_rd_beta_policy_point_all',
      member_limit: 'manage_rd_beta_policy_point_member_limit',
      branch_limit: 'manage_rd_beta_policy_point_branch_limit',
    });
    const helper = await readFile(adapter('beta-policy-point-sql.ts'), 'utf8');
    expect(helper).not.toContain('SELECT ');
    expect(helper).toContain('betaPolicyPointKind');
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const sql of [
      'SELECT * FROM beta_policy WHERE company_id=?',
      'SELECT member_limit FROM beta_policy WHERE company_id=?',
      'SELECT branch_limit FROM beta_policy WHERE company_id=?',
    ]) {
      expect(rust).toContain(`"${sql}"`);
    }
  });

  it('delegates the standalone and capacity readers to the native kinds', async () => {
    const api = await readFile(adapter('beta-api.ts'), 'utf8');
    expect(api).toContain('nativeManageOwnerReadFirst(betaPolicyPointKind[\'*\']');
    expect(api).not.toContain('betaPolicyPointSql');
    const team = await readFile(adapter('beta-team.ts'), 'utf8');
    expect(team).toContain("'manage_guard_beta_member_capacity'");
    expect(team).toContain("'manage_guard_beta_branch_capacity'");
    expect(team).not.toContain('betaPolicyPointSql');
    expect(team).not.toMatch(
      /SELECT (?:\*|member_limit|branch_limit) FROM beta_policy WHERE company_id=\?/,
    );
  });
});
