import { describe, it, expect, vi } from 'vitest';
import { readFile, readdir, access } from 'node:fs/promises';

vi.mock('server-only', () => ({}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const srcDir = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);

async function tsSources(dir: URL): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const url = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
    if (entry.isDirectory()) out.push(...(await tsSources(url)));
    else if (entry.name.endsWith('.ts')) out.push(await readFile(url, 'utf8'));
  }
  return out;
}

/** Byte-identical retired statements now owned by the Rust registry. */
const ORACLES = [
  ['manage_rd_slot_active', "SELECT 1 FROM beta_slots WHERE holding_id=? AND state='active'"],
  ['manage_rd_invitation_by_token', 'SELECT * FROM beta_team_invitations WHERE token_hash=?'],
  ['manage_rd_invitation_accepted_user', 'SELECT accepted_user_id FROM beta_team_invitations WHERE id=?'],
] as const;

describe('manage_erpx beta point-by-key native cutover (r8)', () => {
  it('owns every byte-identical statement in the Rust read registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    for (const [kind, sql] of ORACLES) {
      expect(rust).toContain(`"${sql}"`);
      expect(rust).toContain(`pub const ${kind.replace('manage_rd_', 'ME_RD_').toUpperCase()}`);
    }
    expect(rust).toContain('READ_SLOT_ACTIVE');
    expect(rust).toContain('READ_INVITATION_BY_TOKEN');
    expect(rust).toContain('READ_INVITATION_ACCEPTED_USER');
    expect(rust).not.toContain('pub const ME_RD_SLOT_OWNER');
    expect(rust.match(/pub const ME_RD_/g)).toHaveLength(18);
  });

  it('keeps closed native kind constants internal with no statement text in TypeScript', async () => {
    const mod = await import('../../../modules/manage-erpx/server/src/adapters/native-owner-read');
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    for (const [kind] of ORACLES) {
      const name = kind.replace('manage_rd_', 'ME_RD_').toUpperCase();
      expect(name in mod).toBe(false);
      expect(client).toContain(`const ${name} = '${kind}'`);
    }
    expect(client).not.toContain('SELECT ');
    expect(client).not.toContain('manage_rd_slot_owner');
    expect(client).not.toContain('nativeOwnerOnboardingSlot');
    expect(client).not.toContain('beta_slots WHERE');
    expect(client).not.toContain('beta_team_invitations WHERE');
  });

  it('deletes the replaced TypeScript SQL helpers', async () => {
    for (const file of ['beta-point-by-key-sql.ts', 'beta-slot-point-sql.ts', 'beta-invitation-point-sql.ts']) {
      await expect(access(adapter(file))).rejects.toThrow();
    }
  });

  it('cuts every point-by-key caller to the native client without emitted SQL', async () => {
    for (const [file, needle] of [
      ['runtime-active-slot-source.ts', 'nativeBetaSlotActive(db, holdingId)'],
      ['beta-team.ts', 'nativeBetaInvitationByToken(db,value)'],
      ['beta-team.ts', 'nativeBetaInvitationAcceptedUser(db,id)'],
    ] as const) {
      const text = await readFile(adapter(file), 'utf8');
      expect(text).toContain(needle);
      expect(text).not.toContain('betaSlotPointSql');
      expect(text).not.toContain('betaInvitationPointSql');
      expect(text).not.toContain('betaPointByKeySql');
    }
    await expect(access(adapter('people-app-entrypoint-facts.ts'))).rejects.toThrow();
  });

/** Byte-identical retired Company provisioning source image, now Rust-owned. */
const PROVISIONING_IMAGE =
  "SELECT jsonb_build_object('provisioning',to_jsonb(provisioning),'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.version,event.id) FROM company_provisioning_events event WHERE event.company_id=provisioning.company_id AND event.holding_id=provisioning.holding_id))::text image FROM company_provisioning provisioning WHERE provisioning.company_id=? AND provisioning.company_id=?";

describe('manage_erpx Company provisioning attachment image native cutover', () => {
  it('owns the byte-identical two-bind statement in the Rust registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${PROVISIONING_IMAGE}"`);
    expect(rust).toContain('ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE');
    expect(rust).toContain('READ_COMPANY_PROVISIONING_ATTACHMENT_IMAGE');
    expect(rust).toContain('bind_count: 2');
  });

  it('cuts the image reader and both locks to the native client without emitted SQL', async () => {
    const source = await readFile(adapter('company-provisioning-attachment-read-sources.ts'), 'utf8');
    expect(source).toContain('nativeCompanyProvisioningAttachmentImage(database,id,actor.companyId)');
    expect(source).not.toContain('jsonb_build_object');
    expect(source).not.toContain('company_provisioning_events event');
    expect(source).toContain("nativeManageOwnerLockStatement('manage_lock_company_provisioning_share_row_exclusive'");
    expect(source).not.toContain('LOCK TABLE company_provisioning');
    const ownerRead = await import('../../../modules/manage-erpx/server/src/adapters/native-owner-read');
    expect('nativeOwnerOnboardingSlot' in ownerRead).toBe(false);
    expect('nativeManageOwnerLock' in ownerRead).toBe(false);
    expect('nativeBetaSlotActive' in ownerRead).toBe(true);
    expect('ME_RD_COMPANY_PROVISIONING_ATTACHMENT_IMAGE' in ownerRead).toBe(false);
    expect('ME_LK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE' in ownerRead).toBe(false);
    const lock = await readFile(adapter('native_owner_lock_sql.rs'), 'utf8');
    expect(lock).toContain('LOCK TABLE company_provisioning,company_provisioning_events IN SHARE ROW EXCLUSIVE MODE');
    expect(lock).toContain('LOCK TABLE beta_policy IN SHARE MODE');
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    expect(client).toContain("['manage_lock_company_provisioning_share_row_exclusive', 0]");
    expect(client).not.toContain('ME_LK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE');
    expect(client).not.toContain('jsonb_build_object');
    expect(client).not.toContain('FROM company_provisioning');
    expect(client).not.toContain('LOCK TABLE');
  });
});

  it('retires both owner lock sites to the native lock-plan kinds', async () => {
    await expect(access(adapter('legacy-license-access.ts'))).rejects.toThrow();
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    expect(client).not.toContain('nativeManageOwnerLock(');
    expect(client).not.toContain("'manage_lock_beta_policy_share'");
    const lockRust = await readFile(adapter('native_owner_lock_sql.rs'), 'utf8');
    expect(lockRust).toContain('ME_LK_BETA_POLICY_SHARE');
    expect(lockRust).toContain('manage_lock_beta_policy_share');
    const http = await readFile(adapter('owner_write_http.rs'), 'utf8');
    expect(http).toContain('"manage_lock_beta_policy_share"');
    const reader = await readFile(adapter('company-provisioning-attachment-read.ts'), 'utf8');
    expect(reader).toContain('await companyProvisioningAttachmentReadSourceLocks(database)');
    const ownerRead = await import('../../../modules/manage-erpx/server/src/adapters/native-owner-read');
    expect('ME_LK_BETA_POLICY_SHARE' in ownerRead).toBe(false);
  });

  it('lowers the owner TS literal SELECT count from BEFORE=15 to 0', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(0);
    expect(total).toBeLessThan(15);
  });
});
