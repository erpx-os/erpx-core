import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const exists = (name: string) => existsSync(new URL(name, dir).pathname);
const SHARED = 'adapters/pms-read-tail-r26-sql.ts';

const IDS_MEMBER = '(SELECT jsonb_array_elements_text(?::jsonb))';
const CHOSEN = 'SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN ${PMS_IDS_JSONB_MEMBER_SQL}';
const GUEST_ACCOUNTS = "SELECT data_json::jsonb->>'guestId' FROM accounts";
const GUEST_STAYS = "SELECT data_json::jsonb->>'guestId' FROM stays";

const PMS = 'adapters/pms.ts';
const REPO = 'adapters/pms/read-repository.ts';
const SOCIAL = 'adapters/social-source-purchases.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r26 byte-identical id-source dedupe', () => {
  it('retires the shared r26 file into the Rust registry', async () => {
    expect(exists(SHARED)).toBe(false);
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))');
  });

  it('routes every call site through the shared fragments with no inline literal', async () => {
    const pms = await src(PMS);
    const repo = await src(REPO);
    const social = await src(SOCIAL);
    // imports + uses
    expect(pms.split('PMS_IDS_JSONB_MEMBER_SQL').length - 1).toBe(0); // documents point read moved to the native plan
    expect(pms.split('PMS_GUEST_ID_FROM_ACCOUNTS_SQL').length - 1).toBe(0); // r28 native port removed all uses and the import
    expect(pms.split('PMS_GUEST_ID_FROM_STAYS_SQL').length - 1).toBe(0); // r28 native port removed all uses and the import
    expect(repo.split('PMS_CHOSEN_RECORDS_SQL').length - 1).toBe(0)
    expect(repo).toContain("'pms_rd_operation_related_records'");
    expect(social.split('PMS_IDS_JSONB_MEMBER_SQL').length - 1).toBe(0); // r48 native port replaced the id-source with 'pms_rd_social_purchase_sources'
    expect(social).toContain('nativePmsReadAll');
    expect(social).toContain("'pms_rd_social_purchase_sources'");
    for (const [text, literals] of [
      [pms, [IDS_MEMBER, CHOSEN, GUEST_ACCOUNTS, GUEST_STAYS]],
      [repo, [IDS_MEMBER, CHOSEN, GUEST_ACCOUNTS, GUEST_STAYS]],
      [social, [IDS_MEMBER, CHOSEN, GUEST_ACCOUNTS, GUEST_STAYS]],
    ] as const) {
      for (const sql of literals) expect(text).not.toContain(sql);
    }
  });

  it('keeps the fragments read-only, moves the locks to the native owner and does not re-dedupe surviving r18-r22 and r24-r25 helpers', async () => {
    for (const sql of [IDS_MEMBER, CHOSEN, GUEST_ACCOUNTS, GUEST_STAYS]) {
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
    // The inline locks left the TypeScript call sites: every lock now runs in
    // the native PMS owner through an allow-listed lock kind.
    expect(await src(PMS)).not.toContain('FOR UPDATE OF p');
    expect(await src(PMS)).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command', [facts.id, facts.id, facts.companyId], db)");
    expect(await src('adapters/pms-stripe.ts')).not.toContain('FOR UPDATE');
    expect(await src('adapters/pms-stripe.ts')).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db)");
    expect(await src('adapters/feature-availability.ts')).not.toContain('FOR SHARE');
    expect(await src('adapters/feature-availability.ts')).toContain("nativePmsLockStatement('pms_lock_feature_rollout', [companyId, moduleId], db)");
    // The r17 write-context fragment itself was retired into the native owner.
    expect(await exists('adapters/pms-read-tail-r17-sql.ts')).toBe(false);
    const prior = [
      ['adapters/pms-read-tail-r20-sql.ts', 'PMS_PROPERTIES_PROJECTION_SQL'],
    ];
    for (const [file, constant] of prior) {
      expect((await src(file)).split(constant).length - 1).toBe(1);
    }
    expect((await src('adapters/pms-read-tail-r22-sql.ts')).split('PMS_STRIPE_REFUND_COLUMNS_SQL').length - 1).toBe(0);
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_RD_WRITE_CONTEXT');
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_GUARD_ROLLOUT_VERSION');
    expect(await src('adapters/native-pms-read.ts')).not.toContain('PMS_GUARD_COLLABORATION_SOURCE');
  });

  it('lowers the pms owner SELECT KPI strictly below the r25 after=414 baseline', async () => {
    let spaced = 0;
    let bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBeLessThanOrEqual(358);
    expect(bare).toBeLessThanOrEqual(360);
    expect(spaced).toBeLessThan(414);
    expect(bare).toBeLessThan(416);
  });
});
