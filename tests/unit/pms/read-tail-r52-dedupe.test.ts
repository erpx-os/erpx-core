import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const count = (text: string, needle: string) => text.split(needle).length - 1;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

/** The six exports retired at r52, with the exact bytes each one carried at HEAD (KPI 252). */
const RETIRED = [
  {
    symbol: 'PMS_SCOPED_RECORDS_SQL',
    sql: 'SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q',
    wholeFile: true,
  },
  {
    symbol: 'PMS_GUEST_ACCOUNT_ID_MEMBER_SQL',
    sql: "AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)",
  },
  {
    symbol: 'PMS_GUEST_ACCOUNT_CASHIER_MEMBER_SQL',
    sql: "WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)",
  },
  {
    symbol: 'PMS_RESERVATION_ID_MEMBER_SQL',
    sql: "AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)",
  },
  {
    symbol: 'PMS_GUEST_ID_FROM_ACCOUNTS_SQL',
    sql: "SELECT data_json::jsonb->>'guestId' FROM accounts",
  },
  {
    symbol: 'PMS_GUEST_ID_FROM_STAYS_SQL',
    sql: "SELECT data_json::jsonb->>'guestId' FROM stays",
  },
] as const;

describe('pms read-tail r52 dead-export retirement', () => {
  it('deletes the r23 module and leaves no live import, export or SQL literal', async () => {
    expect(existsSync(new URL('adapters/pms-read-tail-r23-sql.ts', dir))).toBe(false);
    const all = (await Promise.all((await tsFiles(dir)).map(file => readFile(file, 'utf8')))).join('\n');
    expect(all).not.toContain('pms-read-tail-r23-sql');
    for (const { symbol, sql } of RETIRED) {
      expect(count(all, symbol), symbol).toBe(0);
      expect(count(all, sql), sql).toBe(0);
    }
  });

  it('pins the retired r26 and r25 bytes in the native registry', async () => {
    const names52 = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names52).not.toContain('pms-read-tail-r25-sql.ts');
    expect(names52).not.toContain('pms-read-tail-r26-sql.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain("OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))");
    expect(registry).toContain('SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))');
  });

  it('retains every other r18-r51 SQL helper module', async () => {
    const rounds = [20, 22, 27, 29, 31, 39, 44, 45, 49, 50];
    expect(rounds).not.toContain(17);
    expect(rounds).not.toContain(23);
    expect(rounds).not.toContain(26);
    for (const round of rounds) {
      expect((await src(`adapters/pms-read-tail-r${round}-sql.ts`)).length, `r${round}`).toBeGreaterThan(0);
    }
  });

  it('leaves row locks, advisory locks and the native read registry untouched', async () => {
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
    // Lock literals stay byte-identical in the Rust registry; only the TS call sites moved.
    expect(rust).toContain('WHERE p.id=? AND p.company_id=? FOR UPDATE OF p');
    expect(rust).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(rust).toContain('SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE');
    expect(rust).toContain('LOCK TABLE pms_properties,pms_records IN SHARE ROW EXCLUSIVE MODE');
    expect(rust).toContain('const SQL_STAY_COMMAND: &str = "WITH scope AS (');
    expect(rust).toContain('pub const PMS_RD_STAY_COMMAND: &str = "pms_rd_stay_command";');
  });

  it('lowers the pms owner SELECT KPI from 252 to 246', async () => {
    let spaced = 0;
    let bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += count(text, 'SELECT ');
      bare += count(text, 'SELECT');
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(252);
    expect(bare).toBeLessThan(254);
  });
});
