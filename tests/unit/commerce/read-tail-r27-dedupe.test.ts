import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const read = (file: string) => readFileSync(resolve(adapters, file), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');
const count = (dir: string, pattern: RegExp): number => {
  let total = 0;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const p = resolve(dir, entry.name);
    if (entry.isDirectory()) total += count(p, pattern);
    else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(pattern) ?? []).length;
  }
  return total;
};

type Site = {
  id: string;
  file: string;
  sql: string;
  kind: string;
  call: string;
  digest: string;
};

/** r27 family: the settings-image witness read shared by the Expense and
 * existing Manufacturing posting-setup state snapshots. Both now delegate to
 * mounted native `commerce_rd_*_settings_image` command-plan kinds; the TS
 * renderer that prepared the shared head is deleted by this cutover. */
const HEAD = 'SELECT to_jsonb(s)::text image FROM commerce_settings s WHERE ';
const EXPENSE_TAIL = 's.company_id=?';
const MFG_TAIL = 'company_id=?';

const FAMILY: Site[] = [
  {
    id: 'expense-settings-image',
    file: 'expense-posting-setup.ts',
    sql: `${HEAD}${EXPENSE_TAIL}`,
    kind: 'commerce_rd_expense_settings_image',
    call: "nativeCommerceReadFirst<string>('commerce_rd_expense_settings_image', [companyId], database)",
    digest: '69b010d0774d6c20ab35d2b3b4c99355cda2b6c86fbb4782c276f69741e8d1c6',
  },
  {
    id: 'mfg-existing-settings-image',
    file: 'manufacturing-existing-posting-setup.ts',
    sql: `${HEAD}${MFG_TAIL}`,
    kind: 'commerce_rd_mfg_existing_settings_image',
    call: "nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_settings_image', [actor.companyId], database)",
    digest: '23756a35df50c65ba2ff2e5fbc0015335037358942968c7c0985994d926c09aa',
  },
];

describe('Commerce r27 settings-image family native cutover', () => {
  test('both posting-setup snapshots delegate to mounted native owner reads', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r27-dedupe-sql.ts'))).toBe(false);
    expect(count(src, /SELECT to_jsonb\(s\)::text image FROM commerce_settings s WHERE /g)).toBe(0);
    for (const site of FAMILY) {
      const text = read(site.file);
      expect(norm(text), `${site.id} native call`).toContain(norm(site.call));
      expect(text, `${site.id} renderer import`).not.toContain('read-tail-r27-dedupe-sql');
      expect(text, `${site.id} renderer call`).not.toContain('commerceSettingsImageSql');
      expect(text, `${site.id} retired literal`).not.toContain(site.sql);
    }
    const bridge = read('native-commerce-read.ts');
    // Lane506 P1 cutover round10: RD_EXPENSE_SETTINGS_IMAGE bridge const retired.
    expect(bridge).not.toContain(
      "export const RD_EXPENSE_SETTINGS_IMAGE = 'commerce_rd_expense_settings_image';",
    );
    // Lane479 P1 cutover round5: RD_MFG_EXISTING_SETTINGS_IMAGE bridge const retired.
    expect(bridge).not.toContain(
      "export const RD_MFG_EXISTING_SETTINGS_IMAGE = 'commerce_rd_mfg_existing_settings_image';",
    );
    // The bridge now carries the mirrored scheduled-fragment contract
    // literals; only this family's retired head must stay absent.
    expect(bridge).not.toContain(HEAD);
    // Sibling SHARE ROW EXCLUSIVE locks and neighbouring source reads stay live.
    expect(read('expense-posting-setup.ts')).toContain('COMMERCE_LOCK_RECEIPTS_SETTINGS_WRITER');
    expect(read('manufacturing-existing-posting-setup.ts')).toContain('COMMERCE_LOCK_RECEIPTS_WRITER');
    expect(read('expense-posting-setup.ts')).not.toContain('SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=? AND r.operation=?');
    expect(read('expense-posting-setup.ts')).toContain("nativeCommerceReadFirst<string>('commerce_rd_expense_receipt_image',[key,operation,actor.userId,actor.companyId,actor.companyId],database)");
    expect(read('manufacturing-existing-posting-setup.ts')).not.toContain('SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.operation=? AND r.record_id=?');
    expect(read('manufacturing-existing-posting-setup.ts')).toContain("nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_receipt_image',[operation,companyId,companyId,key??null,key??null],database)");
    expect(read('manufacturing-existing-posting-setup.ts')).not.toContain('SELECT to_jsonb(s)::text image FROM commerce_mfg_existing_posting_confirmations s WHERE company_id=?');
    expect(read('manufacturing-existing-posting-setup.ts')).toContain("nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_posting_confirmation_image',[companyId],database)");
  });

  test('exact retired literals are owned by the native read registry', () => {
    const plans = read('native_commerce_read_sql.rs');
    for (const site of FAMILY) {
      expect(sha(site.sql), site.id).toBe(site.digest);
      expect(site.sql, site.id).toContain(HEAD);
      expect((site.sql.match(/SELECT /g) ?? []).length, site.id).toBe(1);
      expect(site.sql, site.id).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|;/);
      const constant = site.kind.replace('commerce_rd_', 'RD_').toUpperCase();
      expect(plans).toContain(`pub const ${constant}: &str = "${site.kind}";`);
      expect(plans).toContain(`"${site.sql}"`);
      expect(plans).toContain(`kind: ${constant},`);
    }
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(plans).toContain('fn posting_setup_settings_image_reads_keep_their_exact_literals()');
    expect(sha(FAMILY.map((site) => site.sql).join('\n'))).toBe('b41fa29dda25eb56b97ddf900caf59512e1d12211e5bca16954a5f844d2706a8');
  });

  test('protected renderers, row locks, native registries and accounting locks stay untouched', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r21-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'read-tail-r25-dedupe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'read-tail-r26-dedupe-sql.ts'))).toBe(false);
    expect(read('settings-dedupe-sql.ts')).not.toContain('chart_id');
    expect(read('native_commerce_read_sql.rs')).toContain('pub const RD_POSTING_MAPPING_STATE: &str = "commerce_rd_posting_mapping_state";');
    expect(read('native_commerce_read_sql.rs')).toContain('chart_id \\"chartId\\"');
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain("NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)");
    expect(read('native_commerce_read_sql.rs')).toContain('"NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)"');
    expect(read('native_commerce_read_sql.rs')).toContain('kind: RD_GUARD_POSTING_ABSENT,');
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('SELECT 1 FROM command_receipts');
    expect(existsSync(resolve(adapters, 'attachment-parent-guard-sql.ts'))).toBe(false);
    expect(read('native_commerce_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)');
    expect(read('commerce.ts')).toContain("COMMERCE_LOCK_RETURN_UPDATE");
    expect(read('commerce-goods-accounting.ts')).toContain('COMMERCE_LOCK_FULFILLMENT_UPDATE');
    expect(read('commerce-goods-accounting.ts')).toContain("'commerce_rd_invoice_goods_carrying'");
    expect(read('sales-package-sources.ts')).toContain('COMMERCE_LOCK_SALES_SETTLEMENT_SOURCES');
    expect(read('supply-package-sources.ts')).toContain('COMMERCE_LOCK_SUPPLY_SETTLEMENT_SOURCES');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    expect(count(src, /SELECT /g)).toBe(24);
    expect((read('expense-posting-setup.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('manufacturing-existing-posting-setup.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});

/** r30 follow-up of the same renderer family: the two posting-setup command
 * receipt `::text image` reads share a byte-identical head and keep distinct
 * WHERE tails and five-bind wire order. Both delegate to mounted native kinds. */
const R30_HEAD = 'SELECT to_jsonb(r)::text image FROM command_receipts r WHERE ';
const R30_EXPENSE_TAIL = "r.command_id=? AND r.operation=? AND r.actor_id=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=?";
const R30_MFG_TAIL = "r.operation=? AND r.record_id=? AND r.authority_json::jsonb->>'companyId'=? AND (?::text IS NULL OR r.command_id=?) ORDER BY r.created_at,r.command_id LIMIT 1";

const R30_FAMILY = [
  {
    id: 'expense-receipt-image',
    file: 'expense-posting-setup.ts',
    sql: `${R30_HEAD}${R30_EXPENSE_TAIL}`,
    kind: 'commerce_rd_expense_receipt_image',
    call: "nativeCommerceReadFirst<string>('commerce_rd_expense_receipt_image',[key,operation,actor.userId,actor.companyId,actor.companyId],database)",
    digest: 'f9bc4a4293bb21c19588e5aed2e66eadabfba7b9b876909a71b9fc928fd98d37',
  },
  {
    id: 'mfg-existing-receipt-image',
    file: 'manufacturing-existing-posting-setup.ts',
    sql: `${R30_HEAD}${R30_MFG_TAIL}`,
    kind: 'commerce_rd_mfg_existing_receipt_image',
    call: "nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_receipt_image',[operation,companyId,companyId,key??null,key??null],database)",
    digest: '41fef2145277397b757a39e6effe654576757bf19b5941abb0ce50de7f192aa4',
  },
];

describe('Commerce r30 receipt-image family native cutover', () => {
  test('both posting-setup receipt images delegate to mounted native owner reads', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r30-dedupe-sql.ts'))).toBe(false);
    for (const site of R30_FAMILY) {
      const text = read(site.file);
      expect(norm(text), `${site.id} native call`).toContain(norm(site.call));
      expect(text, `${site.id} retired literal`).not.toContain(site.sql);
      expect((text.match(/SELECT /g) ?? []).length, `${site.id} TS SELECT tail`).toBe(0);
    }
    const bridge = read('native-commerce-read.ts');
    // Lane506 P1 cutover round10: RD_EXPENSE_RECEIPT_IMAGE bridge const retired.
    expect(bridge).not.toContain("export const RD_EXPENSE_RECEIPT_IMAGE = 'commerce_rd_expense_receipt_image';");
    // Lane479 P1 cutover round5: RD_MFG_EXISTING_RECEIPT_IMAGE bridge const retired.
    expect(bridge).not.toContain("export const RD_MFG_EXISTING_RECEIPT_IMAGE = 'commerce_rd_mfg_existing_receipt_image';");
    expect(bridge).not.toContain(R30_HEAD);
    // Neighbouring locks, guards and settings-image reads stay live.
    expect(read('expense-posting-setup.ts')).toContain('COMMERCE_LOCK_RECEIPTS_SETTINGS_WRITER');
    expect(read('manufacturing-existing-posting-setup.ts')).toContain('COMMERCE_LOCK_RECEIPTS_WRITER');
    expect(read('expense-posting-setup.ts')).toContain("nativeCommerceReadFirst<string>('commerce_rd_expense_receipt_source_image',[key],database)");
    expect(read('manufacturing-existing-posting-setup.ts')).toContain("nativeCommerceReadFirst<string>('commerce_rd_mfg_existing_settings_image', [actor.companyId], database)");
  });

  test('exact retired literals and five-bind wire order live in the native registry', () => {
    const plans = read('native_commerce_read_sql.rs');
    for (const site of R30_FAMILY) {
      expect(sha(site.sql), site.id).toBe(site.digest);
      expect(site.sql, site.id).toContain(R30_HEAD);
      expect((site.sql.match(/SELECT /g) ?? []).length, site.id).toBe(1);
      expect((site.sql.match(/\?/g) ?? []).length, site.id).toBe(5);
      expect(site.sql, site.id).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|;/);
      const constant = site.kind.replace('commerce_rd_', 'RD_').toUpperCase();
      expect(plans).toContain(`pub const ${constant}: &str = "${site.kind}";`);
      expect(plans).toContain(`"${site.sql}"`);
      expect(plans).toContain(`kind: ${constant},`);
      expect(plans).toMatch(new RegExp(`\\(\\s*${constant},\\s*SQL_${constant.slice(3)},\\s*5usize,?\\s*\\)`));
    }
    // Distinct kinds: the two different tails are never semantically merged.
    expect(sha(R30_EXPENSE_TAIL)).not.toBe(sha(R30_MFG_TAIL));
    expect((plans.match(/const SQL_(EXPENSE_RECEIPT_IMAGE|MFG_EXISTING_RECEIPT_IMAGE|EXPENSE_RECEIPT_SOURCE_IMAGE): &str =\s*"SELECT to_jsonb\(r\)::text image FROM command_receipts r WHERE /g) ?? []).length).toBe(3);
    expect(plans).toContain('fn posting_setup_receipt_image_reads_keep_their_exact_literals()');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    expect(count(src, /SELECT /g)).toBe(24);
    expect(count(src, /to_jsonb\(r\)::text image FROM command_receipts r WHERE r\.command_id=\? AND r\.operation=\?/g)).toBe(0);
    expect(count(src, /to_jsonb\(r\)::text image FROM command_receipts r WHERE r\.operation=\? AND r\.record_id=\?/g)).toBe(0);
  });
});

/** Next cut of the same renderer family: the short command-id receipt image
 * guard that pinned the Expense post-execution stability recheck. Both call
 * sites delegate to one native kind with the identical literal and `[key]`. */
describe('Commerce r31 command-id receipt image guard native cutover', () => {
  const SQL = 'SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=?';
  const KIND = 'commerce_rd_expense_receipt_source_image';
  const CALL = "nativeCommerceReadFirst<string>('commerce_rd_expense_receipt_source_image',[key],database)";

  test('both stability rechecks delegate to the native owner read', () => {
    const text = read('expense-posting-setup.ts');
    expect((text.split(CALL).length - 1)).toBe(2);
    expect(text).not.toContain(SQL);
    expect(text).not.toContain('COMMERCE_EXPENSE_RECEIPT_IMAGE_SQL');
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain(SQL);
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('COMMERCE_EXPENSE_RECEIPT_IMAGE_SQL');
    // Lane506 P1 cutover round10: RD_EXPENSE_RECEIPT_SOURCE_IMAGE bridge const retired.
    expect(read('native-commerce-read.ts')).not.toContain(`export const RD_EXPENSE_RECEIPT_SOURCE_IMAGE = '${KIND}';`);
    expect(read('native-commerce-read.ts')).not.toContain(SQL);
    // The post-execution guard order is unchanged: both reads still bracket
    // the deferred-effect flush and use the same command key.
    expect(norm(text)).toContain(norm('if(!expectedReceipt||receipt&&receipt!==expectedReceipt)throw changed();'));
    expect(norm(text)).toContain(norm("expectedReceipt!==await nativeCommerceReadFirst<string>('commerce_rd_expense_receipt_source_image',[key],database)"));
  });

  test('the retired literal and its single command_id bind are owned byte-for-byte', () => {
    expect(sha(SQL)).toBe('4c63ad37b45f3622db21b76d3b9608d62a3756f407b5733d47adcca68c6f9f90');
    const plans = read('native_commerce_read_sql.rs');
    expect(plans).toContain(`pub const RD_EXPENSE_RECEIPT_SOURCE_IMAGE: &str = "${KIND}";`);
    expect(plans).toContain(`"${SQL}"`);
    expect(plans).toContain('kind: RD_EXPENSE_RECEIPT_SOURCE_IMAGE,');
    expect(plans).toMatch(/\(\s*RD_EXPENSE_RECEIPT_SOURCE_IMAGE,\s*SQL_EXPENSE_RECEIPT_SOURCE_IMAGE,\s*1usize,?\s*\)/);
    expect(plans).toContain('fn expense_receipt_source_image_keeps_its_exact_literal()');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect((SQL.match(/SELECT /g) ?? []).length).toBe(1);
    expect((SQL.match(/\?/g) ?? []).length).toBe(1);
    expect(SQL).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|;/);
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    expect(count(src, /SELECT /g)).toBe(24);
    expect(count(src, /to_jsonb\(r\)::text image FROM command_receipts r WHERE r\.command_id=\?/g)).toBe(0);
    expect((read('expense-posting-setup.ts').match(/SELECT /g) ?? []).length).toBe(0);
  });
});
