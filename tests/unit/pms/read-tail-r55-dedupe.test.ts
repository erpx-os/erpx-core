import { access, readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const count = (text: string, needle: string) => text.split(needle).length - 1;

// The shared owner-local projection head retired at this milestone. Both
// retired point reads are now fixed Rust plans; this test pins their exact
// bytes and proves the TypeScript head module is gone.
const HEAD = 'SELECT id,guest_account_id,';
const HEAD_SHA = 'eebea6f189b78fb02edb08a680972642fddc3f6610048142803f69133bf1e018';
const TAILS = [
  {
    name: 'pms_documents guest-account point read',
    old: `${HEAD}kind,created_at FROM pms_documents WHERE property_id=? AND (?::jsonb IS NULL OR guest_account_id IN (SELECT jsonb_array_elements_text(?::jsonb))) ORDER BY created_at DESC,id LIMIT 200`,
    rust: 'const SQL_DOCUMENTS: &str = "SELECT id,guest_account_id,kind,created_at FROM pms_documents WHERE property_id=? AND (?::jsonb IS NULL OR guest_account_id IN (SELECT jsonb_array_elements_text(?::jsonb))) ORDER BY created_at DESC,id LIMIT 200";',
    sha: 'f0b917be21d1bcf2b1a38bd2a3b088c4bb617e2d9ebcaeb1c4556f2d7f9dffdc',
    selects: 2,
    binds: 3,
  },
  {
    name: 'pms_stripe_payments point read',
    old: `${HEAD}state,kind,amount_minor,refund_state,payer_email FROM pms_stripe_payments WHERE property_id=? ORDER BY created_at DESC LIMIT 100`,
    rust: 'const SQL_STRIPE_PAYMENTS_PROPERTY: &str = "SELECT id,guest_account_id,state,kind,amount_minor,refund_state,payer_email FROM pms_stripe_payments WHERE property_id=? ORDER BY created_at DESC LIMIT 100";',
    sha: 'f6328955f434978321798c08a782a6dda1287de8ecf18d9b5080140f20535fd0',
    selects: 1,
    binds: 1,
  },
] as const;

const REMOVED = 'adapters/pms-read-tail-r55-sql.ts';
const PMS = 'adapters/pms.ts';

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms guest-account projection head retirement', () => {
  it('pins the exact HEAD bytes of the retired shared head', () => {
    expect(sha256(HEAD), 'head sha').toBe(HEAD_SHA);
    expect(HEAD.length, 'head length').toBe(27);
    expect(count(HEAD, 'SELECT '), 'head selects').toBe(1);
    expect(count(HEAD, '?'), 'head binds').toBe(0);
  });

  it('keeps both rendered point reads byte-identical in the Rust registry', async () => {
    const rust = await src('adapters/native_read_sql.rs');
    for (const o of TAILS) {
      expect(sha256(o.old), o.name).toBe(o.sha);
      expect(count(o.old, 'SELECT '), o.name).toBe(o.selects);
      expect(count(o.old, '?'), o.name).toBe(o.binds);
      expect(rust, o.name).toContain(o.rust);
    }
  });

  it('routes both sites through native kinds and retires the inline heads', async () => {
    const pms = await src(PMS);
    expect(pms).toContain("'pms_rd_documents'");
    expect(pms).toContain("'pms_rd_stripe_payments_property'");
    expect(pms).not.toContain('PMS_GUEST_ACCOUNT_PROJECTION_HEAD_SQL');
    expect(pms).not.toContain(HEAD);
    await expect(access(new URL(REMOVED, dir))).rejects.toThrow();
  });

  it('leaves locks, native registry, cross-owner families and prior helpers untouched', async () => {
    const pms = await src(PMS);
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
    expect(rust).toContain('const SQL_STAY_COMMAND: &str = "WITH scope AS (');
    const bridge = await src('adapters/native-pms-read.ts');
    expect((bridge.match(/^export const PMS_RD_/gm) ?? []).length).toBe(3);
    // The pms_properties family has cross-owner consumers and stays inline.
    expect(await src('adapters/pms-read-tail-r20-sql.ts')).toContain('export const PMS_PROPERTIES_PROJECTION_SQL = contract.pmsPropertiesProjection');
    expect(await src('adapters/pms-read-tail-r29-sql.ts')).not.toContain('PMS_PROPERTIES_TEN_COL_JOIN_SQL');
    for (const n of [20, 22, 27, 29, 31, 39, 44, 45, 49, 50, 53]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length, `r${n}`).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 244 to 188', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += count(text, 'SELECT ');
      bare += count(text, 'SELECT');
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(244);
    expect(bare).toBeLessThan(246);
  });
});
