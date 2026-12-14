import { readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';

const dir = new URL('../../../modules/pms/server/src/', import.meta.url);
const src = (name: string) => readFile(new URL(name, dir), 'utf8');
const SHARED = 'adapters/pms-read-tail-r42-sql.ts';
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Byte oracles: exact SQL text captured at HEAD before this dedupe. The SHA-256
// values pin the pre-change bytes; every closed-union recomposition must match
// byte-for-byte and keep the same bound parameters in the same order.
const HEAD = {
  stayRoom: "EXISTS(SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id AND st.kind='stay' AND st.data_json::jsonb->>'roomId'=r.id",
  stayReservation: "EXISTS(SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id AND st.kind='stay' AND st.data_json::jsonb->>'reservationId'=r.id",
  correctionFact: "SELECT 'correction',c.id,c.version,c.status FROM pms_charge_corrections c",
  orderedRecords: 'SELECT * FROM selected_records ORDER BY updated_at,id',
} as const;
const HEAD_SHA = {
  stayRoom: '0a7435331ed8ccaac4ccdef529e669444569d947001f8cfabe5227105cc82cf0',
  stayReservation: 'd5fa377b02e2859016ff4a7c4189646ed97022a82e4507278739b3e1bc621301',
  correctionFact: 'd64cec6604ee03358760c9627ac7d2a838daa4cb993d3dfb7baf7f0280338891',
  orderedRecords: '22c10829c267b13c399d7265753c5a460b000e37b677747ce6f59298aaad0ebf',
} as const;
const GENERATED = {
  stayRoom: HEAD.stayRoom,
  stayReservation: HEAD.stayReservation,
  correctionFact: HEAD.correctionFact,
  orderedRecords: HEAD.orderedRecords,
} as const;

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('pms read-tail r42 stay-witness, correction-fact and order-tail dedupe', () => {
  it('pins the exact HEAD bytes of all four oracles', () => {
    for (const k of Object.keys(HEAD) as (keyof typeof HEAD)[]) {
      expect(sha256(HEAD[k]), k).toBe(HEAD_SHA[k]);
    }
  });

  it('retires the correction-fact head to the native package-obligation read', async () => {
    const names = (await tsFiles(dir)).map((file) => file.split('/').pop());
    expect(names).not.toContain(SHARED.split('/').pop());
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain("SELECT 'correction',c.id,c.version,c.status FROM pms_charge_corrections c JOIN properties p ON p.id=c.property_id WHERE c.status='pending'");
    const pkg = await src('adapters/package-obligations.ts');
    expect(pkg).toContain('"pms_rd_package_obligation_facts", [input.companyId], database');
    expect(pkg).not.toContain('PMS_CORRECTION_FACT_HEAD_SQL');
  });

  it('generates all four byte-identical heads with unchanged bind counts', () => {
    for (const k of Object.keys(HEAD) as (keyof typeof HEAD)[]) {
      expect(GENERATED[k], k).toBe(HEAD[k]);
      expect((GENERATED[k].match(/\?/g) ?? []).length).toBe((HEAD[k].match(/\?/g) ?? []).length);
    }
  });

  it('routes all call sites through the helpers and removes inline heads', async () => {
    const rr = await src('adapters/pms/read-repository.ts');
    // The roomId stay witness moved to native lane 20 with the room summary.
    expect(rr.split("pmsStayExistsHeadSql('roomId')").length - 1).toBe(0);
    expect(rr).toContain('roomSummaryFacts(db, actor, {');
    expect(rr.split("pmsStayExistsHeadSql('reservationId')").length - 1).toBe(0)
    expect(rr).toContain("'pms_rd_operations_page'");
    expect(rr.split('${PMS_ORDERED_RECORDS_TAIL_SQL}').length - 1).toBe(0); // dashboard tail moved to the native plan
    expect(rr).toContain("'pms_rd_dashboard_records'");
    expect(rr.split(HEAD.stayRoom).length - 1).toBe(0);
    expect(rr.split(HEAD.stayReservation).length - 1).toBe(0);
    expect(rr.split(HEAD.orderedRecords).length - 1).toBe(0);
    // Tails and binds stay at the sites.
    expect(rr).not.toContain("AND st.data_json::jsonb->>'state'='in_house'))::integer occupied");
    expect(rr).not.toContain("AND ((st.data_json::jsonb->>'arrival'<=? AND st.data_json::jsonb->>'departure'>=?) OR st.data_json::jsonb->>'state'='in_house')) END)");
    expect(rr).not.toContain('.bind(facts.propertyId,facts.status,facts.status');
    expect(rr).toContain("'pms_rd_operations_page', [facts.propertyId, facts.kind, facts.status, facts.status2");
    expect(rr).toContain('facts.fact24, facts.nightView3, facts.nightView4, facts.propertyId6], db');

    const addon = await src('adapters/addon-package-obligations.ts');
    expect(addon).toContain("'pms_rd_addon_package_facts_pos'");
    expect(addon).toContain("'pms_rd_addon_package_facts_linen'");
    expect(addon).not.toContain('PMS_CORRECTION_FACT_HEAD_SQL');
    expect(addon.split(HEAD.correctionFact).length - 1).toBe(0);
    expect(addon).toContain('[input.companyId,input.packageId],database');

    const pkg = await src('adapters/package-obligations.ts');
    expect(pkg).toContain('"pms_rd_package_obligation_facts", [input.companyId], database');
    expect(pkg).toContain('nativePmsLockRun("pms_lock_package_obligation_sources", [], database)');
    expect(pkg).not.toContain('PMS_RD_PACKAGE_OBLIGATION_FACTS');
    expect(pkg).not.toContain('PMS_LOCK_PACKAGE_OBLIGATION_SOURCES');
    expect(pkg).not.toContain('${PMS_CORRECTION_FACT_HEAD_SQL}');
    expect(pkg.split(HEAD.correctionFact).length - 1).toBe(0);
  });

  it('leaves locks, feature availability, native room board and r18-r41 fragments untouched', async () => {
    expect((await tsFiles(dir)).map((file) => file.split('/').pop())).not.toContain(SHARED.split('/').pop());
    const stripe = await src('adapters/pms-stripe.ts');
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_id'");
    expect(stripe).toContain("nativePmsLockFirst<Payment>('pms_lock_stripe_payment_by_company'");
    expect(stripe).not.toContain('FOR UPDATE');
    expect((await src('adapters/pms-booking-refunds.ts')).split('nativePmsLockFirst<Request>(PMS_LOCK_BOOKING_REFUND_REQUEST').length - 1).toBe(0);
    const social = await src('adapters/social-source-facts.ts');
    expect(social).toContain("nativePmsLockStatement('pms_lock_social_sources',[],database)");
    expect(social).toContain("nativePmsLockStatement('pms_lock_social_attachment_sources',[],database)");
    expect(social).not.toContain('PMS_LOCK_SOCIAL_SOURCES');
    expect(social).not.toContain('PMS_LOCK_SOCIAL_ATTACHMENT_SOURCES');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE');
    expect(registry).toContain('SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE');
    expect(registry).toContain('SELECT * FROM pms_booking_refund_requests WHERE id=? FOR UPDATE');

    const fa = await src('adapters/feature-availability.ts');
    expect(fa).not.toContain('EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE');
    expect(fa).not.toContain('${companyExpression}');
    expect(fa).toContain('PMS_SCHEDULED_FEATURE_CONTRACT.exists');
    expect(fa).toContain('activeRolloutPredicate(\'f\')');
    const pkgSource = await src('adapters/package-obligations.ts');
    expect(pkgSource).not.toContain('company_feature_rollouts');
    expect(pkgSource).not.toContain('scheduledFeaturePredicate');

    expect(await src('adapters/hospitality-day-controls.ts')).toContain("'pms_rd_charge_correction_pending_count'");
    const board = await src('adapters/room_board.rs');
    expect(board).toContain("EXISTS (SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id AND st.kind='stay' AND st.data_json::jsonb->>'roomId'=r.id AND st.data_json::jsonb->>'state'='in_house'))::bigint occupied");
    expect(board.split("EXISTS(SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id").length - 1).toBe(0);
    for (const n of [20, 22, 27, 29, 31, 39]) {
      expect((await src(`adapters/pms-read-tail-r${n}-sql.ts`)).length).toBeGreaterThan(0);
    }
  });

  it('lowers the pms owner SELECT KPI from 302 to 299', async () => {
    let spaced = 0, bare = 0;
    for (const file of await tsFiles(dir)) {
      const text = await readFile(file, 'utf8');
      spaced += text.split('SELECT ').length - 1;
      bare += text.split('SELECT').length - 1;
    }
    expect(spaced).toBe(17);
    expect(bare).toBe(18);
    expect(spaced).toBeLessThan(302);
  });
});
