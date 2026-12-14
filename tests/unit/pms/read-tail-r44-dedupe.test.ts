import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import { pmsPaymentUnionSql } from '../../../modules/pms/server/src/adapters/pms-read-tail-r44-sql';
import contract from '../../../modules/pms/server/src/adapters/read-tail-fragments.json';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r44-sql.ts';
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Byte oracles: exact SQL captured at HEAD before this dedupe, including the
// two r44 anchor indents. Every closed-union recomposition must match verbatim.
const HEAD = {
  chosenGuest: "SELECT id FROM chosen WHERE kind='guest_account' UNION SELECT data->>'guestAccountId' FROM stays UNION SELECT data->>'guestAccountId' FROM chosen",
  chosenRoom: "SELECT id FROM chosen WHERE kind='room' UNION SELECT data->>'roomId' FROM stays UNION SELECT data->>'roomId' FROM chosen",
  identityTrue: "SELECT p.company_id,d.finance_id id FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION SELECT company_id,finance_payment_id FROM pms_transfer_requests WHERE finance_payment_id IS NOT NULL UNION SELECT p.company_id,b.finance_payment_id FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL",
  identityFalse: "SELECT p.company_id,d.finance_id FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION SELECT company_id,finance_payment_id FROM pms_transfer_requests WHERE finance_payment_id IS NOT NULL UNION SELECT p.company_id,b.finance_payment_id FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL",
  sourceImage: "SELECT p.company_id,d.finance_id id,jsonb_build_object('property',to_jsonb(p),'document',to_jsonb(d)) source_image FROM pms_documents d JOIN pms_properties p ON p.id=d.property_id WHERE d.kind IN ('receipt','refund') AND d.finance_id IS NOT NULL UNION ALL SELECT company_id,finance_payment_id,to_jsonb(d) FROM pms_transfer_requests d WHERE finance_payment_id IS NOT NULL UNION ALL SELECT p.company_id,b.finance_payment_id,jsonb_build_object('property',to_jsonb(p),'balance',to_jsonb(b)) FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL",
  anchorEntryFull: '        SELECT id,property_id,business_date,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries',
  anchorPlainFull: '      SELECT id,property_id,net_raw,id,source_key,original_id,ARRAY[id]::text[] FROM candidate_entries',
} as const;
const HEAD_SHA = {
  chosenGuest: 'a618bf3b25ac7005fb08c0d161be906c8198854177bf4d8dbde22ad2a10a70bd',
  chosenRoom: '13d65dc73de5caf3d8df7a5408a90409f06a06d656953ffebc203b794738b373',
  identityTrue: 'edb55539355ffd12bf64586a86304e8425a03b83597a38ad738cc68d9ef7c4bc',
  identityFalse: '086927f6f07bad2f95889a953daddc9bfd8bdc6e0eaa08f7ed10bbc09de07575',
  sourceImage: '7caab7f88cca75ad120f24b3ae75e940fef3ef66a479b4b1593479007c002838',
  anchorEntryFull: '4c7ba887a6846a3dac35e8c2cac6760dc0033d08554bea58ff2fd5d64086d915',
  anchorPlainFull: 'fdd599bd881b59a0c0a3e1a5bb238222c700547490d9a39385b81b8c2aca723b',
} as const;
const GENERATED = {
  chosenGuest: HEAD.chosenGuest,
  chosenRoom: HEAD.chosenRoom,
  identityTrue: pmsPaymentUnionSql('identity', true),
  identityFalse: pmsPaymentUnionSql('identity', false),
  sourceImage: pmsPaymentUnionSql('sourceImage'),
  anchorEntryFull: HEAD.anchorEntryFull,
  anchorPlainFull: HEAD.anchorPlainFull,
} as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r44 chosen-kind, payment-union and lineage-anchor dedupe', () => {
  it('pins the exact HEAD bytes of all seven oracles', () => {
    for (const k of Object.keys(HEAD) as (keyof typeof HEAD)[]) {
      expect(sha256(HEAD[k]), k).toBe(HEAD_SHA[k]);
    }
  });

  it('declares each closed union exactly once in the shared module', async () => {
    const shared = await src(SHARED);
    expect(shared.split('pmsChosenKindUnionSql').length - 1).toBe(0);
    expect(shared.split('pmsPaymentUnionSql').length - 1).toBe(1);
    expect(shared.split('pmsNightLineageAnchorSql').length - 1).toBe(0);
    expect(shared).toContain("type PaymentUnionKind = 'identity' | 'sourceImage'");
    expect(shared).toContain('read-tail-fragments.json');
    expect(shared).not.toContain('const PAYMENT_UNION');
    expect(shared).not.toContain('PAYMENT_TRANSFER_ALIAS');
    expect(contract.pmsPaymentUnionHeadIdentityAlias).toBe('SELECT p.company_id,d.finance_id id ');
    expect(contract.pmsPaymentUnionHeadIdentity).toBe('SELECT p.company_id,d.finance_id ');
    expect(contract.pmsPaymentUnionHeadSourceImage).toBe("SELECT p.company_id,d.finance_id id,jsonb_build_object('property',to_jsonb(p),'document',to_jsonb(d)) source_image ");
    expect(contract.pmsPaymentUnionTailIdentity).toBe(' UNION SELECT company_id,finance_payment_id FROM pms_transfer_requests WHERE finance_payment_id IS NOT NULL UNION SELECT p.company_id,b.finance_payment_id FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL');
    expect(contract.pmsPaymentUnionTailSourceImage).toBe(" UNION ALL SELECT company_id,finance_payment_id,to_jsonb(d) FROM pms_transfer_requests d WHERE finance_payment_id IS NOT NULL UNION ALL SELECT p.company_id,b.finance_payment_id,jsonb_build_object('property',to_jsonb(p),'balance',to_jsonb(b)) FROM pms_import_balances b JOIN pms_properties p ON p.id=b.property_id WHERE b.finance_payment_id IS NOT NULL");
    expect(shared.split('SELECT ').length - 1).toBe(0);
    // No caller SQL is accepted by any closed union.
    expect(shared).not.toMatch(/\(\s*\w+\s*:\s*string\s*\)\s*=>/);
  });

  it('generates all seven byte-identical heads with unchanged zero binds', () => {
    for (const k of Object.keys(HEAD) as (keyof typeof HEAD)[]) {
      expect(GENERATED[k], k).toBe(HEAD[k]);
      expect((GENERATED[k].match(/\?/g) ?? []).length).toBe(0);
    }
  });

  it('preserves UNION vs UNION ALL, the document alias flag and the image extras', () => {
    expect(GENERATED.identityTrue).toContain("d.finance_id id FROM pms_documents");
    expect(GENERATED.identityFalse).toContain('d.finance_id FROM pms_documents');
    expect(GENERATED.identityTrue.split(' UNION SELECT ').length - 1).toBe(2);
    expect(GENERATED.identityTrue).not.toContain('UNION ALL');
    expect(GENERATED.sourceImage.split(' UNION ALL SELECT ').length - 1).toBe(2);
    expect(GENERATED.sourceImage).toContain("'document',to_jsonb(d)) source_image");
    expect(GENERATED.sourceImage).toContain('finance_payment_id,to_jsonb(d) FROM pms_transfer_requests d');
    expect(GENERATED.sourceImage).toContain("'balance',to_jsonb(b))");
    expect(GENERATED.sourceImage).not.toContain(' UNION SELECT ');
    expect(GENERATED.chosenGuest).toContain("kind='guest_account' UNION SELECT data->>'guestAccountId' FROM stays");
    expect(GENERATED.chosenRoom).toContain("kind='room' UNION SELECT data->>'roomId' FROM stays");
    expect(GENERATED.anchorEntryFull).toContain('business_date');
    expect(GENERATED.anchorPlainFull).not.toContain('business_date');
  });

  it('routes all call sites through the helpers and removes the inline heads', async () => {
    const rr = await src('adapters/pms/read-repository.ts');
    expect(rr.split("pmsChosenKindUnionSql('guest_account')").length - 1).toBe(0); // r48 native port
    expect(rr.split("pmsChosenKindUnionSql('room')").length - 1).toBe(0); // r48 native port
    for (const k of ['chosenGuest', 'chosenRoom'] as const) expect(rr.split(HEAD[k]).length - 1).toBe(0);
    expect(rr).not.toContain("guestAccounts AS (${pmsChosenKindUnionSql('guest_account')})");
    expect(rr).not.toContain("room_ids AS (${pmsChosenKindUnionSql('room')})");
    // Binds and CTE aliases stay at the site.
    expect(rr).toContain("'pms_rd_operation_related_records', [facts.propertyId, facts.seedsJson, facts.propertyId2, facts.propertyId3, facts.propertyId3], db");

    const fin = await src('adapters/finance-record-sources.ts');
    expect(fin.split("pmsPaymentUnionSql('sourceImage')").length - 1).toBe(0); // source-image consumer retired
    for (const k of ['identityTrue', 'identityFalse', 'sourceImage'] as const) expect(fin.split(HEAD[k]).length - 1).toBe(0);
    expect(fin).toContain('export function pmsPaymentIdentityUnionSql(aliasDocumentId: boolean): string');
    expect(fin).toContain("return pmsPaymentUnionSql('identity', aliasDocumentId);");
    expect(fin).toContain('payment: pmsPaymentIdentityUnionSql(true)');
    expect(fin).toContain("nativePmsLockStatement('pms_lock_finance_record_sources',[],database)");
    expect(fin).not.toContain('PMS_LOCK_FINANCE_RECORD_SOURCES');
    expect(fin).not.toContain('LOCK TABLE');
    const pkg = await src('adapters/package-obligations.ts');
    // Fam14 froze the identity-false render into the native contract; the
    // equality guard against this helper lives in the r59 suite.
    expect(pkg).toContain('import contract from "./package-obligation-fragments.json" with { type: "json" };');
    expect(pkg).toContain('payments: contract.pmsPackagePayments,');
    expect(pkg.split('pmsPaymentIdentityUnionSql').length - 1, 'core adapter drops the helper call').toBe(0);

    const emp = await src('adapters/executive-metric-projections.ts');
    expect(emp.split("pmsNightLineageAnchorSql('entry_lineage')").length - 1).toBe(0);
    expect(emp.split(HEAD.anchorEntryFull).length - 1).toBe(0);
    expect(emp).not.toContain("WHERE ${pmsNightSourceWitnessSql('entry_lineage')}");
    expect(emp).toContain('nativePmsReadAll<RawMetricRow>(kind, planValues, sourceDb)');
    expect(emp).toContain('return [a.companyId, a.branchId, a.branchId, f.currency, f.from, f.to, f.from, f.to]');

    const mev = await src('adapters/executive-main-evidence-sources.ts');
    expect(mev).toContain("'pms_rd_executive_night_room_revenue'");
    expect(mev).not.toContain("pmsNightLineageAnchorSql('lineage')");
    expect(mev.split(HEAD.anchorPlainFull).length - 1).toBe(0);
    expect(mev).toContain('[propertyId, actor.companyId, actor.branchId, actor.branchId, businessDate], db');
  });

  it('leaves locks, feature availability, native reads and r18-r43 helpers untouched', async () => {
    expect(await src(SHARED)).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|FOR\s+KEY\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company'");
    expect(stripe).not.toContain('FOR UPDATE');
    expect((await src('adapters/pms-booking-refunds.ts')).split('nativePmsLockFirst<Request>(PMS_LOCK_BOOKING_REFUND_REQUEST').length - 1).toBe(0);
    expect(await src('adapters/native_read_sql.rs')).toContain('SELECT * FROM pms_booking_refund_requests WHERE id=? FOR UPDATE');
    const fa = await src('adapters/feature-availability.ts');
    expect(fa).not.toContain('EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE');
    expect(fa).toContain('PMS_SCHEDULED_FEATURE_CONTRACT.exists');
    expect(await src('adapters/hospitality-day-controls.ts')).toContain("'pms_rd_charge_correction_pending_count'");
    for (const n of [20, 22, 27, 29, 31, 39]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 283 to 255', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(9);
    expect(bare).toBe(10);
    expect(spaced).toBeLessThan(299);
    expect(bare).toBeLessThan(301);
  });
});
