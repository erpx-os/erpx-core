import { describe, it, expect, vi } from 'vitest';
import { access, readFile, readdir } from 'node:fs/promises';

vi.mock('server-only', () => ({}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const srcDir = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);

const OLD_ACTIVE_SLOT = "SELECT 1 FROM beta_slots WHERE holding_id=? AND state='active'";
const OLD_ONBOARDING_SLOT =
  'SELECT slug,company_name,branch_name,state FROM beta_slots WHERE owner_user_id=?';

async function tsSources(dir: URL): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const url = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
    if (entry.isDirectory()) out.push(...(await tsSources(url)));
    else if (entry.name.endsWith('.ts')) out.push(await readFile(url, 'utf8'));
  }
  return out;
}

describe('manage_erpx beta_slots point-read native cutover (r8)', () => {
  it('keeps the retired byte-identical statements only in the Rust registry', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${OLD_ACTIVE_SLOT}"`);
    expect(rust).toContain('ME_RD_SLOT_ACTIVE');
    // The onboarding slot-owner read executes directly in the Rust onboarding
    // owner ($1 bind); it carries no command-plan registry kind.
    expect(rust).not.toContain('pub const ME_RD_SLOT_OWNER');
    expect(rust).not.toContain('const READ_SLOT_OWNER');
    const onboarding = await readFile(adapter('onboarding.rs'), 'utf8');
    expect(onboarding).toContain(OLD_ONBOARDING_SLOT.replace('owner_user_id=?', 'owner_user_id=$1'));
  });

  it('cuts the active-slot caller to the native client and drops the deleted entrypoint bridge', async () => {
    const active = await readFile(adapter('runtime-active-slot-source.ts'), 'utf8');
    expect(active).toContain('nativeBetaSlotActive(db, holdingId)');
    expect(active).not.toContain('betaSlotPointSql');
    expect(active).not.toMatch(/SELECT .* FROM beta_slots WHERE /);
    await expect(access(adapter('people-app-entrypoint-facts.ts'))).rejects.toThrow();
    const client = await readFile(adapter('native-owner-read.ts'), 'utf8');
    expect(client).not.toContain('nativeOwnerOnboardingSlot');
    expect(client).not.toContain('manage_rd_slot_owner');
  });

  it('lowers the owner TS SELECT count from the recorded BEFORE=26 baseline', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(1);
    expect(total).toBeLessThan(26);
  });
});

const OLD_BOUND_COUNT =
  'SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=?';
const OLD_POSITIONAL_COUNT =
  'SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1';
const OLD_TEAM_CAPACITY =
  'SELECT (SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)+(SELECT count(*) FROM beta_team_invitations i JOIN organization_nodes b ON b.id=i.branch_id WHERE b.company_id=$1 AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at>$2)<member_limit ok FROM beta_policy WHERE company_id=$1';

describe('manage_erpx beta_members count and invitation-capacity native cutover (r7)', () => {
  it('owns both member-count statements in the closed Rust read and guard registries', async () => {
    const reads = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    const guards = await readFile(adapter('native_owner_guard_sql.rs'), 'utf8');
    expect(reads).toContain(OLD_POSITIONAL_COUNT);
    expect(reads).toContain(OLD_TEAM_CAPACITY);
    expect(reads).toContain('ME_RD_BETA_TEAM_CAPACITY');
    expect(guards).toContain(OLD_BOUND_COUNT);
    expect(guards).toContain('ME_GD_BETA_MEMBER_CAPACITY');
  });

  it('cuts the invitation capacity and member guard to closed kinds on the caller client', async () => {
    const team = await readFile(adapter('beta-team.ts'), 'utf8');
    expect(team).toContain("nativeManageOwnerReadRow<{ok:boolean}>('manage_rd_beta_team_capacity',[companyId,now],c)");
    expect(team).toContain("'manage_guard_beta_member_capacity'");
    expect(team).not.toContain('betaMemberCountSql');
    expect(team).not.toMatch(/SELECT count\(\*\) FROM beta_members m/);
    expect(team).not.toContain('$1');
  });

  it('deletes the replaced TypeScript count helper', async () => {
    await expect(access(adapter('beta-member-count-sql.ts'))).rejects.toThrow();
  });

  it('lowers the owner TS SELECT count from the recorded BEFORE=25 baseline', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(1);
    expect(total).toBeLessThan(25);
  });
});

const OLD_BOOTSTRAP_SCOPE = 'SELECT 1 FROM beta_bootstrap h WHERE h.singleton=1 AND h.holding_id=?';
const OLD_BOOTSTRAP_BINDING = 'SELECT holding_id FROM beta_bootstrap WHERE singleton=1';

describe('manage_erpx beta_bootstrap point-read parameterized family (r13)', () => {
  it('retires the TypeScript parameterized head; the Rust registry owns both literals', async () => {
    await expect(readFile(adapter('beta-bootstrap-point-sql.ts'), 'utf8')).rejects.toThrow();
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${OLD_BOOTSTRAP_SCOPE}"`);
    expect(rust).toContain(`"${OLD_BOOTSTRAP_BINDING}"`);
    expect(rust).toContain('ME_RD_BETA_BOOTSTRAP_SCOPE');
    expect(rust).toContain('ME_RD_BETA_BOOTSTRAP_BINDING');
  });

  it('delegates both owner call sites to the native kinds with no SQL fragments', async () => {
    const src = await readFile(adapter('ai-gateway-sources.ts'), 'utf8');
    expect(src).not.toContain('betaBootstrapPointSql');
    expect(src).not.toContain('scopeFence');
    expect(src).not.toContain('statementSource');
    expect(src).toContain("'manage_rd_beta_bootstrap_binding'");
    expect(src).toContain("'manage_rd_beta_bootstrap_scope'");
    expect(src).not.toContain('ME_RD_BETA_BOOTSTRAP_BINDING');
    expect(src).not.toContain('ME_RD_BETA_BOOTSTRAP_SCOPE');
    expect(src).not.toMatch(/SELECT .* FROM beta_bootstrap/);
    expect(src).not.toContain('FROM beta_bootstrap');
  });

  it('leaves locks, native authority and beta-policy sources untouched', async () => {
    const untouched = [
      'company-provisioning-attachment-read-sources.ts',
      'native-owner-write.ts',
      'beta-policy-point-sql.ts',
      'identity-snapshot-sources.ts',
      'attachments-service-facts.ts',
    ];
    for (const file of untouched) {
      const text = await readFile(adapter(file), 'utf8');
      expect(text).not.toContain('betaBootstrapPointSql');
    }
  });

  it('lowers the owner TS SELECT count from the recorded BEFORE=24 baseline', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(1);
    expect(total).toBeLessThan(24);
  });
});
