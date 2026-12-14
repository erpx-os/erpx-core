import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r33-sql.ts';
const CALL_SITE = 'adapters/pos-stripe-facts.ts';
const REGISTRY = 'adapters/native_read_sql.rs';

const BOOKING = "SELECT p.config_json FROM pms_properties p JOIN pms_booking_payments b ON b.property_id=p.id WHERE b.company_id=? ORDER BY b.created_at LIMIT 1";
const STRIPE = "SELECT p.config_json FROM pms_properties p JOIN pms_stripe_payments m ON m.property_id=p.id WHERE m.company_id=? ORDER BY m.created_at LIMIT 1";

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r33 POS property-config native read retirement', () => {
  it('retires the TypeScript r33 fragment', async () => {
    await expect(src(SHARED)).rejects.toThrow();
    const text = await src(CALL_SITE);
    expect(text.split('pmsPosPropertyConfigSql').length - 1).toBe(0);
    expect(text).not.toContain(BOOKING);
    expect(text).not.toContain(STRIPE);
  });

  it('plans both byte-identical variants in the Rust registry', async () => {
    const registry = await src(REGISTRY);
    expect(registry).toContain(`const SQL_POS_PROPERTY_CONFIG_BOOKING: &str = "${BOOKING}";`);
    expect(registry).toContain(`const SQL_POS_PROPERTY_CONFIG_STRIPE: &str = "${STRIPE}";`);
    expect(registry).toContain('pub const PMS_RD_POS_PROPERTY_CONFIG_BOOKING: &str = "pms_rd_pos_property_config_booking";');
    expect(registry).toContain('pub const PMS_RD_POS_PROPERTY_CONFIG_STRIPE: &str = "pms_rd_pos_property_config_stripe";');
    expect(registry).toContain('READ_POS_PROPERTY_CONFIG_BOOKING,');
    expect(registry).toContain('READ_POS_PROPERTY_CONFIG_STRIPE,');
  });

  it('routes both call sites through the native read plan with the same binds', async () => {
    const text = await src(CALL_SITE);
    expect(text).toContain("nativePmsReadFirst<Record<string,string|number|boolean|null>>('pms_rd_pos_property_config_booking',[facts.companyId],db)");
    expect(text).toContain("nativePmsReadFirst<Record<string,string|number|boolean|null>>('pms_rd_pos_property_config_stripe',[facts.companyId],db)");
    expect(text).not.toContain('PMS_RD_POS_PROPERTY_CONFIG_BOOKING');
    expect(text).not.toContain('PMS_RD_POS_PROPERTY_CONFIG_STRIPE');
    for (const kind of ['pms_rd_pos_property_config_booking', 'pms_rd_pos_property_config_stripe'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('keeps locks in the registry and r20-r32 fragments untouched', async () => {
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain('FOR UPDATE');
    expect(await src(REGISTRY)).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    for (const n of [20, 22, 27, 29, 31]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI to the post-r33 native baseline', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(26);
    expect(bare).toBe(27);
    expect(spaced).toBeLessThan(345);
  });
});
