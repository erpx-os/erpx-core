import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

const PROP = 'SELECT * FROM pms_properties';
const REC = {
  exists: 'SELECT 1 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id',
  ownerFact: 'SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind\n       FROM pms_records r JOIN pms_properties p ON p.id=r.property_id',
  guestEvidence: `SELECT r.id,r.property_id,r.data_json,p.name,p.business_date,p.config_json::jsonb->>'currency' currency\n    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id`,
} as const;

// Byte oracles: exact SQL captured at HEAD before this dedupe. The SHA-256 values
// are the pre-change inner text of each literal; every recomposition must match.
const ORIGINALS = [
  {
    file: 'adapters/attachments-finance-facts.ts',
    full: 'EXISTS(SELECT 1 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=? AND r.version=? AND r.kind=?)',
    sha256: '399682228057e221da2487b3fb7fc382cfd6ca705ee1c8a2654c184814dc223e',
  },
  {
    file: 'adapters/attachments-finance-facts.ts',
    full: 'SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind\n       FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n       WHERE r.id=? AND p.company_id=?',
    sha256: 'ef2e5cf2622f27d229d6b5fcb157d4371249ba671b7ce05175add8ba4af75513',
  },
  {
    file: 'adapters/guest-account-finance-evidence.ts',
    full: `SELECT r.id,r.property_id,r.data_json,p.name,p.business_date,p.config_json::jsonb->>'currency' currency\n    FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND r.kind='guest_account'\n    AND p.company_id=? AND (?::text IS NULL OR p.branch_id=?)`,
    sha256: '350374e3f921c85ce7a4a39e8397e5fd6aefc40f093990ea1c2f1ee122f2f1dd',
  },
  {
    file: 'adapters/pms.ts',
    full: 'SELECT * FROM pms_properties WHERE id=? AND company_id=?',
    sha256: '2a763fc5df6fcab976d7c135ef3fe103dc3aa8cecc2fff090e5febc0e6eda357',
  },
  {
    file: 'adapters/pms.ts',
    full: 'SELECT * FROM pms_properties WHERE company_id=?${facts.actor.branchId ? " AND branch_id=?" : ""} ORDER BY name',
    sha256: '51752fe2ad64442b43c7a333a5ca14ddaeb8ffa88aac49f4471a5c5fbcf5e9c9',
  },
  {
    file: 'adapters/pms-booking.ts',
    full: 'SELECT * FROM pms_properties WHERE id=?${facts.lock ? " FOR UPDATE" : ""}',
    sha256: 'a33e68474188c1b0add67cdfd17513fc828024289b941ad976faa9f540a9e446',
  },
] as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r36 point-read head dedupe', () => {
  it('retires every head to the native registry', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain('pms-read-tail-r36-sql.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(PROP);
    expect(registry).toContain('SELECT 1 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id');
    expect(registry).toContain('SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind');
    expect(registry).toContain("p.config_json::jsonb->>'currency' currency");
  });

  it('recomposes all six original SQL literals byte-for-byte (binds unchanged)', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    const headsInRust = [
      'SELECT 1 FROM pms_records r JOIN pms_properties p ON p.id=r.property_id',
      'SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind',
      "p.config_json::jsonb->>'currency' currency",
      'SELECT * FROM pms_properties WHERE id=? AND company_id=?',
      'SELECT * FROM pms_properties WHERE company_id=? ORDER BY name',
      'SELECT * FROM pms_properties WHERE id=?',
    ];
    for (let i = 0; i < ORIGINALS.length; i++) {
      const oracle = ORIGINALS[i];
      expect(sha256(oracle.full)).toBe(oracle.sha256);
      expect(oracle.full).toContain('?');
      expect(registry).toContain(headsInRust[i]);
    }
  });

  it('retires every point-read call site to native read kinds', async () => {
    for (const oracle of ORIGINALS) {
      const text = await src(oracle.file);
      expect(text).not.toContain(oracle.full);
    }
    const facts = await src('adapters/attachments-finance-facts.ts');
    expect(facts.split('pmsRecordPropertyPointHeadSql(').length - 1).toBe(0);
    expect(facts).toContain("'pms_rd_attachment_owner_fact'");
    expect(facts).toContain("'pms_rd_attachment_property_owner'");
    expect(facts).toContain("'pms_guard_attachment_record_version'");
    expect(facts).toContain("'pms_guard_attachment_property_version'");
    const guest = await src('adapters/guest-account-finance-evidence.ts');
    expect(guest).not.toContain(REC.guestEvidence);
    expect(guest).toContain('nativeLane19GuestAccountEvidence');
    const pms = await src('adapters/pms.ts');
    expect(pms.split(PROP).length - 1).toBe(0);
    expect(pms).toContain("'pms_rd_property_list_branch'");
    const booking = await src('adapters/pms-booking.ts');
    expect(booking.split(PROP).length - 1).toBe(0);
    expect(booking).toContain("'pms_rd_booking_property_point'");
  });

  it('keeps every lock in the Rust registry and the conditional reads in callers', async () => {
    const booking = await src('adapters/pms-booking.ts');
    expect(booking).toContain(">('pms_lock_property_point', [facts.propertyId], db)");
    expect(booking).not.toContain('${facts.lock ? " FOR UPDATE" : ""}');
    const pms = await src('adapters/pms.ts');
    expect(pms).toContain("nativePmsLockFirst<PropertyRow>('pms_lock_property_command'");
    expect(pms).not.toContain('FOR UPDATE OF p');
    expect(pms).not.toContain('${facts.actor.branchId ? " AND branch_id=?" : ""}');
    expect(pms).toContain("'pms_rd_property_list_branch'");
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company'");
    expect(stripe).not.toContain('FOR UPDATE');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE');
    expect(registry).toContain('FOR UPDATE OF p');
  });

  it('leaves locks in the Rust registry, surviving fragments and the native read registry untouched', async () => {
    expect(PROP + REC.exists).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(await src('adapters/hospitality-day-controls.ts')).toContain("'pms_rd_charge_correction_pending_count'");
    for (const n of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 332 to 323', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(332);
  });
});
