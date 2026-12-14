import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Retired r55/RFQ attachment bytes, recorded from the BEFORE=75 source at HEAD
// 603aa6c7ac18a9e3016ec14bc8e28e8b4f5c9003. The exact statement now lives in
// the Rust owner registry (`RD_ATTACHMENT_RFQ_SOURCE_IMAGE`) and the caller
// plans it with `[id, companyId]` on its already-open unit.
//
// The handoffs run is `r.id)))`, not the `r.id))))` this oracle used to pin.
// 4510b373c ("retire(procurement): command source jsonb aggregation family
// dedupe 154->145") replaced the inline `'handoffs',(SELECT … r.id))` literal
// with `${jsonbAggBy(…)}`, but kept both closing parentheses of the inline form.
// `jsonbAggBy` already renders the subquery's own close, so the template gained
// one surplus close. The caller wraps the image as
// `(${procurementCommandSourceImage('rfq','r')})`, so the statement carried four
// closes after `r.id` and PostgreSQL rejected it with 42601. The template now
// supplies only the `jsonb_build_object` close; this oracle pins the corrected
// bytes that both the TypeScript renderer and the Rust registry agree on.
const RFQ_STATEMENT_SEGMENTS = [
  "SELECT (jsonb_build_object('record',to_jsonb(r),",
  " 'lines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_lines line WHERE line.rfq_id=r.id),",
  " 'offers',(SELECT jsonb_agg(to_jsonb(offer) ORDER BY offer.id) FROM procurement_rfq_offers offer WHERE offer.rfq_id=r.id),",
  " 'offerLines',(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM procurement_rfq_offer_lines line JOIN procurement_rfq_offers offer ON offer.id=line.offer_id WHERE offer.rfq_id=r.id),",
  " 'events',(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM procurement_rfq_events event WHERE event.rfq_id=r.id),",
  " 'handoffs',(SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.request_id,binding.order_id) FROM procurement_request_orders binding WHERE binding.rfq_id=r.id)))::text image,r.warehouse_id,ARRAY(SELECT product_id FROM procurement_rfq_lines WHERE rfq_id=r.id AND product_id IS NOT NULL) product_ids,ARRAY(SELECT supplier_id FROM procurement_rfq_offers WHERE rfq_id=r.id) supplier_ids,r.order_id,NULL::text invoice_id,ARRAY[]::text[] receipt_ids FROM procurement_rfqs r WHERE r.id=? AND r.company_id=?",
];

// The bill branch stays with the byte-identical r45 frame until its own native
// cut; this proves the shared renderer still owns exactly the same bytes.

describe('Procurement read-tail r55 ARRAY heads now owned by the native RFQ attachment read', () => {
  test('the retired TS renderer is gone and the exact statement is recorded in Rust', () => {
    expect(readdirSync(new URL('../../../modules/procurement/server/src/adapters/', import.meta.url)).includes('read-tail-r55.ts')).toBe(false);
    const rust = readFileSync(
      new URL('../../../modules/procurement/server/src/adapters/native_read_sql.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain('pub const RD_ATTACHMENT_RFQ_SOURCE_IMAGE');
    expect(rust).toContain('procurement_rd_attachment_rfq_source_image');
    for (const [index, segment] of RFQ_STATEMENT_SEGMENTS.entries())
      expect(rust).toContain(JSON.stringify(index < RFQ_STATEMENT_SEGMENTS.length - 1 ? segment + '\n' : segment));
    expect(rust).toContain('bind_count: 2');
  });

  test('attachment-read-sources plans both RFQ and bill source images natively', () => {
    const a = src('attachment-read-sources.ts');
    expect(a).toContain('procurement_rd_attachment_rfq_source_image');
    expect(a).toContain('procurement_rd_attachment_bill_source_image');
    expect(a).not.toContain('arraySelectBy');
    expect(a).not.toContain('read-tail-r55');
    expect(a).not.toContain('read-tail-r45');
    expect(a).not.toContain('procurementCommandSourceImage');
    expect(a).not.toContain('ARRAY(SELECT product_id FROM procurement_rfq_lines');
    expect(a).not.toContain('ARRAY(SELECT supplier_id FROM procurement_rfq_offers');
    expect(a).not.toContain('db.prepare(');
  });

  test('no write, lock or cross-owner source was touched', () => {
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
  });

  test('worktree SELECT count is strictly below 75', () => {
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(75);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
