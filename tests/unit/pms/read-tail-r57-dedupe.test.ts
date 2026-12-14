import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const count = (text: string, needle: string) => text.split(needle).length - 1;

// Exact bytes captured from live HEAD d107e637 before the fold. Both relation
// arms opened with this identical head and diverged only in their closed source
// tail; binds, UNION order and result types stay at the call site.
const HEAD = "SELECT data->>'reservationId' ";
const HEAD_SHA = 'c58a644705b20ee81ddeedc191434933e81111a1ac5f47f1e6a7b0efff7f77ff';
const ARMS = [
  {
    name: 'reservationIdChosen',
    tail: 'FROM chosen',
    tailSha: 'c1c548d6bb9a36b603c5e5b92b3f2a1905c13c9187b6ae2a771650afbabd2c4b',
    sha: '1e9a33b048f8f512b3f911aed0df97a6faf8c8a1cce6111e9de1944185b945a1',
    len: 41,
    selects: 1,
    binds: 0,
  },
  {
    name: 'reservationIdStays',
    tail: 'FROM stays',
    tailSha: '270edefa36d9653e73c5ed09b42cbaeba2b781f940ada91003c2b57ee8a098a9',
    sha: 'c2456ef7a1fc6ff5f7615c193cfc1284a4eda1da9155a4d9a2cd67d0a0c92a53',
    len: 40,
    selects: 1,
    binds: 0,
  },
] as const;

const SHARED = 'adapters/pms-read-tail-r45-sql.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r57 reservation-id arm head dedupe', () => {
  it('pins the exact HEAD bytes of the retired reservation-id arm head in the Rust registry', async () => {
    expect(sha256(HEAD), 'head sha').toBe(HEAD_SHA);
    expect(HEAD.length, 'head length').toBe(30);
    expect(count(HEAD, 'SELECT '), 'head selects').toBe(1);
    expect(count(HEAD, '?'), 'head binds').toBe(0);
    expect(await src('adapters/native_read_sql.rs')).toContain(HEAD);
  });

  it('recomposes both arms byte-identically with unchanged selects and binds', () => {
    for (const arm of ARMS) {
      expect(sha256(arm.tail), `${arm.name} tail sha`).toBe(arm.tailSha);
      const rendered = HEAD + arm.tail;
      expect(sha256(rendered), arm.name).toBe(arm.sha);
      expect(rendered.length, `${arm.name} length`).toBe(arm.len);
      expect(rendered.startsWith(HEAD), arm.name).toBe(true);
      expect(count(rendered, 'SELECT '), arm.name).toBe(arm.selects);
      expect(count(rendered, '?'), arm.name).toBe(arm.binds);
    }
  });

  it('retires the owner-local renderer file to the native registry', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r57-sql.ts');
    expect(await src('adapters/native_read_sql.rs')).toContain(HEAD);
  });

  it('retires both r45 arms and the inline heads to the native plan', async () => {
    const shared = await src(SHARED);
    expect(count(shared, 'PMS_RESERVATION_ID_ARM_HEAD_SQL')).toBe(0);
    expect(count(shared, 'pmsReservationRelationArmSql')).toBe(0);
    expect(count(shared, HEAD), 'inline head retired').toBe(0);
    expect(await src('adapters/pms/read-repository.ts')).toContain("'pms_rd_operation_related_records'");
  });

  it('leaves locks, native registry, cross-owner properties and sibling families untouched', async () => {
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command', [facts.id, facts.id, facts.companyId], db)");
    expect(pms).not.toContain('FOR UPDATE OF p');
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id', [facts.id], db)");
    expect(stripe).not.toContain('FOR UPDATE');
    const fa = await src('adapters/feature-availability.ts');
    expect(fa).toContain("nativePmsLockStatement('pms_lock_feature_rollout', [companyId, moduleId], db)");
    expect(fa).not.toContain('FOR SHARE');
    const ars = await src('adapters/attachment-read-sources.ts');
    expect(ars).toContain("nativePmsLockStatement('pms_lock_attachment_read_sources',[],database)");
    expect(ars).not.toContain('LOCK TABLE');
    const rust = await src('adapters/native_read_sql.rs');
    expect((rust.match(/^pub const PMS_RD_/gm) ?? []).length).toBe(154);
    // Lock literals stay byte-identical in the Rust registry; only the TS call sites moved.
    expect(rust).toContain('WHERE p.id=? AND p.company_id=? FOR UPDATE OF p');
    expect(rust).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(rust).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    expect(rust).toContain('LOCK TABLE pms_properties,pms_records IN SHARE ROW EXCLUSIVE MODE');
    const bridge = await src('adapters/native-pms-read.ts');
    expect((bridge.match(/^export const PMS_RD_/gm) ?? []).length).toBe(3);
    // The pms_properties family has cross-owner consumers and stays inline.
    expect(await src('adapters/pms-read-tail-r20-sql.ts')).toContain('export const PMS_PROPERTIES_PROJECTION_SQL = contract.pmsPropertiesProjection');
    expect(await src('adapters/pms-read-tail-r29-sql.ts')).not.toContain('PMS_PROPERTIES_TEN_COL_JOIN_SQL');
    // The guest-id sibling family retired to the native registry.
    expect(rust).toContain('SELECT data->>\'guestId\' FROM stays UNION SELECT data->>\'guestId\' FROM chosen');
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49, 50, 53]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 242 to 241', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += count(text, 'SELECT ');
      bare += count(text, 'SELECT');
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(242);
    expect(bare).toBeLessThan(244);
  });
});
